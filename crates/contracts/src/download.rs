//! Contratos del motor de descargas: backends síncronos que el módulo Downloads orquesta.

use std::fmt;
use std::path::PathBuf;

use crate::task::Progress;

/// Tipo de contenido descargado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DownloadKind {
    Video,
    Audio,
    Images,
    File,
    Playlist,
}

/// Formato seleccionable de un backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadFormat {
    /// Identificador propio del backend (por ejemplo, `"137+140"` o `"best"`).
    pub id: String,
    /// Etiqueta visible; puede venir del backend (yt-dlp) o de i18n.
    pub label: String,
    /// Extensión sin punto del archivo resultante (`"mp4"`, `"mp3"`).
    pub extension: String,
    pub kind: DownloadKind,
    pub height: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub size_bytes: Option<u64>,
}

impl DownloadFormat {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        extension: impl Into<String>,
        kind: DownloadKind,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            extension: extension.into(),
            kind,
            height: None,
            bitrate_kbps: None,
            size_bytes: None,
        }
    }

    pub fn with_height(mut self, height: u32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn with_bitrate_kbps(mut self, bitrate_kbps: u32) -> Self {
        self.bitrate_kbps = Some(bitrate_kbps);
        self
    }

    pub fn with_size_bytes(mut self, size_bytes: u64) -> Self {
        self.size_bytes = Some(size_bytes);
        self
    }
}

/// Avance de una descarga. `fraction` en 0..=1 y el resto de campos opcionales.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DownloadProgress {
    pub fraction: Option<f32>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bytes_per_sec: Option<f64>,
    pub eta_secs: Option<u64>,
    pub message: String,
}

impl DownloadProgress {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }
}

/// Petición de descarga ya resuelta por el motor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadRequest {
    pub url: String,
    pub output_dir: PathBuf,
    pub format: DownloadFormat,
    /// Referer opcional para recursos que lo exigen.
    pub referer: Option<String>,
}

/// Error de un backend de descarga. Si la cancelación llega por `Progress`, el motor la detecta
/// con el token y descarta el mensaje del backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadError(pub String);

impl DownloadError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DownloadError {}

impl From<String> for DownloadError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<&str> for DownloadError {
    fn from(message: &str) -> Self {
        Self(message.to_string())
    }
}

/// Estrategia de descarga síncrona (HTTP directo, HLS, yt-dlp, gallery-dl...).
pub trait DownloadBackend: Send + Sync {
    /// Nombre corto para logs e historial.
    fn name(&self) -> &'static str;

    /// Indica si el backend sabe atender la URL.
    fn can_handle(&self, url: &str) -> bool;

    /// Enumera formatos disponibles. Puede hacer red; debe respetar `ctx.is_cancelled()`.
    fn formats(&self, url: &str, ctx: &dyn Progress) -> Result<Vec<DownloadFormat>, DownloadError>;

    /// Descarga en `request.output_dir` y devuelve la ruta del archivo o carpeta generada.
    /// Debe informar del avance con `on_progress` (en el hilo llamante) y cancelar limpiamente
    /// cuando `ctx.is_cancelled()` sea verdadero.
    fn run(
        &self,
        request: &DownloadRequest,
        ctx: &dyn Progress,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<PathBuf, DownloadError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_con_encadenadores() {
        let format = DownloadFormat::new("137+140", "1080p MP4", "mp4", DownloadKind::Video)
            .with_height(1080)
            .with_bitrate_kbps(4500)
            .with_size_bytes(120_000_000);
        assert_eq!(format.id, "137+140");
        assert_eq!(format.extension, "mp4");
        assert_eq!(format.kind, DownloadKind::Video);
        assert_eq!(format.height, Some(1080));
        assert_eq!(format.bitrate_kbps, Some(4500));
        assert_eq!(format.size_bytes, Some(120_000_000));
    }

    #[test]
    fn error_muestra_su_mensaje_y_convierte() {
        let error = DownloadError::new("sin red");
        assert_eq!(error.to_string(), "sin red");
        let from_str: DownloadError = "fallo".into();
        assert_eq!(from_str, DownloadError("fallo".to_string()));
        let boxed: Box<dyn std::error::Error> = Box::new(error);
        assert_eq!(boxed.to_string(), "sin red");
    }

    #[test]
    fn avance_por_defecto_y_con_mensaje() {
        let progress = DownloadProgress::default();
        assert_eq!(progress.fraction, None);
        assert!(progress.message.is_empty());
        let progress = DownloadProgress::new("iniciando");
        assert_eq!(progress.message, "iniciando");
        assert_eq!(progress.speed_bytes_per_sec, None);
    }
}
