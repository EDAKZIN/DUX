//! Backend para galerías de imágenes mediante el sidecar `gallery-dl`.
//! El resultado es la carpeta de salida (gallery-dl crea sus subcarpetas por sitio).

use std::fs;
use std::path::PathBuf;

use dux_contracts::download::{
    DownloadBackend, DownloadError, DownloadFormat, DownloadKind, DownloadProgress, DownloadRequest,
};
use dux_contracts::task::Progress;
use dux_core::process::{self, CommandSpec, ProcessError};

use super::{has_direct_extension, is_hls_url, is_http_url, require_sidecar};

/// Identificador del pseudoproblema que representa una galería completa.
pub const GALLERY_FORMAT_ID: &str = "gallery";

/// Dominios de galería/redes de imágenes que se enrutan a gallery-dl.
const GALLERY_HOSTS: &[&str] = &[
    "imgur.com",
    "instagram.com",
    "twitter.com",
    "x.com",
    "pixiv.net",
    "deviantart.com",
    "flickr.com",
    "reddit.com",
    "tumblr.com",
    "pinterest.com",
    "artstation.com",
    "bsky.app",
    "danbooru.donmai.us",
    "gelbooru.com",
    "sankakucomplex.com",
    "weibo.com",
    "vk.com",
    "furaffinity.net",
    "newgrounds.com",
    "threads.net",
];

fn cancelled() -> DownloadError {
    DownloadError::new("cancelado")
}

/// Indica si la URL parece de una galería: dominio conocido o ruta con `/gallery`, `/album`, etc.
pub fn is_gallery_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let host = host.trim_start_matches("www.");
    if GALLERY_HOSTS
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
    {
        return true;
    }
    let path = parsed.path().to_ascii_lowercase();
    [
        "/gallery",
        "/galleries",
        "/album",
        "/albums",
        "/photos",
        "/photo-gallery",
    ]
    .iter()
    .any(|hint| path.contains(hint))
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

/// Interpretación de una línea de salida de gallery-dl.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GalleryLine {
    /// Ruta de un archivo descargado.
    File(PathBuf),
    /// Contador opcional `# descargados/total`.
    Count {
        done: u64,
        total: Option<u64>,
    },
    Other,
}

/// Parsea una línea de la salida de gallery-dl (rutas absolutas y contadores `# n/m`).
pub fn parse_output_line(line: &str) -> GalleryLine {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return GalleryLine::Other;
    }
    if let Some(rest) = trimmed.strip_prefix('#') {
        let token = rest.split_whitespace().next().unwrap_or("");
        if let Some((done, total)) = token.split_once('/')
            && let (Ok(done), Ok(total)) = (done.parse::<u64>(), total.parse::<u64>())
        {
            return GalleryLine::Count {
                done,
                total: Some(total),
            };
        }
        return GalleryLine::Other;
    }
    if trimmed.starts_with('[') {
        return GalleryLine::Other;
    }
    if looks_like_absolute_path(trimmed) {
        return GalleryLine::File(PathBuf::from(trimmed));
    }
    GalleryLine::Other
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

/// Backend de galerías de imágenes (carpeta de salida con subcarpetas por sitio).
#[derive(Clone, Copy, Debug, Default)]
pub struct GalleryDlBackend;

impl GalleryDlBackend {
    pub fn new() -> Self {
        Self
    }

    /// Comprueba que el sidecar existe (para rutado sin lanzar procesos).
    pub fn available() -> bool {
        dux_core::sidecars::resolve("gallery-dl").is_some()
    }
}

impl DownloadBackend for GalleryDlBackend {
    fn name(&self) -> &'static str {
        "gallery-dl"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_http_url(url) && !is_hls_url(url) && !has_direct_extension(url) && is_gallery_url(url)
    }

    fn formats(&self, url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError> {
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        if !is_http_url(url) {
            return Err(DownloadError::new(format!(
                "URL de galería no soportada: {url}"
            )));
        }
        // Etiqueta fija traducida por la interfaz con la clave `downloads.format.gallery`.
        Ok(vec![DownloadFormat::new(
            GALLERY_FORMAT_ID,
            "Galería de imágenes",
            "",
            DownloadKind::Images,
        )])
    }

    fn run(
        &self,
        request: &DownloadRequest,
        ctx: &dyn Progress,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, DownloadError> {
        if !is_http_url(&request.url) {
            return Err(DownloadError::new(format!(
                "URL de galería no soportada: {}",
                request.url
            )));
        }
        let program = require_sidecar("gallery-dl")?;
        if ctx.is_cancelled() {
            return Err(cancelled());
        }
        fs::create_dir_all(&request.output_dir).map_err(|error| {
            DownloadError::new(format!(
                "no se pudo crear la carpeta {}: {error}",
                request.output_dir.display()
            ))
        })?;
        let destination = request.output_dir.to_string_lossy().into_owned();
        let spec = CommandSpec::new(program)
            .arg("-d")
            .arg(&destination)
            .arg("--no-mtime")
            .arg("--no-colors")
            .arg("--no-input")
            .arg(request.url.trim());

        let mut files = 0u64;
        let mut total: Option<u64> = None;
        let result =
            process::run(
                &spec,
                &ctx.cancel_token(),
                &mut |_stream, line| match parse_output_line(line) {
                    GalleryLine::File(_path) => {
                        files += 1;
                        let fraction =
                            total.map(|total| (files as f32 / total.max(1) as f32).clamp(0.0, 1.0));
                        on_progress(DownloadProgress {
                            fraction,
                            downloaded_bytes: Some(files),
                            total_bytes: total,
                            speed_bytes_per_sec: None,
                            eta_secs: None,
                            message: String::new(),
                        });
                    }
                    GalleryLine::Count {
                        done,
                        total: reported,
                    } => {
                        if reported.is_some() {
                            total = reported;
                        }
                        let fraction = reported
                            .map(|total| (done as f32 / total.max(1) as f32).clamp(0.0, 1.0));
                        on_progress(DownloadProgress {
                            fraction,
                            downloaded_bytes: Some(done),
                            total_bytes: reported,
                            speed_bytes_per_sec: None,
                            eta_secs: None,
                            message: String::new(),
                        });
                    }
                    GalleryLine::Other => {}
                },
            );
        match result {
            Err(ProcessError::Cancelled) => Err(cancelled()),
            Err(error) => Err(DownloadError::new(format!(
                "no se pudo ejecutar gallery-dl: {error}"
            ))),
            Ok(output) if !output.success => Err(DownloadError::new(format!(
                "gallery-dl falló: {}",
                last_error_summary(&output.stderr)
            ))),
            Ok(_) => {
                on_progress(DownloadProgress {
                    fraction: Some(1.0),
                    downloaded_bytes: Some(files),
                    total_bytes: total.or(Some(files)),
                    speed_bytes_per_sec: None,
                    eta_secs: Some(0),
                    message: String::new(),
                });
                Ok(request.output_dir.clone())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reconoce_dominios_y_rutas_de_galeria() {
        let backend = GalleryDlBackend::new();
        assert!(backend.can_handle("https://imgur.com/gallery/abc123"));
        assert!(backend.can_handle("https://www.instagram.com/p/XYZ/"));
        assert!(backend.can_handle("https://ejemplo.test/albums/vacaciones"));
        assert!(backend.can_handle("https://sub.pixiv.net/artworks/1"));
        assert!(!backend.can_handle("https://ejemplo.test/noticia.html"));
        assert!(!backend.can_handle("https://ejemplo.test/foto.jpg"));
        assert!(!backend.can_handle("https://x.test/master.m3u8"));
        assert!(!backend.can_handle("https://ejemplo.test/pagina?x=1"));
        assert!(!backend.can_handle("ftp://imgur.com/gallery/abc"));
    }

    #[test]
    fn parsea_lineas_de_salida() {
        assert_eq!(
            parse_output_line(r"C:\Descargas\imgur\abc123_1.jpg"),
            GalleryLine::File(PathBuf::from(r"C:\Descargas\imgur\abc123_1.jpg"))
        );
        assert_eq!(
            parse_output_line("/home/user/gallery/pixiv/1_p0.png"),
            GalleryLine::File(PathBuf::from("/home/user/gallery/pixiv/1_p0.png"))
        );
        assert_eq!(
            parse_output_line("# 3/10"),
            GalleryLine::Count {
                done: 3,
                total: Some(10)
            }
        );
        assert_eq!(
            parse_output_line("[imgur][abc123] título de la galería"),
            GalleryLine::Other
        );
        assert_eq!(
            parse_output_line("[download][warning] algo pasó"),
            GalleryLine::Other
        );
        assert_eq!(parse_output_line("texto suelto"), GalleryLine::Other);
        assert_eq!(parse_output_line("   "), GalleryLine::Other);
        assert_eq!(parse_output_line("# sin contador"), GalleryLine::Other);
    }

    #[test]
    fn formats_devuelve_galeria() {
        let backend = GalleryDlBackend::new();
        struct Ctx;
        impl Progress for Ctx {
            fn report(&self, _fraction: Option<f32>, _message: &str) {}
            fn cancel_token(&self) -> dux_contracts::task::CancelToken {
                dux_contracts::task::CancelToken::new()
            }
        }
        let formats = backend
            .formats("https://imgur.com/gallery/abc123", &Ctx)
            .unwrap();
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].id, GALLERY_FORMAT_ID);
        assert_eq!(formats[0].kind, DownloadKind::Images);
        assert_eq!(formats[0].label, "Galería de imágenes");
        assert_eq!(formats[0].extension, "");
    }
}
