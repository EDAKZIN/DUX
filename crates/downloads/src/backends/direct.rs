//! Backend de descarga HTTP/HTTPS directa: streaming a disco, `.part` + `Range`,
//! detección de tipo por Content-Type, extensión y sniffing de los primeros bytes.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;
use ureq::ResponseExt;

use super::{
    http_agent, is_hls_url, is_http_url, kind_for_extension, part_path_for, sanitize_filename,
    unique_path, url_extension,
};

/// Tamaño máximo de la cabecera que se inspecciona para detectar el tipo.
const HEAD_LIMIT: usize = 1024;
const COPY_BUFFER: usize = 64 * 1024;
/// Intervalo mínimo entre avisos de progreso.
const REPORT_INTERVAL: Duration = Duration::from_millis(50);

/// Extensión poco fiable: si el nombre acaba así, se corrige con el Content-Type o el sniffing.
const GENERIC_EXTENSIONS: &[&str] = &[
    "bin", "php", "asp", "aspx", "jsp", "cgi", "do", "action", "download", "dat", "tmp",
];

/// Aviso al motor de la ruta del archivo parcial elegida (para poder limpiarlo o reanudarlo).
pub type PartHook = Arc<dyn Fn(PathBuf) + Send + Sync>;

/// Backend directo. `with_resume_part` permite al motor indicar el `.part` exacto a reanudar
/// (por ejemplo si el nombre original vino de `Content-Disposition`).
#[derive(Clone, Default)]
pub struct DirectBackend {
    part_hook: Option<PartHook>,
    resume_part: Option<PathBuf>,
}

impl DirectBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_part_hook(mut self, hook: PartHook) -> Self {
        self.part_hook = Some(hook);
        self
    }

    pub fn with_resume_part(mut self, part: PathBuf) -> Self {
        self.resume_part = Some(part);
        self
    }
}

/// Tipo detectado por los primeros bytes del contenido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SniffedType {
    pub extension: &'static str,
    pub kind: DownloadKind,
}

/// Detecta tipos habituales por firma binaria. `None` si no se reconoce.
pub fn sniff_bytes(head: &[u8]) -> Option<SniffedType> {
    let sniffed = |extension, kind| Some(SniffedType { extension, kind });
    if head.starts_with(b"%PDF-") {
        return sniffed("pdf", DownloadKind::File);
    }
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return sniffed("png", DownloadKind::Images);
    }
    if head.starts_with(b"\xFF\xD8\xFF") {
        return sniffed("jpg", DownloadKind::Images);
    }
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return sniffed("gif", DownloadKind::Images);
    }
    if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return sniffed("webp", DownloadKind::Images);
    }
    if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        return sniffed("wav", DownloadKind::Audio);
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        // MP4/ISO-BMFF: audio M4A si la marca es `M4A `, vídeo en el resto.
        if &head[8..12] == b"M4A " {
            return sniffed("m4a", DownloadKind::Audio);
        }
        return sniffed("mp4", DownloadKind::Video);
    }
    if head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0)
    {
        return sniffed("mp3", DownloadKind::Audio);
    }
    if head.starts_with(b"fLaC") {
        return sniffed("flac", DownloadKind::Audio);
    }
    if head.starts_with(b"OggS") {
        return sniffed("ogg", DownloadKind::Audio);
    }
    if head.starts_with(&[0x1F, 0x8B]) {
        return sniffed("gz", DownloadKind::File);
    }
    if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        return sniffed("7z", DownloadKind::File);
    }
    if head.starts_with(b"Rar!\x1A\x07") {
        return sniffed("rar", DownloadKind::File);
    }
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return sniffed("zip", DownloadKind::File);
    }
    if looks_like_html(head) {
        return sniffed("html", DownloadKind::File);
    }
    None
}

fn looks_like_html(head: &[u8]) -> bool {
    let sample = &head[..head.len().min(512)];
    let text = String::from_utf8_lossy(sample);
    let text = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    text.starts_with("<!doctype html") || text.starts_with("<html") || text.starts_with("<head")
}

/// Extensión sugerida por un `Content-Type`.
pub fn extension_from_content_type(content_type: &str) -> Option<&'static str> {
    let mime = content_type.split(';').next()?.trim().to_ascii_lowercase();
    let ext = match mime.as_str() {
        "application/pdf" => "pdf",
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/svg+xml" => "svg",
        "image/avif" => "avif",
        "image/heic" => "heic",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        "video/mp2t" => "ts",
        "video/x-msvideo" => "avi",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" => "m4a",
        "audio/aac" => "aac",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/x-7z-compressed" => "7z",
        "application/x-rar-compressed" | "application/vnd.rar" => "rar",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/x-tar" => "tar",
        "application/epub+zip" => "epub",
        "application/msword" => "doc",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.ms-powerpoint" => "ppt",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        "text/plain" => "txt",
        "text/csv" => "csv",
        "application/json" => "json",
        "application/xml" | "text/xml" => "xml",
        "text/html" | "application/xhtml+xml" => "html",
        "application/x-msdownload" | "application/vnd.microsoft.portable-executable" => "exe",
        "application/x-iso9660-image" => "iso",
        "application/vnd.android.package-archive" => "apk",
        _ => return None,
    };
    Some(ext)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push(high * 16 + low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extrae el nombre de archivo de una cabecera `Content-Disposition` (RFC 6266).
/// Prefiere `filename*` (con codificación porcentual) sobre `filename`.
pub fn filename_from_content_disposition(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut index = 0;
    let mut plain: Option<String> = None;
    let mut extended: Option<String> = None;
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index] == b';' || bytes[index].is_ascii_whitespace()) {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let key_start = index;
        while index < bytes.len() && bytes[index] != b'=' && bytes[index] != b';' {
            index += 1;
        }
        let key = value[key_start..index].trim().to_ascii_lowercase();
        if index >= bytes.len() || bytes[index] != b'=' {
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let raw = if index < bytes.len() && bytes[index] == b'"' {
            index += 1;
            let mut text = String::new();
            while index < bytes.len() && bytes[index] != b'"' {
                if bytes[index] == b'\\' && index + 1 < bytes.len() {
                    index += 1;
                }
                let ch = value[index..].chars().next().unwrap_or_default();
                text.push(ch);
                index += ch.len_utf8();
            }
            if index < bytes.len() {
                index += 1;
            }
            text
        } else {
            let start = index;
            while index < bytes.len() && bytes[index] != b';' {
                index += 1;
            }
            value[start..index].trim().to_string()
        };
        if key == "filename*" && extended.is_none() {
            let encoded = raw
                .split_once("''")
                .map(|(_, rest)| rest)
                .unwrap_or(raw.as_str());
            extended = Some(percent_decode(encoded));
        } else if key == "filename" && plain.is_none() {
            plain = Some(raw);
        }
    }
    extended.or(plain)
}

fn url_filename(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let segment = parsed.path_segments()?.next_back()?;
    if segment.is_empty() {
        return None;
    }
    Some(percent_decode(segment))
}

fn extension_of(filename: &str) -> Option<String> {
    let (_, ext) = filename.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    if ext.is_empty() || ext.len() > 8 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(ext)
}

fn replace_extension(filename: &str, new_extension: &str) -> String {
    match filename.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 8
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            format!("{stem}.{new_extension}")
        }
        _ => format!("{filename}.{new_extension}"),
    }
}

/// Decide el nombre de archivo final: Content-Disposition, ruta de la URL y Content-Type.
pub fn detect_filename(
    disposition: Option<&str>,
    final_url: &str,
    content_type: Option<&str>,
) -> String {
    let from_disposition = disposition
        .and_then(filename_from_content_disposition)
        .and_then(|name| sanitize_filename(&name));
    let from_url = url_filename(final_url).and_then(|name| sanitize_filename(&name));
    let mime_ext = content_type.and_then(extension_from_content_type);
    let mut name = from_disposition
        .or(from_url)
        .unwrap_or_else(|| "descarga".to_string());
    if extension_of(&name).is_none()
        && let Some(ext) = mime_ext
    {
        name = format!("{name}.{ext}");
    }
    name
}

/// Corrige la extensión con el tipo detectado por sniffing cuando el nombre no tenía extensión
/// o tenía una extensión genérica de descarga (`bin`, `php`, `dat`...).
pub fn apply_sniff(current: &str, sniffed: Option<SniffedType>) -> String {
    let Some(sniffed) = sniffed else {
        return current.to_string();
    };
    match extension_of(current) {
        None => format!("{current}.{}", sniffed.extension),
        Some(ext) => {
            if GENERIC_EXTENSIONS.contains(&ext.as_str()) && ext != sniffed.extension {
                replace_extension(current, sniffed.extension)
            } else {
                current.to_string()
            }
        }
    }
}

/// Total de bytes a partir de `Content-Range: bytes 0-99/1234`.
pub fn parse_content_range_total(value: &str) -> Option<u64> {
    let (_, total) = value.rsplit_once('/')?;
    let total = total.trim();
    if total == "*" {
        return None;
    }
    total.parse::<u64>().ok()
}

/// Formato genérico que ofrece el backend directo.
pub fn direct_format(url: &str) -> DownloadFormat {
    let ext = url_extension(url).unwrap_or_else(|| "bin".to_string());
    let kind = kind_for_extension(&ext);
    // Etiqueta fija traducida por la interfaz con la clave `downloads.format.file`.
    DownloadFormat::new("direct", "Archivo", ext, kind)
}

fn header_value(response: &ureq::http::Response<ureq::Body>, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

fn cancelled_error() -> DownloadError {
    DownloadError::new("cancelado")
}

fn file_len(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

fn read_prefix(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0u8; limit];
    let mut len = 0;
    while len < buffer.len() {
        match file.read(&mut buffer[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    buffer.truncate(len);
    Ok(buffer)
}

fn send_request(
    agent: &ureq::Agent,
    url: &str,
    referer: Option<&str>,
    range_from: u64,
) -> Result<ureq::http::Response<ureq::Body>, DownloadError> {
    let mut request = agent.get(url);
    if let Some(referer) = referer.filter(|r| !r.trim().is_empty()) {
        request = request.header("Referer", referer);
    }
    if range_from > 0 {
        request = request.header("Range", &format!("bytes={range_from}-"));
    }
    request.call().map_err(|error| {
        DownloadError::new(format!("no se pudo conectar con el servidor: {error}"))
    })
}

fn status_error(status: u16, reason: Option<&str>) -> DownloadError {
    let reason = reason.unwrap_or("sin descripción");
    DownloadError::new(format!(
        "el servidor respondió {status} ({reason}) en lugar del archivo"
    ))
}

fn final_name_from_part(part: &Path) -> String {
    let name = part
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let trimmed = name.strip_suffix(".part").unwrap_or(&name).to_string();
    sanitize_filename(&trimmed).unwrap_or_else(|| "descarga".to_string())
}

/// Avisa del progreso como mucho cada `REPORT_INTERVAL`, salvo que `force` sea verdadero.
#[allow(clippy::too_many_arguments)]
fn report_progress(
    downloaded: u64,
    total: Option<u64>,
    force: bool,
    last_emit: &mut Instant,
    sample_time: &mut Instant,
    sample_bytes: &mut u64,
    speed: &mut f64,
    on_progress: &mut dyn FnMut(DownloadProgress),
) {
    let now = Instant::now();
    if !force && now.duration_since(*last_emit) < REPORT_INTERVAL {
        return;
    }
    let elapsed = now.duration_since(*sample_time).as_secs_f64();
    if elapsed >= 0.05 {
        let bytes = downloaded.saturating_sub(*sample_bytes) as f64;
        *speed = bytes / elapsed;
        *sample_time = now;
        *sample_bytes = downloaded;
    }
    let fraction = total.map(|t| {
        if t == 0 {
            1.0
        } else {
            (downloaded as f64 / t as f64).clamp(0.0, 1.0) as f32
        }
    });
    let eta_secs = total.and_then(|t| {
        if t <= downloaded {
            Some(0)
        } else if *speed > 1.0 {
            Some(((t - downloaded) as f64 / *speed) as u64)
        } else {
            None
        }
    });
    *last_emit = now;
    on_progress(DownloadProgress {
        fraction,
        downloaded_bytes: Some(downloaded),
        total_bytes: total,
        speed_bytes_per_sec: Some(*speed),
        eta_secs,
        message: String::new(),
    });
}

impl DownloadBackend for DirectBackend {
    fn name(&self) -> &'static str {
        "direct"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_http_url(url) && !is_hls_url(url)
    }

    fn formats(&self, url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError> {
        if ctx.is_cancelled() {
            return Err(cancelled_error());
        }
        if !is_http_url(url) {
            return Err(DownloadError::new(format!(
                "URL no soportada para descarga directa: {url}"
            )));
        }
        Ok(vec![direct_format(url)])
    }

    fn run(
        &self,
        request: &DownloadRequest,
        ctx: &dyn Progress,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, DownloadError> {
        if ctx.is_cancelled() {
            return Err(cancelled_error());
        }
        let url = request.url.trim();
        if !is_http_url(url) {
            return Err(DownloadError::new(format!(
                "URL no soportada para descarga directa: {url}"
            )));
        }
        fs::create_dir_all(&request.output_dir).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear la carpeta {}: {error}",
                request.output_dir.display()
            ))
        })?;

        // Punto de partida: `.part` indicado por el motor o deducido de la URL.
        let hint_part = self
            .resume_part
            .clone()
            .filter(|path| file_len(path).is_some());
        let hint_used = hint_part.is_some();
        let (initial_part, initial_existing) = match &hint_part {
            Some(path) => (path.clone(), file_len(path).unwrap_or(0)),
            None => {
                let pre_name = detect_filename(None, url, None);
                let part = part_path_for(&request.output_dir.join(pre_name));
                let len = file_len(&part).unwrap_or(0);
                (part, len)
            }
        };
        let mut existing = initial_existing;

        let agent = http_agent();
        let mut response = send_request(&agent, url, request.referer.as_deref(), existing)?;
        let status = response.status().as_u16();
        if status != 200 && status != 206 {
            return Err(status_error(status, response.status().canonical_reason()));
        }
        let continued = status == 206 && existing > 0;
        if !continued {
            existing = 0;
        }

        let content_type = header_value(&response, "content-type");
        let disposition = header_value(&response, "content-disposition");
        let final_url = response.get_uri().to_string();
        let content_length = header_value(&response, "content-length")
            .and_then(|value| value.trim().parse::<u64>().ok());
        let content_range_total = header_value(&response, "content-range")
            .and_then(|value| parse_content_range_total(&value));
        let total = if continued {
            content_range_total.or_else(|| content_length.map(|length| existing + length))
        } else if status == 206 {
            content_range_total.or(content_length)
        } else {
            content_length
        };

        let mut desired =
            detect_filename(disposition.as_deref(), &final_url, content_type.as_deref());
        if continued && hint_used {
            desired = final_name_from_part(&initial_part);
        }

        // Si había un parcial previo y el servidor ignoró el Range (200), se descarta.
        if !continued && initial_existing > 0 {
            let _ = fs::remove_file(&initial_part);
        }

        let mut final_path = unique_path(&request.output_dir, &desired);
        let mut part_path = part_path_for(&final_path);
        if continued
            && part_path != initial_part
            && let Err(error) = fs::rename(&initial_part, &part_path)
        {
            return Err(DownloadError::new(format!(
                "no se pudo preparar el archivo parcial {}: {error}",
                part_path.display()
            )));
        }

        // Primeros bytes de la respuesta (se escriben tal cual al archivo).
        let mut reader = response.body_mut().as_reader();
        let mut head = vec![0u8; HEAD_LIMIT];
        let mut head_len = 0;
        while head_len < HEAD_LIMIT {
            match reader.read(&mut head[head_len..]) {
                Ok(0) => break,
                Ok(n) => head_len += n,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    return Err(DownloadError::new(format!(
                        "se cortó la conexión al empezar la descarga: {error}"
                    )));
                }
            }
        }
        head.truncate(head_len);

        // Sniffing: del parcial existente si se reanuda, o de la cabecera recién leída.
        let sniff_source = if continued {
            read_prefix(&part_path, HEAD_LIMIT).unwrap_or_else(|_| head.clone())
        } else {
            head.clone()
        };
        let corrected = apply_sniff(&desired, sniff_bytes(&sniff_source));
        if corrected != desired {
            desired = corrected;
            let new_final = unique_path(&request.output_dir, &desired);
            let new_part = part_path_for(&new_final);
            if continued && part_path != new_part {
                fs::rename(&part_path, &new_part).map_err(|error| {
                    DownloadError::new(format!(
                        "no se pudo renombrar el archivo parcial {}: {error}",
                        new_part.display()
                    ))
                })?;
            }
            final_path = new_final;
            part_path = new_part;
        }

        if ctx.is_cancelled() {
            return Err(cancelled_error());
        }
        if let Some(hook) = &self.part_hook {
            hook(part_path.clone());
        }

        if total == Some(0) && head.is_empty() && !continued {
            // Archivo vacío legítimo: se crea y se termina.
            File::create(&part_path).map_err(|error| {
                DownloadError::new(format!("no se pudo crear {}: {error}", part_path.display()))
            })?;
            fs::rename(&part_path, &final_path).map_err(|error| {
                DownloadError::new(format!(
                    "no se pudo guardar {}: {error}",
                    final_path.display()
                ))
            })?;
            on_progress(DownloadProgress {
                fraction: Some(1.0),
                downloaded_bytes: Some(0),
                total_bytes: Some(0),
                speed_bytes_per_sec: Some(0.0),
                eta_secs: Some(0),
                message: String::new(),
            });
            return Ok(final_path);
        }

        let mut file = if continued {
            OpenOptions::new().append(true).open(&part_path)
        } else {
            File::create(&part_path)
        }
        .map_err(|error| {
            DownloadError::new(format!(
                "no se pudo abrir el archivo parcial {}: {error}",
                part_path.display()
            ))
        })?;

        let mut downloaded = existing;
        if !head.is_empty() {
            file.write_all(&head).map_err(|error| {
                DownloadError::new(format!(
                    "no se pudo escribir en {}: {error}",
                    part_path.display()
                ))
            })?;
            downloaded += head.len() as u64;
        }

        let now = Instant::now();
        let mut last_emit = now - REPORT_INTERVAL;
        let mut sample_time = now;
        let mut sample_bytes = downloaded;
        let mut speed = 0.0f64;
        report_progress(
            downloaded,
            total,
            true,
            &mut last_emit,
            &mut sample_time,
            &mut sample_bytes,
            &mut speed,
            on_progress,
        );

        let mut buffer = vec![0u8; COPY_BUFFER];
        loop {
            if ctx.is_cancelled() {
                let _ = file.flush();
                return Err(cancelled_error());
            }
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    file.write_all(&buffer[..n]).map_err(|error| {
                        DownloadError::new(format!(
                            "no se pudo escribir en {}: {error}",
                            part_path.display()
                        ))
                    })?;
                    downloaded += n as u64;
                    report_progress(
                        downloaded,
                        total,
                        false,
                        &mut last_emit,
                        &mut sample_time,
                        &mut sample_bytes,
                        &mut speed,
                        on_progress,
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let _ = file.flush();
                    return Err(DownloadError::new(format!(
                        "se interrumpió la descarga tras {} bytes: {error}",
                        downloaded
                    )));
                }
            }
        }
        file.flush().map_err(|error| {
            DownloadError::new(format!(
                "no se pudo guardar {}: {error}",
                part_path.display()
            ))
        })?;
        drop(file);

        if ctx.is_cancelled() {
            return Err(cancelled_error());
        }
        if let Some(expected) = total
            && downloaded < expected
        {
            return Err(DownloadError::new(format!(
                "la descarga quedó incompleta: {downloaded} de {expected} bytes"
            )));
        }
        report_progress(
            downloaded,
            total.or(Some(downloaded)),
            true,
            &mut last_emit,
            &mut sample_time,
            &mut sample_bytes,
            &mut speed,
            on_progress,
        );
        fs::rename(&part_path, &final_path).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo mover el archivo descargado a {}: {error}",
                final_path.display()
            ))
        })?;
        Ok(final_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_firmas_binarias() {
        assert_eq!(sniff_bytes(b"%PDF-1.7 ...").unwrap().extension, "pdf");
        assert_eq!(
            sniff_bytes(b"\x89PNG\r\n\x1a\nrest").unwrap().kind,
            DownloadKind::Images
        );
        assert_eq!(
            sniff_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().extension,
            "jpg"
        );
        assert_eq!(sniff_bytes(b"GIF89a...").unwrap().extension, "gif");
        assert_eq!(
            sniff_bytes(b"RIFF\0\0\0\0WEBPVP8 ").unwrap().extension,
            "webp"
        );
        assert_eq!(
            sniff_bytes(b"RIFF\0\0\0\0WAVEfmt ").unwrap().extension,
            "wav"
        );
        let mp4 = b"\0\0\0\x18ftypmp42\0\0\0\0";
        assert_eq!(sniff_bytes(mp4).unwrap().kind, DownloadKind::Video);
        assert_eq!(sniff_bytes(mp4).unwrap().extension, "mp4");
        assert_eq!(sniff_bytes(b"ID3\x04\0\0").unwrap().extension, "mp3");
        assert_eq!(sniff_bytes(b"fLaC\0\0").unwrap().kind, DownloadKind::Audio);
        assert_eq!(sniff_bytes(b"OggS\0\0").unwrap().extension, "ogg");
        assert_eq!(sniff_bytes(b"PK\x03\x04rest").unwrap().extension, "zip");
        assert_eq!(sniff_bytes(&[0x1F, 0x8B, 0x08]).unwrap().extension, "gz");
        assert_eq!(
            sniff_bytes(b"  <!DOCTYPE html><html>").unwrap().extension,
            "html"
        );
        assert_eq!(sniff_bytes(b"hola mundo"), None);
    }

    #[test]
    fn mapea_content_type_a_extension() {
        assert_eq!(extension_from_content_type("application/pdf"), Some("pdf"));
        assert_eq!(
            extension_from_content_type("image/jpeg; charset=binary"),
            Some("jpg")
        );
        assert_eq!(extension_from_content_type("video/mp4"), Some("mp4"));
        assert_eq!(extension_from_content_type("audio/mpeg"), Some("mp3"));
        assert_eq!(extension_from_content_type("application/zip"), Some("zip"));
        assert_eq!(
            extension_from_content_type("application/octet-stream"),
            None
        );
    }

    #[test]
    fn extrae_nombre_de_content_disposition() {
        assert_eq!(
            filename_from_content_disposition("attachment; filename=\"informe final.pdf\""),
            Some("informe final.pdf".into())
        );
        assert_eq!(
            filename_from_content_disposition("attachment; filename=plano.zip"),
            Some("plano.zip".into())
        );
        assert_eq!(
            filename_from_content_disposition(
                "attachment; filename=\"fallback.txt\"; filename*=UTF-8''ni%C3%B1o%20raro%20%2B.txt"
            ),
            Some("niño raro +.txt".into())
        );
        assert_eq!(filename_from_content_disposition("inline"), None);
        assert_eq!(
            filename_from_content_disposition("attachment; filename=\"con;punto.txt\"; size=4"),
            Some("con;punto.txt".into())
        );
    }

    #[test]
    fn elige_nombre_entre_cabecera_url_y_tipo() {
        assert_eq!(
            detect_filename(
                Some("attachment; filename=\"otro.pdf\""),
                "https://x.test/descarga?id=1",
                Some("application/pdf")
            ),
            "otro.pdf"
        );
        assert_eq!(
            detect_filename(None, "https://x.test/fotos/playa.jpg?w=800", None),
            "playa.jpg"
        );
        assert_eq!(
            detect_filename(
                None,
                "https://x.test/descarga/archivo",
                Some("application/pdf")
            ),
            "archivo.pdf"
        );
        assert_eq!(detect_filename(None, "https://x.test/", None), "descarga");
    }

    #[test]
    fn corrige_extension_con_sniffing() {
        let pdf = sniff_bytes(b"%PDF-1.7");
        assert_eq!(apply_sniff("archivo.bin", pdf), "archivo.pdf");
        assert_eq!(apply_sniff("archivo", pdf), "archivo.pdf");
        assert_eq!(apply_sniff("archivo.php", pdf), "archivo.pdf");
        assert_eq!(apply_sniff("archivo.mp4", pdf), "archivo.mp4");
        assert_eq!(apply_sniff("archivo.pdf", None), "archivo.pdf");
    }

    #[test]
    fn interpreta_content_range() {
        assert_eq!(parse_content_range_total("bytes 100-199/1000"), Some(1000));
        assert_eq!(parse_content_range_total("bytes 0-0/*"), None);
        assert_eq!(parse_content_range_total("raro"), None);
    }

    #[test]
    fn nombre_final_desde_parcial() {
        assert_eq!(
            final_name_from_part(Path::new(r"C:\d\video final.mp4.part")),
            "video final.mp4"
        );
    }

    #[test]
    fn formato_directo_y_can_handle() {
        let backend = DirectBackend::new();
        assert!(backend.can_handle("https://x.test/a.zip"));
        assert!(!backend.can_handle("https://x.test/a.m3u8"));
        struct Ctx;
        impl Progress for Ctx {
            fn report(&self, _fraction: Option<f32>, _message: &str) {}
            fn cancel_token(&self) -> dux_contracts::task::CancelToken {
                dux_contracts::task::CancelToken::new()
            }
        }
        let formats = backend
            .formats("https://x.test/video.mp4?x=1", &Ctx)
            .unwrap();
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].id, "direct");
        assert_eq!(formats[0].extension, "mp4");
        assert_eq!(formats[0].kind, DownloadKind::Video);
        assert_eq!(formats[0].label, "Archivo");
    }
}
