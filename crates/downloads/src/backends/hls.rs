//! Backend HLS: descarga de playlist maestra o de medios, segmentos a un archivo temporal y
//! remux a MP4 con el sidecar `ffmpeg` propio.
//!
//! Las listas se interpretan con `m3u8-rs`. Limitaciones del motor: no se soportan listas
//! cifradas con AES-128 ni `EXT-X-BYTERANGE`; solo se admite un `EXT-X-MAP` (init fMP4) por lista.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;
use dux_core::process::{self, CommandSpec, ProcessError};
use m3u8_rs::{KeyMethod, Playlist};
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

/// Indica si el texto es una playlist maestra (contiene `#EXT-X-STREAM-INF`).
pub fn is_master_playlist(text: &str) -> bool {
    m3u8_rs::is_master_playlist(text.as_bytes())
}

/// Parsea una playlist maestra con `m3u8-rs` y devuelve sus variantes con URLs absolutas.
pub fn parse_master_playlist(text: &str, base_url: &str) -> Vec<StreamVariant> {
    let Ok(Playlist::MasterPlaylist(master)) = m3u8_rs::parse_playlist_res(text.as_bytes()) else {
        return Vec::new();
    };
    let mut variants = Vec::new();
    for variant in master.variants {
        if variant.is_i_frame {
            continue;
        }
        let Some(url) = resolve_url(base_url, &variant.uri) else {
            continue;
        };
        let name = variant
            .other_attributes
            .as_ref()
            .and_then(|attrs| attrs.get("NAME"))
            .map(|name| name.as_str().to_string());
        let (width, height) = match variant.resolution {
            Some(resolution) => (
                u32::try_from(resolution.width).ok(),
                u32::try_from(resolution.height).ok(),
            ),
            None => (None, None),
        };
        variants.push(StreamVariant {
            url,
            bandwidth: (variant.bandwidth > 0).then_some(variant.bandwidth),
            width,
            height,
            name,
        });
    }
    variants
}

/// `m3u8-rs` 6.0.1 rechaza `#EXT-X-KEY:METHOD=NONE` sin IV; esas líneas no cifran nada y se omiten.
fn strip_none_keys(text: &str) -> Cow<'_, str> {
    let is_none_key = |line: &str| {
        line.trim()
            .strip_prefix("#EXT-X-KEY:")
            .is_some_and(|attrs| {
                attrs
                    .split(',')
                    .any(|attr| attr.trim().eq_ignore_ascii_case("METHOD=NONE"))
            })
    };
    if !text.lines().any(is_none_key) {
        return Cow::Borrowed(text);
    }
    let mut cleaned = String::with_capacity(text.len());
    for line in text.lines() {
        if is_none_key(line) {
            continue;
        }
        cleaned.push_str(line);
        cleaned.push('\n');
    }
    Cow::Owned(cleaned)
}

/// Parsea una playlist de medios con `m3u8-rs`. Falla con un error legible si usa cifrado o rangos no soportados.
pub fn parse_media_playlist(text: &str, base_url: &str) -> Result<MediaPlaylist, DownloadError> {
    let cleaned = strip_none_keys(text);
    let playlist = m3u8_rs::parse_playlist_res(cleaned.as_bytes())
        .map_err(|_| DownloadError::new("la lista HLS no es válida"))?;
    let Playlist::MediaPlaylist(media) = playlist else {
        return Err(DownloadError::new("la lista HLS no es una lista de medios"));
    };
    if media.segments.is_empty() {
        return Err(DownloadError::new(
            "la lista HLS no contiene segmentos descargables",
        ));
    }
    let mut segments = Vec::new();
    let mut init: Option<String> = None;
    let mut total_duration_secs = 0.0f64;
    // `m3u8-rs` reinicia la clave y el mapa en cada segmento; se propagan como manda HLS.
    let mut current_key: Option<m3u8_rs::Key> = None;
    let mut current_map: Option<String> = None;
    for segment in &media.segments {
        if let Some(key) = &segment.key {
            current_key = Some(key.clone());
        }
        if let Some(key) = &current_key
            && !matches!(&key.method, KeyMethod::None)
            && !matches!(&key.method, KeyMethod::Other(name) if name.eq_ignore_ascii_case("NONE"))
        {
            return Err(DownloadError::new(format!(
                "HLS cifrado ({}) no soportado: esta lista requiere AES-128 o DRM",
                key.method
            )));
        }
        if let Some(map) = &segment.map {
            if map.byte_range.is_some() {
                return Err(DownloadError::new(
                    "HLS con EXT-X-BYTERANGE no soportado por el motor",
                ));
            }
            current_map = Some(map.uri.clone());
        }
        if let Some(uri) = &current_map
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
        if segment.byte_range.is_some() {
            return Err(DownloadError::new(
                "HLS con EXT-X-BYTERANGE no soportado por el motor",
            ));
        }
        if let Some(url) = resolve_url(base_url, &segment.uri) {
            let duration = f64::from(segment.duration).max(0.0);
            total_duration_secs += duration;
            segments.push(MediaSegment {
                url,
                // `m3u8-rs` guarda la duración como f32; se redondea a milisegundos.
                duration_ms: Some((duration * 1000.0).round() as u64),
            });
        }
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
    fn propaga_mapa_y_clave_por_todos_los_segmentos() {
        // Un solo EXT-X-MAP se propaga a los segmentos siguientes.
        let con_mapa = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:4\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4.0,\nseg0.m4s\n#EXTINF:4.0,\nseg1.m4s\n#EXT-X-ENDLIST\n";
        let playlist = parse_media_playlist(con_mapa, "https://x.test/a.m3u8").unwrap();
        assert_eq!(playlist.segments.len(), 2);
        assert_eq!(playlist.init.as_deref(), Some("https://x.test/init.mp4"));

        // La clave AES-128 sigue activa en el segundo segmento aunque no se repita la etiqueta.
        let cifrada = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-KEY:METHOD=AES-128,URI=\"clave.key\"\n#EXTINF:4.0,\nseg0.ts\n#EXTINF:4.0,\nseg1.ts\n";
        let error = parse_media_playlist(cifrada, "https://x.test/a.m3u8").unwrap_err();
        assert!(error.to_string().contains("AES-128"), "{error}");

        // BYTERANGE dentro de EXT-X-MAP (atributo) tampoco se admite.
        let mapa_rango =
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"100@0\"\n#EXTINF:4.0,\nseg0.m4s\n";
        assert!(parse_media_playlist(mapa_rango, "https://x.test/a.m3u8").is_err());

        // Lista de medios inválida y lista maestra pasada como de medios.
        assert!(parse_media_playlist("no es una lista", "https://x.test/a.m3u8").is_err());
        assert!(parse_media_playlist(MASTER, "https://x.test/a.m3u8").is_err());
    }

    #[test]
    fn ignora_variantes_i_frame_y_lee_nombres() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000000,RESOLUTION=1280x720,NAME=\"720p\"\n720/index.m3u8\n#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=100000,URI=\"iframe.m3u8\"\n";
        let variants = parse_master_playlist(master, "https://x.test/master.m3u8");
        assert_eq!(variants.len(), 1);
        assert_eq!(variants[0].name.as_deref(), Some("720p"));
        assert_eq!(variants[0].width, Some(1280));
        assert_eq!(variants[0].height, Some(720));
        assert_eq!(variants[0].bandwidth, Some(1_000_000));
        assert_eq!(variants[0].url, "https://x.test/720/index.m3u8");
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
