//! Backend basado en el sidecar `yt-dlp`: metadatos/formas con `-J`, descarga con progreso
//! parseado de la salida y archivo final detectado con `--print after_move:filepath`.
//!
//! Toda la lógica de parseo es pura y está cubierta con fixtures sin red.

use std::fs;
use std::path::PathBuf;

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;
use dux_core::process::{self, CommandSpec, ProcessError};
use serde_json::Value;

use super::{has_direct_extension, is_hls_url, is_http_url, require_sidecar};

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

/// Interpretación de una línea de salida de yt-dlp.
#[derive(Clone, Debug, PartialEq)]
pub enum YtDlpLine {
    Progress(DownloadProgress),
    Destination(PathBuf),
    Merged(PathBuf),
    /// Ruta final impresa por `--print after_move:filepath`.
    FinalPath(PathBuf),
    Other,
}

/// Parsea una línea de la salida de yt-dlp.
pub fn parse_output_line(line: &str) -> YtDlpLine {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return YtDlpLine::Other;
    }
    if let Some(rest) = trimmed.strip_prefix("[download] ") {
        let rest = rest.trim_start();
        if let Some(path) = rest.strip_prefix("Destination: ") {
            let path = path.trim();
            if !path.is_empty() {
                return YtDlpLine::Destination(PathBuf::from(path));
            }
        }
        if let Some(path) = rest.strip_suffix(" has already been downloaded and merged") {
            return YtDlpLine::Destination(PathBuf::from(path.trim()));
        }
        if let Some(path) = rest.strip_suffix(" has already been downloaded") {
            return YtDlpLine::Destination(PathBuf::from(path.trim()));
        }
        if let Some(progress) = parse_progress_line(rest) {
            return YtDlpLine::Progress(progress);
        }
        return YtDlpLine::Other;
    }
    if let Some(rest) = trimmed.strip_prefix("[Merger] Merging formats into ") {
        let path = rest.trim().trim_matches('"').trim();
        if !path.is_empty() {
            return YtDlpLine::Merged(PathBuf::from(path));
        }
        return YtDlpLine::Other;
    }
    if let Some(rest) = trimmed.strip_prefix("[ExtractAudio] Destination: ") {
        let path = rest.trim();
        if !path.is_empty() {
            return YtDlpLine::Destination(PathBuf::from(path));
        }
        return YtDlpLine::Other;
    }
    if !trimmed.starts_with('[') && looks_like_absolute_path(trimmed) {
        return YtDlpLine::FinalPath(PathBuf::from(trimmed));
    }
    YtDlpLine::Other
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

fn candidates_from_json(json: &str) -> Result<Vec<Candidate>, DownloadError> {
    let root: Value = serde_json::from_str(json).map_err(|error| {
        DownloadError::new(format!("la respuesta JSON de yt-dlp no es válida: {error}"))
    })?;
    // Si la URL resultara ser una lista, se usa la primera entrada con formatos.
    let info = if root.get("formats").is_some() {
        &root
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
/// mejores calidades de vídeo por altura (progresivas o vídeo + mejor audio) y mejores audios.
pub fn parse_formats(json: &str) -> Result<Vec<DownloadFormat>, DownloadError> {
    let candidates = candidates_from_json(json)?;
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
#[derive(Clone, Copy, Debug, Default)]
pub struct YtDlpBackend;

impl YtDlpBackend {
    pub fn new() -> Self {
        Self
    }

    /// Comprueba que el sidecar existe (para rutado sin lanzar procesos).
    pub fn available() -> bool {
        dux_core::sidecars::resolve("yt-dlp").is_some()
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
        let program = require_sidecar("yt-dlp")?;
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        let spec = CommandSpec::new(program)
            .arg("-J")
            .arg("--no-warnings")
            .arg("--no-playlist")
            .arg("--color")
            .arg("no_color")
            .arg(url);
        let result = process::run(&spec, &ctx.cancel_token(), &mut |_, _| {});
        match result {
            Ok(output) if output.success => parse_formats(&output.stdout),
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
        let program = require_sidecar("yt-dlp")?;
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
        let output_template = "%(title)s.%(ext)s";
        let spec = CommandSpec::new(program)
            .arg("--no-playlist")
            .arg("--newline")
            .arg("--color")
            .arg("no_color")
            .arg("--progress")
            .arg("--print")
            .arg("after_move:filepath")
            .arg("-P")
            .arg(request.output_dir.to_string_lossy().into_owned())
            .arg("-o")
            .arg(output_template)
            .arg("-f")
            .arg(format_id)
            .arg(request.url.trim());

        let mut destination: Option<PathBuf> = None;
        let mut merged: Option<PathBuf> = None;
        let mut final_path: Option<PathBuf> = None;
        let result =
            process::run(
                &spec,
                &ctx.cancel_token(),
                &mut |_stream, line| match parse_output_line(line) {
                    YtDlpLine::Progress(progress) => on_progress(progress),
                    YtDlpLine::Destination(path) => destination = Some(path),
                    YtDlpLine::Merged(path) => merged = Some(path),
                    YtDlpLine::FinalPath(path) => final_path = Some(path),
                    YtDlpLine::Other => {}
                },
            );
        match result {
            Err(ProcessError::Cancelled) => Err(cancelled()),
            Err(error) => Err(DownloadError::new(format!(
                "no se pudo ejecutar yt-dlp: {error}"
            ))),
            Ok(output) if !output.success => Err(DownloadError::new(format!(
                "yt-dlp falló: {}",
                last_error_summary(&output.stderr)
            ))),
            Ok(_) => {
                let candidates: Vec<PathBuf> = [final_path, merged, destination]
                    .into_iter()
                    .flatten()
                    .collect();
                let Some(path) = candidates.iter().find(|path| path.is_file()).cloned() else {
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
mod tests {
    use super::*;

    const MIXED: &str = r#"{
      "title": "Video de prueba",
      "formats": [
        {"format_id":"139","ext":"m4a","vcodec":"none","acodec":"mp4a.40.5","abr":48.9,"filesize":1000,"tbr":48.9},
        {"format_id":"140","ext":"m4a","vcodec":"none","acodec":"mp4a.40.2","abr":129.5,"filesize":2000,"tbr":129.5},
        {"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","abr":160.1,"filesize_approx":3000,"tbr":160.1},
        {"format_id":"18","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":360,"width":640,"tbr":500,"fps":30,"filesize":5000},
        {"format_id":"136","ext":"mp4","vcodec":"avc1","acodec":"none","height":720,"width":1280,"tbr":1500,"filesize":15000},
        {"format_id":"247","ext":"webm","vcodec":"vp9","acodec":"none","height":720,"width":1280,"tbr":1700,"filesize_approx":16000},
        {"format_id":"137","ext":"mp4","vcodec":"avc1","acodec":"none","height":1080,"width":1920,"tbr":4000,"fps":60,"filesize":40000},
        {"format_id":"22","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":720,"width":1280,"tbr":2000,"fps":30,"filesize":25000},
        {"format_id":"sb0","ext":"mhtml","vcodec":"none","acodec":"none"},
        {"format_id":"233","ext":"mp4","vcodec":"none","acodec":"none"}
      ]
    }"#;

    const VIDEO_ONLY: &str = r#"{
      "title": "Solo video",
      "formats": [
        {"format_id":"247","ext":"webm","vcodec":"vp9","acodec":"none","height":720,"tbr":1700},
        {"format_id":"137","ext":"mp4","vcodec":"avc1","acodec":"none","height":1080,"tbr":4000},
        {"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","abr":160.1}
      ]
    }"#;

    #[test]
    fn genera_formatos_de_video_y_audio_acotados() {
        let formats = parse_formats(MIXED).unwrap();
        let videos: Vec<&DownloadFormat> = formats
            .iter()
            .filter(|f| f.kind == DownloadKind::Video)
            .collect();
        let audios: Vec<&DownloadFormat> = formats
            .iter()
            .filter(|f| f.kind == DownloadKind::Audio)
            .collect();
        assert_eq!(videos.len(), 3);
        assert_eq!(audios.len(), 3);

        // 1080p: solo vídeo (137) + mejor audio (251).
        assert_eq!(videos[0].id, "137+251");
        assert_eq!(videos[0].label, "1080p60");
        assert_eq!(videos[0].extension, "mp4");
        assert_eq!(videos[0].height, Some(1080));
        assert_eq!(videos[0].bitrate_kbps, Some(4000));
        assert_eq!(videos[0].size_bytes, Some(40000));

        // 720p: existe progresivo (22), se prefiere al vídeo suelto.
        assert_eq!(videos[1].id, "22");
        assert_eq!(videos[1].label, "720p");
        assert_eq!(videos[1].height, Some(720));
        assert_eq!(videos[1].size_bytes, Some(25000));

        assert_eq!(videos[2].id, "18");
        assert_eq!(videos[2].label, "360p");
        assert_eq!(videos[2].height, Some(360));

        assert_eq!(audios[0].id, "251");
        assert_eq!(audios[0].label, "160 kbps (webm)");
        assert_eq!(audios[0].bitrate_kbps, Some(160));
        assert_eq!(audios[0].extension, "webm");
        assert_eq!(audios[0].size_bytes, Some(3000));
        assert_eq!(audios[0].height, None);
        assert_eq!(audios[1].id, "140");
        assert_eq!(audios[1].label, "130 kbps (m4a)");
        assert_eq!(audios[2].id, "139");
        assert_eq!(audios[2].label, "49 kbps (m4a)");
    }

    #[test]
    fn fusiona_video_suelto_con_mkv_si_no_es_mp4() {
        let formats = parse_formats(VIDEO_ONLY).unwrap();
        assert_eq!(formats[0].id, "137+251");
        assert_eq!(formats[0].extension, "mp4");
        assert_eq!(formats[1].id, "247+251");
        assert_eq!(formats[1].extension, "mkv");
        assert_eq!(formats[1].height, Some(720));
        assert_eq!(formats[2].kind, DownloadKind::Audio);
    }

    #[test]
    fn respuestas_invalidas_o_vacias_fallan() {
        assert!(parse_formats("no es json").is_err());
        assert!(parse_formats("{\"title\":\"x\"}").is_err());
        assert!(parse_formats("{\"formats\":[]}").is_err());
        let with_entries = r#"{"entries":[{"formats":[{"format_id":"1","ext":"mp4","vcodec":"avc1","acodec":"mp4a","height":480}]}]}"#;
        let formats = parse_formats(with_entries).unwrap();
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].height, Some(480));
    }

    #[test]
    fn parsea_tamanos_y_etas() {
        assert_eq!(parse_human_size("10.00MiB"), Some(10.0 * 1024.0 * 1024.0));
        assert_eq!(
            parse_human_size("1.50GB"),
            Some(1.5 * 1024.0 * 1024.0 * 1024.0)
        );
        assert_eq!(parse_human_size("512B"), Some(512.0));
        assert_eq!(parse_human_size("1.23MiB/s"), Some(1.23 * 1024.0 * 1024.0));
        assert_eq!(parse_human_size("Unknown"), None);
        assert_eq!(parse_human_size("N/A"), None);
        assert_eq!(parse_eta("00:05"), Some(5));
        assert_eq!(parse_eta("01:02:03"), Some(3723));
        assert_eq!(parse_eta("Unknown"), None);
    }

    #[test]
    fn parsea_lineas_de_progreso() {
        let progress =
            parse_progress_line("[download]  12.3% of  10.00MiB at  1.23MiB/s ETA 00:05").unwrap();
        assert!((progress.fraction.unwrap() - 0.123).abs() < 1e-4);
        assert_eq!(progress.total_bytes, Some(10 * 1024 * 1024));
        let speed = progress.speed_bytes_per_sec.unwrap();
        assert!((speed - 1.23 * 1024.0 * 1024.0).abs() < 1.0);
        assert_eq!(progress.eta_secs, Some(5));
        assert!(progress.downloaded_bytes.unwrap() > 1_000_000);

        let unknown =
            parse_progress_line("[download]  50.0% of ~ 2.00MiB at Unknown B/s ETA Unknown")
                .unwrap();
        assert_eq!(unknown.fraction, Some(50.0 / 100.0));
        assert_eq!(unknown.total_bytes, Some(2 * 1024 * 1024));
        assert_eq!(unknown.speed_bytes_per_sec, None);
        assert_eq!(unknown.eta_secs, None);

        let done = parse_progress_line("[download] 100% of  1.00MiB in 00:01").unwrap();
        assert_eq!(done.fraction, Some(1.0));
        assert_eq!(done.total_bytes, Some(1024 * 1024));
        assert_eq!(done.eta_secs, None);

        let long =
            parse_progress_line("[download]  25.0% of 1.50GB at  2.50MB/s ETA 01:02:03").unwrap();
        assert_eq!(
            long.total_bytes,
            Some((1.5 * 1024.0 * 1024.0 * 1024.0) as u64)
        );
        assert_eq!(long.eta_secs, Some(3723));

        assert!(parse_progress_line("[download] Destination: C:\\x\\y.mp4").is_none());
    }

    #[test]
    fn interpreta_lineas_de_salida() {
        assert_eq!(
            parse_output_line("[download] Destination: C:\\Descargas\\video.mp4"),
            YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\video.mp4"))
        );
        assert_eq!(
            parse_output_line("[Merger] Merging formats into \"C:\\Descargas\\video.mp4\""),
            YtDlpLine::Merged(PathBuf::from(r"C:\Descargas\video.mp4"))
        );
        assert_eq!(
            parse_output_line("[ExtractAudio] Destination: C:\\Descargas\\cancion.mp3"),
            YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\cancion.mp3"))
        );
        assert_eq!(
            parse_output_line("[download] C:\\Descargas\\video.mp4 has already been downloaded"),
            YtDlpLine::Destination(PathBuf::from(r"C:\Descargas\video.mp4"))
        );
        assert_eq!(
            parse_output_line("C:\\Descargas\\video.mp4"),
            YtDlpLine::FinalPath(PathBuf::from(r"C:\Descargas\video.mp4"))
        );
        assert_eq!(
            parse_output_line("/home/user/video.mp4"),
            YtDlpLine::FinalPath(PathBuf::from("/home/user/video.mp4"))
        );
        assert_eq!(
            parse_output_line("[youtube] Extracting URL: https://youtu.be/x"),
            YtDlpLine::Other
        );
        assert_eq!(
            parse_output_line("https://www.youtube.com/watch?v=abc"),
            YtDlpLine::Other
        );
        assert_eq!(parse_output_line("   "), YtDlpLine::Other);
        match parse_output_line("[download]  10.0% of  5.00MiB at  1.00MiB/s ETA 00:04") {
            YtDlpLine::Progress(progress) => {
                assert!((progress.fraction.unwrap() - 0.1).abs() < 1e-4);
            }
            other => panic!("línea inesperada: {other:?}"),
        }
    }

    #[test]
    fn can_handle_excluye_directos_y_hls() {
        let backend = YtDlpBackend::new();
        assert!(backend.can_handle("https://www.youtube.com/watch?v=abc"));
        assert!(backend.can_handle("https://vimeo.com/12345"));
        assert!(!backend.can_handle("https://x.test/video.mp4"));
        assert!(!backend.can_handle("https://x.test/master.m3u8"));
        assert!(!backend.can_handle("file:///C:/video.mp4"));
    }

    #[test]
    fn resumen_de_error_prioriza_linea_error() {
        let text = "WARNING: algo\nERROR: Unsupported URL: https://x.test\nnota final";
        assert_eq!(
            last_error_summary(text),
            "ERROR: Unsupported URL: https://x.test"
        );
        assert_eq!(last_error_summary("   "), "sin detalle");
    }

    #[test]
    fn candidato_sin_altura_no_rompe() {
        let json = r#"{"formats":[
            {"format_id":"hls","ext":"mp4","vcodec":"avc1","acodec":"mp4a","tbr":800},
            {"format_id":"a","ext":"mp3","vcodec":"none","acodec":"mp3","abr":128}
        ]}"#;
        let formats = parse_formats(json).unwrap();
        assert_eq!(formats[0].kind, DownloadKind::Video);
        assert_eq!(formats[0].id, "hls");
        assert_eq!(formats[0].label, "Video");
        assert_eq!(formats[1].kind, DownloadKind::Audio);
        assert_eq!(formats[1].label, "128 kbps (mp3)");
    }
}
