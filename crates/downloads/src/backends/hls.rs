//! Backend HLS: descarga de playlist maestra o de medios, segmentos a un archivo temporal y
//! remux a MP4 con el sidecar `ffmpeg` propio.
//!
//! Limitaciones documentadas: no se soportan listas cifradas con AES-128 ni `EXT-X-BYTERANGE`;
//! solo se admite un `EXT-X-MAP` (init fMP4) por lista.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;
use dux_core::process::{self, CommandSpec, ProcessError};
use ureq::ResponseExt;

use super::{
    http_agent, is_hls_url, is_http_url, require_sidecar, resolve_url, sanitize_filename,
    unique_path,
};

const PLAYLIST_LIMIT: usize = 4 * 1024 * 1024;
const COPY_BUFFER: usize = 64 * 1024;
const REPORT_INTERVAL: Duration = Duration::from_millis(50);
/// Fracción del progreso reservada a la descarga de segmentos; el resto es el remux.
const DOWNLOAD_SHARE: f32 = 0.95;

/// Variante de una playlist maestra HLS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamVariant {
    pub url: String,
    pub bandwidth: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub name: Option<String>,
}

/// Segmento de una playlist de medios.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaSegment {
    pub url: String,
    pub duration_ms: Option<u64>,
}

/// Playlist de medios ya resuelta contra su URL base.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaPlaylist {
    pub segments: Vec<MediaSegment>,
    pub init: Option<String>,
    pub total_duration_secs: f64,
}

/// Atributos `CLAVE=VALOR` de una etiqueta HLS (`#EXT-X-...:A=1,B="dos,tres"`).
fn parse_attributes(raw: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let mut rest = raw.trim();
    while !rest.is_empty() {
        let Some((key, after_key)) = rest.split_once('=') else {
            break;
        };
        let key = key
            .trim()
            .trim_start_matches(',')
            .trim()
            .to_ascii_uppercase();
        let after_key = after_key.trim_start();
        let (value, remaining) = if let Some(quoted) = after_key.strip_prefix('"') {
            match quoted.find('"') {
                Some(end) => (&quoted[..end], &quoted[end + 1..]),
                None => (quoted, ""),
            }
        } else {
            match after_key.find(',') {
                Some(end) => (&after_key[..end], &after_key[end..]),
                None => (after_key, ""),
            }
        };
        attrs.push((key, value.trim().to_string()));
        rest = remaining.trim_start_matches(',').trim_start();
    }
    attrs
}

fn attr_value<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// Indica si el texto es una playlist maestra (contiene `#EXT-X-STREAM-INF`).
pub fn is_master_playlist(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim().starts_with("#EXT-X-STREAM-INF"))
}

/// Parsea una playlist maestra y devuelve sus variantes con URLs absolutas.
pub fn parse_master_playlist(text: &str, base_url: &str) -> Vec<StreamVariant> {
    let lines: Vec<&str> = text.lines().collect();
    let mut variants = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index].trim();
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let attrs = parse_attributes(rest);
            let bandwidth = attr_value(&attrs, "BANDWIDTH").and_then(|v| v.parse::<u64>().ok());
            let (width, height) = attr_value(&attrs, "RESOLUTION")
                .and_then(|v| v.split_once('x'))
                .and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)))
                .map(|(w, h): (u32, u32)| (Some(w), Some(h)))
                .unwrap_or((None, None));
            let name = attr_value(&attrs, "NAME").map(str::to_string);
            // La URI de la variante es la siguiente línea no vacía que no sea comentario.
            index += 1;
            while index < lines.len() {
                let candidate = lines[index].trim();
                if candidate.is_empty() || candidate.starts_with('#') {
                    index += 1;
                    continue;
                }
                if let Some(url) = resolve_url(base_url, candidate) {
                    variants.push(StreamVariant {
                        url,
                        bandwidth,
                        width,
                        height,
                        name,
                    });
                }
                break;
            }
        }
        index += 1;
    }
    variants
}

/// Parsea una playlist de medios. Falla con un error legible si usa cifrado o rangos no soportados.
pub fn parse_media_playlist(text: &str, base_url: &str) -> Result<MediaPlaylist, DownloadError> {
    let mut segments = Vec::new();
    let mut init: Option<String> = None;
    let mut total_duration_secs = 0.0f64;
    let mut pending_duration: Option<f64> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let value = rest.split(',').next().unwrap_or("").trim();
            pending_duration = value.parse::<f64>().ok();
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            let attrs = parse_attributes(rest);
            let method = attr_value(&attrs, "METHOD").unwrap_or("NONE");
            if !method.eq_ignore_ascii_case("NONE") {
                return Err(DownloadError::new(format!(
                    "HLS cifrado ({method}) no soportado: esta lista requiere AES-128 o DRM"
                )));
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let attrs = parse_attributes(rest);
            if let Some(uri) = attr_value(&attrs, "URI")
                && let Some(resolved) = resolve_url(base_url, uri)
            {
                match &init {
                    Some(existing) if existing != &resolved => {
                        return Err(DownloadError::new(
                            "HLS con varios EXT-X-MAP no soportado por el motor",
                        ));
                    }
                    _ => init = Some(resolved),
                }
            }
            continue;
        }
        if line.starts_with("#EXT-X-BYTERANGE") {
            return Err(DownloadError::new(
                "HLS con EXT-X-BYTERANGE no soportado por el motor",
            ));
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(url) = resolve_url(base_url, line) {
            let duration_ms = pending_duration.map(|secs| (secs.max(0.0) * 1000.0) as u64);
            if let Some(secs) = pending_duration {
                total_duration_secs += secs.max(0.0);
            }
            segments.push(MediaSegment { url, duration_ms });
        }
        pending_duration = None;
    }

    if segments.is_empty() {
        return Err(DownloadError::new(
            "la lista HLS no contiene segmentos descargables",
        ));
    }
    Ok(MediaPlaylist {
        segments,
        init,
        total_duration_secs,
    })
}

fn cancelled() -> DownloadError {
    DownloadError::new("cancelado")
}

fn fetch_text(
    url: &str,
    referer: Option<&str>,
    ctx: &dyn Progress,
) -> Result<(String, String), DownloadError> {
    if ctx.is_cancelled() {
        return Err(cancelled());
    }
    let agent = http_agent();
    let mut request = agent.get(url);
    if let Some(referer) = referer.filter(|r| !r.trim().is_empty()) {
        request = request.header("Referer", referer);
    }
    let mut response = request
        .call()
        .map_err(|error| DownloadError::new(format!("no se pudo obtener la lista HLS: {error}")))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(DownloadError::new(format!(
            "la lista HLS respondió {status} ({})",
            response
                .status()
                .canonical_reason()
                .unwrap_or("sin descripción")
        )));
    }
    let final_url = response.get_uri().to_string();
    let mut reader = response.body_mut().as_reader();
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&buffer[..n]);
                if bytes.len() > PLAYLIST_LIMIT {
                    return Err(DownloadError::new("la lista HLS es demasiado grande"));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(DownloadError::new(format!(
                    "se cortó la descarga de la lista HLS: {error}"
                )));
            }
        }
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), final_url))
}

/// Descarga una URL al archivo `out` en streaming; devuelve los bytes escritos.
fn fetch_into(
    url: &str,
    referer: Option<&str>,
    ctx: &dyn Progress,
    out: &mut File,
    on_chunk: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, DownloadError> {
    if ctx.is_cancelled() {
        return Err(cancelled());
    }
    let agent = http_agent();
    let mut request = agent.get(url);
    if let Some(referer) = referer.filter(|r| !r.trim().is_empty()) {
        request = request.header("Referer", referer);
    }
    let mut response = request.call().map_err(|error| {
        DownloadError::new(format!("no se pudo descargar el segmento: {error}"))
    })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(DownloadError::new(format!(
            "el segmento HLS respondió {status} ({})",
            response
                .status()
                .canonical_reason()
                .unwrap_or("sin descripción")
        )));
    }
    let expected = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let mut reader = response.body_mut().as_reader();
    let mut buffer = [0u8; COPY_BUFFER];
    let mut downloaded = 0u64;
    loop {
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                out.write_all(&buffer[..n]).map_err(|error| {
                    DownloadError::new(format!("no se pudo escribir el vídeo temporal: {error}"))
                })?;
                downloaded += n as u64;
                on_chunk(downloaded, expected);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(DownloadError::new(format!(
                    "se interrumpió la descarga de un segmento HLS: {error}"
                )));
            }
        }
    }
    if let Some(expected) = expected
        && downloaded < expected
    {
        return Err(DownloadError::new(format!(
            "segmento HLS incompleto: {downloaded} de {expected} bytes"
        )));
    }
    Ok(downloaded)
}

/// Directorio temporal que se elimina al salir del ámbito.
struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn temp_dir_for_hls() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("dux-hls-{}-{nanos}", std::process::id()))
}

fn output_name_from_url(url: &str) -> String {
    let stem = url::Url::parse(url.trim())
        .ok()
        .and_then(|parsed| {
            parsed
                .path_segments()
                .and_then(|mut segments| segments.next_back())
                .map(str::to_string)
        })
        .and_then(|segment| {
            let without_query = segment.split('?').next().unwrap_or(&segment);
            let path = Path::new(without_query);
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let stem = sanitize_filename(&stem).unwrap_or_else(|| "video".to_string());
    let base = stem
        .rsplit_once('.')
        .map(|(left, _)| left.to_string())
        .unwrap_or(stem);
    format!("{base}.mp4")
}

fn stderr_summary(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let tail = lines
        .iter()
        .rev()
        .take(3)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join(" | ");
    if tail.chars().count() > 320 {
        let cut: String = tail.chars().take(320).collect();
        format!("{cut}...")
    } else if tail.is_empty() {
        "sin detalle".to_string()
    } else {
        tail
    }
}

fn remux_args(input: &Path, output: &Path, with_bsf: bool) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-i".to_string(),
        input.to_string_lossy().into_owned(),
        "-c".to_string(),
        "copy".to_string(),
    ];
    if with_bsf {
        args.push("-bsf:a".to_string());
        args.push("aac_adtstoasc".to_string());
    }
    args.push(output.to_string_lossy().into_owned());
    args
}

fn run_ffmpeg(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    with_bsf: bool,
    ctx: &dyn Progress,
) -> Result<(), String> {
    let spec = CommandSpec::new(ffmpeg).args(remux_args(input, output, with_bsf));
    match process::run(&spec, &ctx.cancel_token(), &mut |_, _| {}) {
        Ok(result) if result.success => {
            let written = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            if written > 0 {
                Ok(())
            } else {
                Err("ffmpeg terminó sin generar el archivo MP4".to_string())
            }
        }
        Ok(result) => Err(stderr_summary(&result.stderr)),
        Err(ProcessError::Cancelled) => Err("cancelado".to_string()),
        Err(error) => Err(error.to_string()),
    }
}

/// Backend para listas HLS (`.m3u8`) con remux a MP4 mediante el sidecar `ffmpeg`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HlsBackend;

impl HlsBackend {
    pub fn new() -> Self {
        Self
    }
}

impl DownloadBackend for HlsBackend {
    fn name(&self) -> &'static str {
        "hls"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_http_url(url) && is_hls_url(url)
    }

    fn formats(&self, url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError> {
        if !is_http_url(url) {
            return Err(DownloadError::new(format!("URL HLS no soportada: {url}")));
        }
        let (text, final_url) = fetch_text(url, None, ctx)?;
        if is_master_playlist(&text) {
            let variants = parse_master_playlist(&text, &final_url);
            if variants.is_empty() {
                return Err(DownloadError::new(
                    "la lista maestra HLS no contiene variantes válidas",
                ));
            }
            let mut pairs: Vec<(StreamVariant, DownloadFormat)> = variants
                .into_iter()
                .map(|variant| {
                    let label = if let Some(height) = variant.height {
                        format!("{height}p")
                    } else if let Some(bandwidth) = variant.bandwidth {
                        format!("{} kbps", bandwidth / 1000)
                    } else if let Some(name) = &variant.name {
                        name.clone()
                    } else {
                        "HLS".to_string()
                    };
                    let mut format =
                        DownloadFormat::new(variant.url.clone(), label, "mp4", DownloadKind::Video);
                    if let Some(height) = variant.height {
                        format = format.with_height(height);
                    }
                    if let Some(bandwidth) = variant.bandwidth {
                        format = format.with_bitrate_kbps((bandwidth / 1000) as u32);
                    }
                    (variant, format)
                })
                .collect();
            // Mejor calidad primero: altura y ancho de banda descendentes.
            pairs.sort_by(|a, b| {
                b.0.height
                    .cmp(&a.0.height)
                    .then(b.0.bandwidth.cmp(&a.0.bandwidth))
            });
            Ok(pairs.into_iter().map(|(_, format)| format).collect())
        } else {
            parse_media_playlist(&text, &final_url)?;
            Ok(vec![DownloadFormat::new(
                "source",
                "Vídeo HLS",
                "mp4",
                DownloadKind::Video,
            )])
        }
    }

    fn run(
        &self,
        request: &DownloadRequest,
        ctx: &dyn Progress,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, DownloadError> {
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        if !is_http_url(&request.url) {
            return Err(DownloadError::new(format!(
                "URL HLS no soportada: {}",
                request.url
            )));
        }
        let ffmpeg = require_sidecar("ffmpeg")?;

        // La variante elegida en una lista maestra es en sí otra lista de medios.
        let selected_is_url =
            request.format.id.starts_with("http://") || request.format.id.starts_with("https://");
        let media_url = if selected_is_url {
            request.format.id.clone()
        } else {
            request.url.clone()
        };
        let (text, final_media_url) = fetch_text(&media_url, request.referer.as_deref(), ctx)?;
        let playlist = if is_master_playlist(&text) {
            // Si la URL elegida seguía siendo maestra, se toma la mejor variante.
            let variants = parse_master_playlist(&text, &final_media_url);
            variants
                .into_iter()
                .max_by_key(|variant| (variant.height, variant.bandwidth))
                .ok_or_else(|| {
                    DownloadError::new("la lista maestra HLS no contiene variantes válidas")
                })?
                .url
        } else {
            media_url.clone()
        };
        let (media_text, media_base) = if playlist == media_url {
            (text, final_media_url)
        } else {
            fetch_text(&playlist, request.referer.as_deref(), ctx)?
        };
        let parsed = parse_media_playlist(&media_text, &media_base)?;

        let tmp_dir = temp_dir_for_hls();
        fs::create_dir_all(&tmp_dir).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear la carpeta temporal {}: {error}",
                tmp_dir.display()
            ))
        })?;
        let _guard = TempDirGuard(tmp_dir.clone());
        let input_path = tmp_dir.join("entrada.ts");
        let mut input = File::create(&input_path).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear el archivo temporal {}: {error}",
                input_path.display()
            ))
        })?;

        let total_segments = parsed.segments.len().max(1);
        let mut downloaded_total = 0u64;
        let mut last_emit = Instant::now() - REPORT_INTERVAL;
        let mut sample_time = Instant::now();
        let mut sample_bytes = 0u64;
        let mut speed = 0.0f64;

        if let Some(init) = &parsed.init {
            let mut on_chunk = |_bytes: u64, _total: Option<u64>| {};
            let written = fetch_into(
                init,
                request.referer.as_deref(),
                ctx,
                &mut input,
                &mut on_chunk,
            )?;
            downloaded_total += written;
        }

        for (index, segment) in parsed.segments.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(cancelled());
            }
            let base_fraction = index as f32 / total_segments as f32;
            let weight = 1.0f32 / total_segments as f32;
            let mut on_chunk = |bytes: u64, expected: Option<u64>| {
                downloaded_total += bytes;
                let now = Instant::now();
                if now.duration_since(last_emit) >= REPORT_INTERVAL {
                    let elapsed = now.duration_since(sample_time).as_secs_f64();
                    if elapsed >= 0.05 {
                        speed = downloaded_total.saturating_sub(sample_bytes) as f64 / elapsed;
                        sample_time = now;
                        sample_bytes = downloaded_total;
                    }
                    let within = expected
                        .filter(|total| *total > 0)
                        .map(|total| (bytes as f32 / total as f32).clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    let fraction =
                        (base_fraction + weight * within).clamp(0.0, 1.0) * DOWNLOAD_SHARE;
                    last_emit = now;
                    on_progress(DownloadProgress {
                        fraction: Some(fraction),
                        downloaded_bytes: Some(downloaded_total),
                        total_bytes: None,
                        speed_bytes_per_sec: Some(speed),
                        eta_secs: None,
                        message: String::new(),
                    });
                }
            };
            fetch_into(
                &segment.url,
                request.referer.as_deref(),
                ctx,
                &mut input,
                &mut on_chunk,
            )?;
            // Aviso al cerrar cada segmento para que el progreso no quede congelado.
            let fraction =
                ((index + 1) as f32 / total_segments as f32).clamp(0.0, 1.0) * DOWNLOAD_SHARE;
            let now = Instant::now();
            let elapsed = now.duration_since(sample_time).as_secs_f64();
            if elapsed >= 0.05 {
                speed = downloaded_total.saturating_sub(sample_bytes) as f64 / elapsed;
                sample_time = now;
                sample_bytes = downloaded_total;
            }
            last_emit = now;
            on_progress(DownloadProgress {
                fraction: Some(fraction),
                downloaded_bytes: Some(downloaded_total),
                total_bytes: None,
                speed_bytes_per_sec: Some(speed),
                eta_secs: None,
                message: String::new(),
            });
        }
        input.flush().map_err(|error| {
            DownloadError::new(format!("no se pudo cerrar el vídeo temporal: {error}"))
        })?;
        drop(input);
        if ctx.is_cancelled() {
            return Err(cancelled());
        }

        fs::create_dir_all(&request.output_dir).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear la carpeta {}: {error}",
                request.output_dir.display()
            ))
        })?;
        // El nombre de salida sale de la URL original (la playlist maestra o la de medios).
        let output = unique_path(&request.output_dir, &output_name_from_url(&request.url));

        on_progress(DownloadProgress {
            fraction: Some(DOWNLOAD_SHARE),
            downloaded_bytes: Some(downloaded_total),
            total_bytes: None,
            speed_bytes_per_sec: Some(0.0),
            eta_secs: None,
            message: String::new(),
        });

        // Primer intento con el filtro AAC; si ffmpeg falla, se reintenta sin él.
        let first = run_ffmpeg(&ffmpeg, &input_path, &output, true, ctx);
        let result = match first {
            Ok(()) => Ok(()),
            Err(message) if message == "cancelado" => Err(message),
            Err(_) => {
                let _ = fs::remove_file(&output);
                run_ffmpeg(&ffmpeg, &input_path, &output, false, ctx)
            }
        };
        if let Err(message) = result {
            let _ = fs::remove_file(&output);
            if ctx.is_cancelled() || message == "cancelado" {
                return Err(cancelled());
            }
            return Err(DownloadError::new(format!(
                "no se pudo convertir el HLS a MP4 con ffmpeg: {message}"
            )));
        }

        let size = fs::metadata(&output)
            .map(|m| m.len())
            .unwrap_or(downloaded_total);
        on_progress(DownloadProgress {
            fraction: Some(1.0),
            downloaded_bytes: Some(size),
            total_bytes: Some(size),
            speed_bytes_per_sec: Some(0.0),
            eta_secs: Some(0),
            message: String::new(),
        });
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = "#EXTM3U
#EXT-X-VERSION:3
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"
360p/index.m3u8
#EXT-X-STREAM-INF:NAME=\"HD\",BANDWIDTH=5000000,RESOLUTION=1920x1080
hd/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720
https://cdn.test/720.m3u8
";

    const MEDIA: &str = "#EXTM3U
#EXT-X-VERSION:7
#EXT-X-TARGETDURATION:4
#EXT-X-MEDIA-SEQUENCE:0
#EXT-X-MAP:URI=\"init.mp4\"
#EXT-X-KEY:METHOD=NONE
#EXTINF:4.0,
seg0.ts
#EXTINF:3.5,
sub/seg1.ts
#EXTINF:2.0,
https://otro.test/seg2.ts
#EXT-X-ENDLIST
";

    #[test]
    fn parsea_lista_maestra() {
        assert!(is_master_playlist(MASTER));
        let variants = parse_master_playlist(MASTER, "https://ejemplo.test/hls/master.m3u8");
        assert_eq!(variants.len(), 3);
        assert_eq!(variants[0].url, "https://ejemplo.test/hls/360p/index.m3u8");
        assert_eq!(variants[0].bandwidth, Some(800_000));
        assert_eq!(variants[0].height, Some(360));
        assert_eq!(variants[0].width, Some(640));
        assert_eq!(variants[1].name.as_deref(), Some("HD"));
        assert_eq!(variants[1].height, Some(1080));
        assert_eq!(variants[2].url, "https://cdn.test/720.m3u8");
        assert_eq!(variants[2].height, Some(720));
    }

    #[test]
    fn parsea_lista_de_medios_con_init_y_duraciones() {
        assert!(!is_master_playlist(MEDIA));
        let playlist =
            parse_media_playlist(MEDIA, "https://ejemplo.test/hls/720/index.m3u8").unwrap();
        assert_eq!(playlist.segments.len(), 3);
        assert_eq!(
            playlist.segments[0].url,
            "https://ejemplo.test/hls/720/seg0.ts"
        );
        assert_eq!(
            playlist.segments[1].url,
            "https://ejemplo.test/hls/720/sub/seg1.ts"
        );
        assert_eq!(playlist.segments[2].url, "https://otro.test/seg2.ts");
        assert_eq!(playlist.segments[0].duration_ms, Some(4000));
        assert_eq!(playlist.segments[1].duration_ms, Some(3500));
        assert_eq!(playlist.segments[2].duration_ms, Some(2000));
        assert_eq!(
            playlist.init.as_deref(),
            Some("https://ejemplo.test/hls/720/init.mp4")
        );
        assert!((playlist.total_duration_secs - 9.5).abs() < 1e-6);
    }

    #[test]
    fn rechaza_cifrado_y_byterange_y_listas_vacias() {
        let encrypted = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.key\"\n#EXTINF:2,\na.ts\n";
        let error = parse_media_playlist(encrypted, "https://x.test/a.m3u8").unwrap_err();
        assert!(error.to_string().contains("AES-128"));

        let byterange = "#EXTM3U\n#EXT-X-BYTERANGE:100@0\n#EXTINF:2,\na.ts\n";
        assert!(parse_media_playlist(byterange, "https://x.test/a.m3u8").is_err());

        let empty = "#EXTM3U\n#EXT-X-ENDLIST\n";
        assert!(parse_media_playlist(empty, "https://x.test/a.m3u8").is_err());

        let two_maps = "#EXTM3U\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXTINF:2,\na.ts\n#EXT-X-MAP:URI=\"b.mp4\"\n#EXTINF:2,\nb.ts\n";
        assert!(parse_media_playlist(two_maps, "https://x.test/a.m3u8").is_err());
    }

    #[test]
    fn nombre_de_salida_desde_la_url() {
        assert_eq!(
            output_name_from_url("https://x.test/ver/video final/index.m3u8?token=1"),
            "index.mp4"
        );
        assert_eq!(output_name_from_url("https://x.test/"), "video.mp4");
    }

    #[test]
    fn argumentos_ffmpeg_con_y_sin_filtro_aac() {
        let input = Path::new(r"C:\tmp\entrada.ts");
        let output = Path::new(r"C:\salida\video.mp4");
        let with_bsf = remux_args(input, output, true);
        assert!(
            with_bsf
                .windows(2)
                .any(|pair| pair == ["-bsf:a", "aac_adtstoasc"])
        );
        assert_eq!(with_bsf.last().unwrap(), r"C:\salida\video.mp4");
        let without = remux_args(input, output, false);
        assert!(!without.iter().any(|arg| arg == "-bsf:a"));
        assert!(without.windows(2).any(|pair| pair == ["-c", "copy"]));
    }

    #[test]
    fn resumen_de_errores_ffmpeg() {
        assert_eq!(stderr_summary("  "), "sin detalle");
        let summary = stderr_summary("linea1\nlinea2\nlinea3\nlinea4\n");
        assert!(summary.contains("linea2"));
        assert!(summary.contains("linea4"));
        assert!(!summary.contains("linea1"));
    }
}
