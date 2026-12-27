//! Backend basado en el sidecar `yt-dlp`: metadatos/formas con `-J`, descarga con progreso
//! parseado de la salida y archivo final detectado con `--print after_move:filepath`.
//!
//! Toda la lógica de parseo es pura y está cubierta con fixtures sin red.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;
use dux_core::process::{self, CommandSpec, ProcessError};
use serde_json::Value;

use super::{has_direct_extension, is_hls_url, is_http_url, require_sidecar};

/// Margen de tolerancia al comparar la fecha de modificación con el inicio de la descarga.
const RECENT_SLACK: Duration = Duration::from_secs(2);
/// Profundidad máxima de subcarpetas revisadas al buscar el archivo final.
const MAX_SCAN_DEPTH: u32 = 4;
/// Desfase máximo admitido entre la hora del sistema y la del archivo.
const FUTURE_SLACK: Duration = Duration::from_secs(5);

/// Máximo de calidades de vídeo ofrecidas.
const MAX_VIDEO_FORMATS: usize = 6;
/// Máximo de formatos de audio ofrecidos.
const MAX_AUDIO_FORMATS: usize = 4;

fn cancelled() -> DownloadError {
    DownloadError::new("cancelado")
}

fn is_audio_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "m4a" | "mp3" | "opus" | "ogg" | "oga" | "aac" | "flac" | "wav" | "wma" | "weba"
    )
}

/// Convierte un tamaño legible de yt-dlp (`10.00MiB`, `1.50GB`, `512B`) a bytes.
pub fn parse_human_size(token: &str) -> Option<f64> {
    let token = token.trim().trim_end_matches("/s");
    if token.is_empty()
        || token.eq_ignore_ascii_case("unknown")
        || token.eq_ignore_ascii_case("n/a")
    {
        return None;
    }
    let split = token
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == ','))
        .unwrap_or(token.len());
    let number = token[..split].replace(',', "");
    let number = number.parse::<f64>().ok()?;
    let unit = token[split..].trim().to_ascii_lowercase();
    let multiplier = match unit.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(number * multiplier)
}

/// Convierte `HH:MM:SS`, `MM:SS` o `SS` a segundos.
pub fn parse_eta(token: &str) -> Option<u64> {
    if token.eq_ignore_ascii_case("unknown") || token.eq_ignore_ascii_case("n/a") {
        return None;
    }
    let mut total = 0u64;
    let mut parts = 0usize;
    for part in token.split(':') {
        let value = part.trim().parse::<u64>().ok()?;
        total = total.saturating_mul(60).saturating_add(value);
        parts += 1;
    }
    (parts > 0).then_some(total)
}

/// Parsea el texto de una línea de progreso de yt-dlp:
/// `12.3% of  10.00MiB at  1.23MiB/s ETA 00:05` (con o sin `[download]`).
pub fn parse_progress_line(text: &str) -> Option<DownloadProgress> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix("[download] ")
        .unwrap_or(trimmed)
        .trim();
    let percent_end = trimmed.find('%')?;
    let percent = trimmed[..percent_end].trim().parse::<f32>().ok()?;
    let fraction = (percent / 100.0).clamp(0.0, 1.0);
    let rest = trimmed[percent_end + 1..].trim_start();
    let rest = rest.strip_prefix("of").map(str::trim_start).unwrap_or(rest);

    let mut tokens = rest.split_whitespace();
    let mut size_token = tokens.next()?;
    if size_token == "~" {
        size_token = tokens.next()?;
    } else {
        size_token = size_token.trim_start_matches('~');
    }
    let total_bytes = parse_human_size(size_token).map(|value| value.round() as u64);
    let speed = rest
        .find(" at ")
        .and_then(|index| rest[index + 4..].split_whitespace().next())
        .and_then(parse_human_size);
    let eta_secs = rest
        .find(" ETA ")
        .and_then(|index| rest[index + 5..].split_whitespace().next())
        .and_then(parse_eta);
    let downloaded_bytes =
        total_bytes.map(|total| ((fraction as f64) * (total as f64)).round() as u64);

    Some(DownloadProgress {
        fraction: Some(fraction),
        downloaded_bytes,
        total_bytes,
        speed_bytes_per_sec: speed,
        eta_secs,
        message: String::new(),
    })
}

fn looks_like_absolute_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    text.starts_with("\\\\") || text.starts_with('/')
}

fn clean_path_text(text: &str) -> Option<PathBuf> {
    let cleaned = text
        .trim()
        .trim_start_matches('\u{feff}')
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim();
    (!cleaned.is_empty()).then(|| PathBuf::from(cleaned))
}

/// Identificador reservado del formato sintético MP3 (solo audio) ofrecido al analizar con yt-dlp.
pub const MP3_FORMAT_ID: &str = "mp3:best";
/// Identificador del formato de lista completa devuelto cuando yt-dlp reconoce una playlist.
const PLAYLIST_FORMAT_ID: &str = "playlist";

/// Interpretación de una línea de salida de yt-dlp.
#[derive(Clone, Debug, PartialEq)]
pub enum YtDlpLine {
    Progress(DownloadProgress),
    Destination(PathBuf),
    Merged(PathBuf),
    /// Ruta final impresa por `--print after_move:filepath`.
    FinalPath(PathBuf),
    /// Inicio de un elemento de lista: `[download] Downloading item 1 of 3`.
    PlaylistItem {
        index: u64,
        total: u64,
    },
    Other,
}

/// Parsea una línea de la salida de yt-dlp.
pub fn parse_output_line(line: &str) -> YtDlpLine {
    let trimmed = line.trim().trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return YtDlpLine::Other;
    }
    if let Some(rest) = trimmed.strip_prefix("[download] ") {
        let rest = rest.trim_start();
        if let Some(item) = rest.strip_prefix("Downloading item ")
            && let Some((index, total)) = item.trim().split_once(" of ")
            && let (Ok(index), Ok(total)) =
                (index.trim().parse::<u64>(), total.trim().parse::<u64>())
        {
            return YtDlpLine::PlaylistItem { index, total };
        }
        if let Some(path) = rest.strip_prefix("Destination: ").and_then(clean_path_text) {
            return YtDlpLine::Destination(path);
        }
        for suffix in [
            " has already been downloaded and merged",
            " has already been downloaded",
        ] {
            if let Some(path) = rest.strip_suffix(suffix).and_then(clean_path_text) {
                return YtDlpLine::Destination(path);
            }
        }
        if let Some(progress) = parse_progress_line(rest) {
            return YtDlpLine::Progress(progress);
        }
        return YtDlpLine::Other;
    }
    // Etiquetas de posprocesado: `[Merger] Merging formats into "..."`,
    // `[ExtractAudio] Destination: ...` y similares.
    if let Some(end) = trimmed.strip_prefix('[').and_then(|rest| rest.find(']')) {
        let rest = trimmed[end + 2..].trim();
        if let Some(path) = rest.strip_prefix("Destination: ").and_then(clean_path_text) {
            return YtDlpLine::Destination(path);
        }
        if let Some(path) = rest
            .strip_prefix("Merging formats into ")
            .and_then(clean_path_text)
        {
            return YtDlpLine::Merged(path);
        }
        return YtDlpLine::Other;
    }
    if looks_like_absolute_path(trimmed)
        && let Some(path) = clean_path_text(trimmed)
    {
        return YtDlpLine::FinalPath(path);
    }
    YtDlpLine::Other
}

/// Rutas impresas por yt-dlp, agrupadas por procedencia y en orden de aparición.
#[derive(Debug, Default)]
struct PrintedPaths {
    finals: Vec<PathBuf>,
    merged: Vec<PathBuf>,
    destinations: Vec<PathBuf>,
}

impl PrintedPaths {
    fn record(&mut self, line: YtDlpLine) {
        match line {
            YtDlpLine::FinalPath(path) => self.finals.push(path),
            YtDlpLine::Merged(path) => self.merged.push(path),
            YtDlpLine::Destination(path) => self.destinations.push(path),
            YtDlpLine::Progress(_) | YtDlpLine::PlaylistItem { .. } | YtDlpLine::Other => {}
        }
    }

    /// Parsea la salida completa (separando también por `\r` por si yt-dlp reescribió líneas).
    fn parse_text(&mut self, text: &str) {
        for line in text.split(['\n', '\r']) {
            if !line.trim().is_empty() {
                self.record(parse_output_line(line));
            }
        }
    }

    /// Candidatos en orden de preferencia: ruta final, fusión y destinos intermedios.
    fn ordered(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        paths.extend(self.finals.iter().rev().cloned());
        paths.extend(self.merged.iter().rev().cloned());
        paths.extend(self.destinations.iter().rev().cloned());
        paths
    }
}

fn is_partial_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('.')
        || lower.ends_with(".part")
        || lower.ends_with(".ytdl")
        || lower.ends_with(".tmp")
        || lower.ends_with(".temp")
        || lower.ends_with(".aria2")
        || lower.contains(".part-frag")
        || lower.contains(".tmp.")
}

/// Extensiones de medio que puede dejar yt-dlp (vídeo, audio o imagen).
fn is_media_extension(ext: &str) -> bool {
    let ext = ext.to_ascii_lowercase();
    is_audio_extension(&ext)
        || matches!(
            ext.as_str(),
            "mp4"
                | "mkv"
                | "webm"
                | "mov"
                | "m4v"
                | "avi"
                | "flv"
                | "ts"
                | "m2ts"
                | "mpg"
                | "mpeg"
                | "wmv"
                | "3gp"
                | "ogv"
                | "jpg"
                | "jpeg"
                | "png"
                | "webp"
                | "gif"
                | "bmp"
                | "avif"
                | "heic"
        )
}

fn is_media_output_name(name: &str) -> bool {
    if name.is_empty() || is_partial_name(name) {
        return false;
    }
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(is_media_extension)
}

/// Archivo final válido: existe, es regular, no está vacío y no es un parcial.
fn usable_file(path: &Path) -> Option<u64> {
    let name = path.file_name()?.to_string_lossy();
    if is_partial_name(&name) {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() > 0).then_some(meta.len())
}

/// Estado de la carpeta de salida antes de lanzar yt-dlp.
type Snapshot = HashMap<PathBuf, (u64, Option<SystemTime>)>;

fn collect_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_files(&path, depth + 1, out);
        } else if kind.is_file() {
            out.push(path);
        }
    }
}

fn snapshot_dir(dir: &Path) -> Snapshot {
    let mut files = Vec::new();
    collect_files(dir, 0, &mut files);
    let mut map = HashMap::with_capacity(files.len());
    for path in files {
        if let Ok(meta) = fs::metadata(&path) {
            map.insert(path, (meta.len(), meta.modified().ok()));
        }
    }
    map
}

/// Archivo temporal donde yt-dlp deja la ruta final en UTF-8 (`--print-to-file`).
fn print_file_path(output_dir: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    output_dir.join(format!(
        ".dux-ytdlp-{}-{nanos}-{sequence}.path",
        std::process::id()
    ))
}

/// Identificador largo presente en la URL (último segmento o parámetro `v`), si lo hay.
fn url_id_hint(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let last = parsed
        .path_segments()
        .and_then(|mut segments| segments.rfind(|segment| !segment.is_empty()));
    if let Some(segment) = last
        && segment.len() >= 6
        && segment.chars().all(|ch| ch.is_ascii_digit())
    {
        return Some(segment.to_string());
    }
    for (key, value) in parsed.query_pairs() {
        if key == "v" && value.len() >= 6 {
            return Some(value.into_owned());
        }
    }
    None
}

fn resolve_download_path(
    output_dir: &Path,
    url: &str,
    requested_ext: &str,
    before: &Snapshot,
    started: SystemTime,
    printed: &PrintedPaths,
) -> Option<PathBuf> {
    // 1. Rutas impresas por yt-dlp (se prueba también el nombre dentro de `output_dir`).
    for path in printed.ordered() {
        if let Some(valid) = usable_file(&path).map(|_| path.clone()) {
            return Some(valid);
        }
        if let Some(name) = path.file_name() {
            let candidate = output_dir.join(name);
            if usable_file(&candidate).is_some() {
                return Some(candidate);
            }
        }
    }

    // 2. Reserva: archivo nuevo o reciente en `output_dir` (incluidas subcarpetas).
    let mut files = Vec::new();
    collect_files(output_dir, 0, &mut files);
    let now = SystemTime::now();
    let started_limit = started.checked_sub(RECENT_SLACK).unwrap_or(started);
    let future_limit = now + FUTURE_SLACK;
    let requested_ext = requested_ext
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let id_hint = url_id_hint(url);

    // (id_match, changed, modified, ext_match, len, ruta)
    type Rank = (bool, bool, SystemTime, bool, u64, PathBuf);
    let mut best: Option<Rank> = None;
    for path in files {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !is_media_output_name(&name) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        let modified = meta.modified().ok();
        let changed = match before.get(&path) {
            None => true,
            Some((old_len, old_modified)) => *old_len != meta.len() || *old_modified != modified,
        };
        let recent = modified.is_none_or(|time| time >= started_limit && time <= future_limit);
        let id_match = id_hint.as_deref().is_some_and(|id| name.contains(id));
        if !changed && !recent && !id_match {
            continue;
        }
        let ext = Path::new(&name)
            .extension()
            .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let ext_match = !requested_ext.is_empty() && ext == requested_ext;
        let rank = (
            id_match,
            changed,
            modified.unwrap_or(started),
            ext_match,
            meta.len(),
            path,
        );
        if best.as_ref().is_none_or(|current| rank > *current) {
            best = Some(rank);
        }
    }
    best.map(|(_, _, _, _, _, path)| path)
}

/// Número de elementos si el JSON de yt-dlp describe una lista de reproducción.
fn playlist_count(root: &Value) -> Option<usize> {
    let is_playlist = root.get("_type").and_then(Value::as_str) == Some("playlist")
        || (root.get("formats").is_none()
            && root.get("entries").is_some()
            && root.get("playlist_count").is_some());
    if !is_playlist {
        return None;
    }
    let count = root
        .get("entries")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().filter(|entry| !entry.is_null()).count())
        .or_else(|| {
            root.get("playlist_count")
                .and_then(Value::as_u64)
                .map(|value| value as usize)
        })
        .unwrap_or(0);
    Some(count)
}

/// Número de elementos si el texto es un JSON de yt-dlp que describe una lista.
fn json_playlist_count(json: &str) -> Option<usize> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|root| playlist_count(&root))
}

/// Opción única de lista completa (`Lista (N)`) para descargar todos los elementos.
fn playlist_format(count: usize) -> DownloadFormat {
    DownloadFormat::new(
        PLAYLIST_FORMAT_ID,
        format!("Lista ({count})"),
        "mp4",
        DownloadKind::Playlist,
    )
}

/// Verdadero si la URL trae el parámetro de consulta `name` con un valor no vacío.
fn url_has_query_param(url: &str, name: &str) -> bool {
    let Some((_, rest)) = url.split_once('?') else {
        return false;
    };
    let query = rest.split('#').next().unwrap_or(rest);
    query.split('&').any(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        key.eq_ignore_ascii_case(name) && !value.trim().is_empty()
    })
}

/// Verdadero si la URL apunta a un vídeo concreto (no a una lista suelta): `watch?v=`,
/// `youtu.be/ID`, `/shorts/`, `/live/` o `/embed/`.
fn url_looks_like_video(url: &str) -> bool {
    if url_has_query_param(url, "v") {
        return true;
    }
    let lower = url.to_ascii_lowercase();
    let after_scheme = lower
        .split_once("://")
        .map_or(lower.as_str(), |(_, rest)| rest);
    let (authority, path) = after_scheme.split_once('/').unwrap_or((after_scheme, ""));
    let host = authority.split(':').next().unwrap_or(authority);
    if host == "youtu.be" {
        return !path.is_empty() && !path.starts_with("playlist");
    }
    (host == "youtube.com" || host.ends_with(".youtube.com"))
        && (path.starts_with("shorts/") || path.starts_with("live/") || path.starts_with("embed/"))
}

/// Ejecuta `yt-dlp -J --flat-playlist` sobre `url` con la opción de lista indicada
/// (`--yes-playlist` o `--no-playlist`) y devuelve su salida JSON.
fn fetch_json(
    program: &Path,
    url: &str,
    list_flag: Option<&str>,
    ctx: &dyn Progress,
) -> Result<String, DownloadError> {
    let mut spec = CommandSpec::new(program.to_path_buf())
        .arg("-J")
        .arg("--flat-playlist")
        .arg("--no-warnings")
        .arg("--color")
        .arg("no_color");
    if let Some(flag) = list_flag {
        spec = spec.arg(flag);
    }
    let spec = spec.arg(url);
    let result = process::run(&spec, &ctx.cancel_token(), &mut |_, _| {});
    match result {
        Ok(output) if output.success => Ok(output.stdout),
        Ok(output) => Err(DownloadError::new(format!(
            "yt-dlp no pudo analizar la URL: {}",
            last_error_summary(&output.stderr)
        ))),
        Err(ProcessError::Cancelled) => Err(cancelled()),
        Err(error) => Err(DownloadError::new(format!(
            "no se pudo ejecutar yt-dlp: {error}"
        ))),
    }
}

/// Consulta la lista con `--yes-playlist` y devuelve su opción `Lista (N)` si la URL es una
/// lista; los fallos o las listas vacías simplemente no ofrecen la lista.
fn fetch_playlist_format(program: &Path, url: &str, ctx: &dyn Progress) -> Option<DownloadFormat> {
    let json = fetch_json(program, url, Some("--yes-playlist"), ctx).ok()?;
    let count = json_playlist_count(&json)?;
    (count > 0).then(|| playlist_format(count))
}

/// Primer archivo de una lista descargada (para `file_path` de la entrada): las rutas impresas en
/// orden de aparición o, si no sirven, el primer archivo nuevo de la carpeta ordenado por nombre.
fn resolve_playlist_path(
    output_dir: &Path,
    before: &Snapshot,
    started: SystemTime,
    printed: &PrintedPaths,
) -> Option<PathBuf> {
    for path in printed
        .finals
        .iter()
        .chain(printed.merged.iter())
        .chain(printed.destinations.iter())
    {
        if usable_file(path).is_some() {
            return Some(path.clone());
        }
        if let Some(name) = path.file_name() {
            let candidate = output_dir.join(name);
            if usable_file(&candidate).is_some() {
                return Some(candidate);
            }
        }
    }
    let mut files = Vec::new();
    collect_files(output_dir, 0, &mut files);
    let started_limit = started.checked_sub(RECENT_SLACK).unwrap_or(started);
    let future_limit = SystemTime::now() + FUTURE_SLACK;
    let mut fresh: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                return false;
            };
            if !is_media_output_name(&name) || usable_file(path).is_none() {
                return false;
            }
            let Ok(meta) = fs::metadata(path) else {
                return false;
            };
            let modified = meta.modified().ok();
            let changed = match before.get(path) {
                None => true,
                Some((old_len, old_modified)) => {
                    *old_len != meta.len() || *old_modified != modified
                }
            };
            let recent = modified.is_none_or(|time| time >= started_limit && time <= future_limit);
            changed || recent
        })
        .collect();
    fresh.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    fresh.into_iter().next()
}

#[derive(Debug, Clone)]
struct Candidate {
    id: String,
    ext: String,
    height: Option<u32>,
    fps: Option<f64>,
    has_video: bool,
    has_audio: bool,
    tbr: Option<f64>,
    abr: Option<f64>,
    size: Option<u64>,
}

impl Candidate {
    fn bitrate_key(&self) -> i64 {
        let value = self.abr.or(self.tbr).unwrap_or(0.0);
        (value * 1000.0) as i64
    }

    fn video_tbr_key(&self) -> i64 {
        (self.tbr.unwrap_or(0.0) * 1000.0) as i64
    }
}

fn number_field(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn size_field(value: &Value) -> Option<u64> {
    value
        .get("filesize")
        .and_then(Value::as_u64)
        .or_else(|| value.get("filesize_approx").and_then(Value::as_u64))
}

fn candidates_from_json(root: &Value) -> Result<Vec<Candidate>, DownloadError> {
    // Si la URL resultara ser una lista, se usa la primera entrada con formatos.
    let info = if root.get("formats").is_some() {
        root
    } else if let Some(entries) = root.get("entries").and_then(Value::as_array) {
        entries
            .iter()
            .find(|entry| entry.get("formats").is_some())
            .ok_or_else(|| DownloadError::new("yt-dlp no devolvió formatos para esta URL"))?
    } else {
        return Err(DownloadError::new(
            "yt-dlp no devolvió formatos para esta URL",
        ));
    };
    let formats = info
        .get("formats")
        .and_then(Value::as_array)
        .ok_or_else(|| DownloadError::new("yt-dlp no devolvió formatos para esta URL"))?;

    let mut candidates = Vec::new();
    for format in formats {
        let Some(id) = format.get("format_id").and_then(Value::as_str) else {
            continue;
        };
        let ext = format
            .get("ext")
            .and_then(Value::as_str)
            .unwrap_or("mp4")
            .to_ascii_lowercase();
        if ext == "mhtml" {
            continue;
        }
        let vcodec = format.get("vcodec").and_then(Value::as_str);
        let acodec = format.get("acodec").and_then(Value::as_str);
        let height = format
            .get("height")
            .and_then(Value::as_u64)
            .map(|value| value as u32);
        let width = format
            .get("width")
            .and_then(Value::as_u64)
            .map(|value| value as u32);
        let has_video = match vcodec {
            Some("none") => false,
            Some(_) => true,
            None => height.is_some() || width.is_some() || !is_audio_extension(&ext),
        };
        let has_audio = match acodec {
            Some("none") => false,
            Some(_) => true,
            None => true,
        };
        if !has_video && !has_audio {
            continue;
        }
        candidates.push(Candidate {
            id: id.to_string(),
            ext,
            height,
            fps: number_field(format, "fps"),
            has_video,
            has_audio,
            tbr: number_field(format, "tbr"),
            abr: number_field(format, "abr"),
            size: size_field(format),
        });
    }
    Ok(candidates)
}

fn height_label(height: Option<u32>, fps: Option<f64>) -> String {
    match height {
        Some(height) => match fps {
            Some(fps) if fps >= 50.0 => format!("{height}p{}", fps.round() as u32),
            _ => format!("{height}p"),
        },
        None => "Video".to_string(),
    }
}

fn video_format(candidate: &Candidate, audio_id: Option<&str>) -> DownloadFormat {
    let mut format = if candidate.has_audio {
        DownloadFormat::new(
            candidate.id.clone(),
            height_label(candidate.height, candidate.fps),
            candidate.ext.clone(),
            DownloadKind::Video,
        )
    } else {
        let audio = audio_id.unwrap_or("bestaudio");
        let merged_ext = if candidate.ext == "mp4" { "mp4" } else { "mkv" };
        DownloadFormat::new(
            format!("{}+{}", candidate.id, audio),
            height_label(candidate.height, candidate.fps),
            merged_ext,
            DownloadKind::Video,
        )
    };
    if let Some(height) = candidate.height {
        format = format.with_height(height);
    }
    if let Some(tbr) = candidate.tbr {
        format = format.with_bitrate_kbps(tbr.round().max(0.0) as u32);
    }
    if let Some(size) = candidate.size {
        format = format.with_size_bytes(size);
    }
    format
}

fn audio_format(candidate: &Candidate) -> DownloadFormat {
    let kbps = candidate
        .abr
        .or(candidate.tbr)
        .map(|value| value.round().max(0.0) as u32)
        .filter(|value| *value > 0);
    let label = match kbps {
        Some(kbps) => format!("{kbps} kbps ({})", candidate.ext),
        None => candidate.ext.to_ascii_uppercase(),
    };
    let mut format = DownloadFormat::new(
        candidate.id.clone(),
        label,
        candidate.ext.clone(),
        DownloadKind::Audio,
    );
    if let Some(kbps) = kbps {
        format = format.with_bitrate_kbps(kbps);
    }
    if let Some(size) = candidate.size {
        format = format.with_size_bytes(size);
    }
    format
}

/// Convierte el JSON de `yt-dlp -J` en una lista acotada de formatos:
/// una única opción de lista si es una playlist; si no, mejores calidades de vídeo por altura
/// (progresivas o vídeo + mejor audio), mejores audios y un MP3 sintético si hay pista de audio.
pub fn parse_formats(json: &str) -> Result<Vec<DownloadFormat>, DownloadError> {
    let root: Value = serde_json::from_str(json).map_err(|error| {
        DownloadError::new(format!("la respuesta JSON de yt-dlp no es válida: {error}"))
    })?;
    if let Some(count) = playlist_count(&root) {
        if count == 0 {
            return Err(DownloadError::new("la lista de reproducción está vacía"));
        }
        return Ok(vec![playlist_format(count)]);
    }
    let candidates = candidates_from_json(&root)?;
    let video: Vec<&Candidate> = candidates.iter().filter(|c| c.has_video).collect();
    let audio_only: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| !c.has_video && c.has_audio)
        .collect();

    let best_audio = audio_only
        .iter()
        .max_by_key(|candidate| {
            (
                candidate.bitrate_key(),
                if candidate.ext == "m4a" { 1 } else { 0 },
            )
        })
        .copied();
    let audio_id = best_audio.map(|candidate| candidate.id.as_str());

    let mut heights: Vec<u32> = video
        .iter()
        .filter_map(|candidate| candidate.height)
        .collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();

    let mut formats: Vec<DownloadFormat> = Vec::new();
    if heights.is_empty() {
        // Sin alturas conocidas: el mejor vídeo por bitrate.
        if let Some(candidate) = video.iter().copied().max_by_key(|c| c.video_tbr_key()) {
            formats.push(video_format(candidate, audio_id));
        }
    } else {
        for height in heights.into_iter().take(MAX_VIDEO_FORMATS) {
            let at_height: Vec<&&Candidate> = video
                .iter()
                .filter(|candidate| candidate.height == Some(height))
                .collect();
            let progressive = at_height
                .iter()
                .filter(|candidate| candidate.has_audio)
                .max_by_key(|candidate| {
                    (
                        candidate.video_tbr_key(),
                        if candidate.ext == "mp4" { 1 } else { 0 },
                    )
                });
            let chosen = match progressive {
                Some(candidate) => Some((**candidate, true)),
                None => at_height
                    .iter()
                    .max_by_key(|candidate| {
                        (
                            candidate.video_tbr_key(),
                            if candidate.ext == "mp4" { 1 } else { 0 },
                        )
                    })
                    .map(|candidate| (**candidate, false)),
            };
            if let Some((candidate, _progressive)) = chosen {
                formats.push(video_format(candidate, audio_id));
            }
        }
    }

    let mut audios: Vec<&Candidate> = audio_only.clone();
    audios.sort_by_key(|candidate| std::cmp::Reverse(candidate.bitrate_key()));
    let mut audio_seen: Vec<(String, Option<u32>)> = Vec::new();
    for candidate in audios {
        let kbps = candidate
            .abr
            .or(candidate.tbr)
            .map(|value| value.round().max(0.0) as u32);
        let key = (candidate.ext.clone(), kbps);
        if audio_seen.contains(&key) {
            continue;
        }
        audio_seen.push(key);
        formats.push(audio_format(candidate));
        if audio_seen.len() >= MAX_AUDIO_FORMATS {
            break;
        }
    }

    // MP3 sintético (solo audio) aunque yt-dlp no liste un formato mp3 nativo.
    if candidates.iter().any(|candidate| candidate.has_audio) {
        formats.push(DownloadFormat::new(
            MP3_FORMAT_ID,
            "MP3",
            "mp3",
            DownloadKind::Audio,
        ));
    }

    if formats.is_empty() {
        return Err(DownloadError::new(
            "yt-dlp no devolvió formatos descargables para esta URL",
        ));
    }
    Ok(formats)
}

fn last_error_summary(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let chosen = lines
        .iter()
        .rev()
        .find(|line| line.to_ascii_lowercase().contains("error"))
        .or_else(|| lines.last())
        .copied()
        .unwrap_or("sin detalle");
    if chosen.chars().count() > 300 {
        let cut: String = chosen.chars().take(300).collect();
        format!("{cut}...")
    } else {
        chosen.to_string()
    }
}

/// Backend para plataformas y vídeos/audios que resuelve el sidecar `yt-dlp`.
#[derive(Clone, Debug, Default)]
pub struct YtDlpBackend {
    /// Ruta explícita del ejecutable; `None` resuelve el sidecar propio del proyecto.
    program: Option<PathBuf>,
}

impl YtDlpBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Usa un ejecutable concreto en lugar del sidecar (pruebas con un yt-dlp simulado).
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: Some(program.into()),
        }
    }

    /// Comprueba que el sidecar existe (para rutado sin lanzar procesos).
    pub fn available() -> bool {
        dux_core::sidecars::resolve("yt-dlp").is_some()
    }

    fn program_path(&self) -> Result<PathBuf, DownloadError> {
        match &self.program {
            Some(path) => Ok(path.clone()),
            None => require_sidecar("yt-dlp"),
        }
    }
}

impl DownloadBackend for YtDlpBackend {
    fn name(&self) -> &'static str {
        "yt-dlp"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_http_url(url) && !is_hls_url(url) && !has_direct_extension(url)
    }

    fn formats(&self, url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError> {
        if !is_http_url(url) {
            return Err(DownloadError::new(format!(
                "URL no soportada por yt-dlp: {url}"
            )));
        }
        let program = self.program_path()?;
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        let base_json = fetch_json(&program, url, None, ctx)?;
        let mut formats = parse_formats(&base_json)?;
        // Vídeo abierto dentro de una lista (`watch?v=…&list=…`): además de los formatos del
        // vídeo se ofrece la lista completa para poder elegir qué descargar.
        if url_has_query_param(url, "list") {
            if json_playlist_count(&base_json).is_some() {
                // yt-dlp devolvió la lista: se añaden los formatos del vídeo si la URL lo tiene.
                if url_looks_like_video(url)
                    && let Ok(video_json) = fetch_json(&program, url, Some("--no-playlist"), ctx)
                    && let Ok(video_formats) = parse_formats(&video_json)
                    && !video_formats
                        .iter()
                        .any(|f| f.kind == DownloadKind::Playlist)
                {
                    let mut combined = video_formats;
                    combined.extend(formats);
                    formats = combined;
                }
            } else if let Some(list_format) = fetch_playlist_format(&program, url, ctx) {
                formats.push(list_format);
            }
        }
        Ok(formats)
    }

    fn run(
        &self,
        request: &DownloadRequest,
        ctx: &dyn Progress,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, DownloadError> {
        if !is_http_url(&request.url) {
            return Err(DownloadError::new(format!(
                "URL no soportada por yt-dlp: {}",
                request.url
            )));
        }
        let program = self.program_path()?;
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        fs::create_dir_all(&request.output_dir).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear la carpeta {}: {error}",
                request.output_dir.display()
            ))
        })?;
        let format_id = if request.format.id.trim().is_empty() {
            "best"
        } else {
            request.format.id.trim()
        };
        let is_playlist = request.format.kind == DownloadKind::Playlist
            || format_id == PLAYLIST_FORMAT_ID
            || format_id.starts_with("playlist:");
        let is_mp3 = format_id == MP3_FORMAT_ID || format_id == "playlist:mp3";
        let output_template = if is_playlist {
            "%(playlist_index)s - %(title)s.%(ext)s"
        } else {
            "%(title)s.%(ext)s"
        };
        // La copia en archivo de la ruta final evita perderla si la consola de Windows la
        // entrega en otra codificación (cp1252) o mezclada con el progreso.
        let print_file = print_file_path(&request.output_dir);
        let mut spec = CommandSpec::new(program);
        if is_playlist {
            spec = spec.arg("--yes-playlist");
        } else {
            spec = spec.arg("--no-playlist");
        }
        spec = spec
            .arg("--newline")
            .arg("--color")
            .arg("no_color")
            .arg("--progress")
            .arg("--print")
            .arg("after_move:filepath")
            .arg("--print-to-file")
            .arg("after_move:filepath")
            .arg(print_file.to_string_lossy().into_owned())
            .arg("-P")
            .arg(request.output_dir.to_string_lossy().into_owned())
            .arg("-o")
            .arg(output_template);
        if is_mp3 {
            // Solo audio convertido a MP3 con el ffmpeg propio del proyecto.
            spec = spec
                .arg("-f")
                .arg("bestaudio/best")
                .arg("-x")
                .arg("--audio-format")
                .arg("mp3")
                .arg("--audio-quality")
                .arg("0");
            if let Some(ffmpeg) = dux_core::sidecars::resolve("ffmpeg") {
                spec = spec
                    .arg("--ffmpeg-location")
                    .arg(ffmpeg.to_string_lossy().into_owned());
            }
        } else if !is_playlist {
            spec = spec.arg("-f").arg(format_id);
        }
        let spec = spec.arg(request.url.trim());

        // La ruta impresa por yt-dlp puede llegar corrupta (otra codificación en Windows),
        // antes de tiempo o no llegar; se guarda una foto de la carpeta para localizarlo.
        let before = snapshot_dir(&request.output_dir);
        let started = SystemTime::now();
        let mut printed = PrintedPaths::default();
        let mut playlist_pos: Option<(u64, u64)> = None;
        let result =
            process::run(
                &spec,
                &ctx.cancel_token(),
                &mut |_stream, line| match parse_output_line(line) {
                    YtDlpLine::PlaylistItem { index, total } if total > 0 => {
                        playlist_pos = Some((index, total));
                        let fraction = index.saturating_sub(1) as f32 / total as f32;
                        on_progress(DownloadProgress {
                            fraction: Some(fraction.clamp(0.0, 1.0)),
                            ..DownloadProgress::default()
                        });
                    }
                    YtDlpLine::Progress(progress) => {
                        if let Some((index, total)) = playlist_pos {
                            // Progreso total de la lista: elementos completos + avance del actual.
                            let base = index.saturating_sub(1) as f32;
                            let fraction = progress
                                .fraction
                                .map(|value| (base + value.clamp(0.0, 1.0)) / total as f32);
                            on_progress(DownloadProgress {
                                fraction,
                                ..progress
                            });
                        } else {
                            on_progress(progress);
                        }
                    }
                    other => printed.record(other),
                },
            );
        if let Ok(text) = fs::read_to_string(&print_file) {
            printed.parse_text(&text);
        }
        let _ = fs::remove_file(&print_file);
        match result {
            Err(ProcessError::Cancelled) => Err(cancelled()),
            Err(error) => Err(DownloadError::new(format!(
                "no se pudo ejecutar yt-dlp: {error}"
            ))),
            Ok(output) if !output.success => Err(DownloadError::new(format!(
                "yt-dlp falló: {}",
                last_error_summary(&output.stderr)
            ))),
            Ok(output) => {
                printed.parse_text(&output.stdout);
                printed.parse_text(&output.stderr);
                let found = if is_playlist {
                    resolve_playlist_path(&request.output_dir, &before, started, &printed)
                } else {
                    resolve_download_path(
                        &request.output_dir,
                        &request.url,
                        &request.format.extension,
                        &before,
                        started,
                        &printed,
                    )
                };
                let Some(path) = found else {
                    dux_core::logging::warn(&format!(
                        "yt-dlp: no se localizó el archivo final en {} tras terminar con éxito",
                        request.output_dir.display()
                    ));
                    return Err(DownloadError::new(
                        "yt-dlp terminó pero no se encontró el archivo descargado",
                    ));
                };
                let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                on_progress(DownloadProgress {
                    fraction: Some(1.0),
                    downloaded_bytes: Some(size),
                    total_bytes: Some(size),
                    speed_bytes_per_sec: Some(0.0),
                    eta_secs: Some(0),
                    message: String::new(),
                });
                Ok(path)
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/backends_ytdlp_tests.rs"]
mod tests;
