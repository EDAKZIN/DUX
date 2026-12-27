//! Backends de descarga y utilidades compartidas de red, nombres y clasificación de tipos.

pub mod direct;
pub mod discover;
pub mod engine;
pub mod gallerydl;
pub mod hls;
pub mod pagelist;
pub mod ytdlp;

use std::path::{Path, PathBuf};
use std::time::Duration;

use dux_contracts::download::{DownloadError, DownloadKind};

pub use direct::DirectBackend;
pub use engine::{Engine, GALLERY_FORMAT_ID, probe};
pub use gallerydl::GalleryDlBackend;
pub use hls::HlsBackend;
pub use pagelist::PageListBackend;
pub use ytdlp::YtDlpBackend;

/// User-Agent propio para todas las peticiones HTTP de los backends.
pub const USER_AGENT: &str = "DUX/0.1";

/// Extensiones de archivo directo reconocidas (sin punto y en minúsculas).
/// No incluye páginas HTML: esas se tratan como páginas con recursos.
pub const DIRECT_EXTENSIONS: &[&str] = &[
    // Vídeo
    "mp4", "mkv", "webm", "mov", "m4v", "avi", "flv", "ts", "m2ts", "mpg", "mpeg", "wmv", "3gp",
    "ogv", // Audio
    "mp3", "flac", "wav", "ogg", "oga", "opus", "m4a", "aac", "wma", "aiff", "amr",
    // Imágenes
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tiff", "tif", "svg", "ico", "avif", "heic",
    // Documentos, archivos y otros
    "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "pdf", "epub", "mobi", "doc", "docx", "xls",
    "xlsx", "ppt", "pptx", "txt", "csv", "json", "xml", "md", "iso", "img", "exe", "msi", "apk",
    "torrent", "srt", "vtt", "ass",
];

/// Cliente HTTP con TLS (rustls) y tiempos de espera acotados.
pub(crate) fn http_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(None)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build();
    config.into()
}

/// Indica si la URL usa http o https.
pub fn is_http_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Indica si la URL apunta a una lista de reproducción HLS.
pub fn is_hls_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let path = parsed.path().to_ascii_lowercase();
    path.ends_with(".m3u8") || path.ends_with(".m3u")
}

/// Extensión (sin punto y en minúsculas) del último segmento de la URL, si parece válida.
pub fn url_extension(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let segment = parsed.path_segments()?.next_back()?;
    let (_, ext) = segment.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    let valid = !ext.is_empty() && ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric());
    valid.then_some(ext)
}

/// Indica si la URL tiene una extensión de archivo directo reconocida.
pub fn has_direct_extension(url: &str) -> bool {
    url_extension(url).is_some_and(|ext| DIRECT_EXTENSIONS.contains(&ext.as_str()))
}

/// Tipo de contenido aproximado a partir de la extensión.
pub fn kind_for_extension(ext: &str) -> DownloadKind {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "mkv" | "webm" | "mov" | "m4v" | "avi" | "flv" | "ts" | "m2ts" | "mpg" | "mpeg"
        | "wmv" | "3gp" | "ogv" => DownloadKind::Video,
        "mp3" | "flac" | "wav" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wma" | "aiff"
        | "amr" => DownloadKind::Audio,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "svg" | "ico"
        | "avif" | "heic" => DownloadKind::Images,
        _ => DownloadKind::File,
    }
}

/// Resuelve una referencia relativa contra una URL base absoluta.
pub(crate) fn resolve_url(base: &str, reference: &str) -> Option<String> {
    let base = url::Url::parse(base.trim()).ok()?;
    let joined = base.join(reference.trim()).ok()?;
    matches!(joined.scheme(), "http" | "https").then(|| joined.to_string())
}

/// Limpia un nombre de archivo para que sea válido en Windows. Devuelve `None` si queda vacío.
pub fn sanitize_filename(name: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(name.len());
    for ch in name.chars() {
        let invalid =
            ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        cleaned.push(if invalid { '_' } else { ch });
    }
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        return None;
    }
    // Nombres reservados de Windows (CON, NUL, COM1...).
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem[3..].chars().all(|c| c.is_ascii_digit()));
    if reserved {
        return Some(format!("_{cleaned}"));
    }
    Some(cleaned)
}

/// Ruta libre dentro de `dir` para `filename`: si existe, añade ` (1)`, ` (2)`...
pub(crate) fn unique_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| filename.to_string());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for index in 1..100_000u32 {
        let candidate = dir.join(format!("{stem} ({index}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(filename)
}

/// Ruta del archivo parcial: `nombre.ext` -> `nombre.ext.part`.
pub(crate) fn part_path_for(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

/// Resuelve un sidecar propio del proyecto o devuelve un error legible si falta.
pub(crate) fn require_sidecar(name: &str) -> Result<PathBuf, DownloadError> {
    dux_core::sidecars::require(name)
        .map_err(|error| DownloadError::new(format!("falta el sidecar `{name}`: {error}")))
}

#[cfg(test)]
#[path = "../../tests/unit/backends_tests.rs"]
mod tests;
