//! Modelo persistente del motor de descargas: estados, entradas, eventos e identificadores.

use std::fmt;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use dux_contracts::download::{DownloadFormat, DownloadKind, DownloadProgress};
use serde::{Deserialize, Serialize};

/// Identificador estable de una descarga dentro del historial.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DownloadId(pub u64);

impl fmt::Display for DownloadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Ciclo de vida de una descarga.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            DownloadState::Completed | DownloadState::Failed | DownloadState::Cancelled
        )
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            DownloadState::Queued | DownloadState::Running | DownloadState::Paused
        )
    }

    /// Clave estable para logs, persistencia legible y claves i18n (`downloads.state.*`).
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadState::Queued => "queued",
            DownloadState::Running => "running",
            DownloadState::Paused => "paused",
            DownloadState::Completed => "completed",
            DownloadState::Failed => "failed",
            DownloadState::Cancelled => "cancelled",
        }
    }
}

impl fmt::Display for DownloadState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Serialización de `DownloadKind` como cadena porque el contrato no depende de serde.
mod kind_serde {
    use dux_contracts::download::DownloadKind;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn to_str(kind: DownloadKind) -> &'static str {
        match kind {
            DownloadKind::Video => "video",
            DownloadKind::Audio => "audio",
            DownloadKind::Images => "images",
            DownloadKind::File => "file",
            DownloadKind::Playlist => "playlist",
        }
    }

    pub fn from_str(raw: &str) -> Option<DownloadKind> {
        match raw {
            "video" => Some(DownloadKind::Video),
            "audio" => Some(DownloadKind::Audio),
            "images" => Some(DownloadKind::Images),
            "file" => Some(DownloadKind::File),
            "playlist" => Some(DownloadKind::Playlist),
            _ => None,
        }
    }

    pub fn serialize<S: Serializer>(kind: &DownloadKind, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(to_str(*kind))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<DownloadKind, D::Error> {
        let raw = String::deserialize(deserializer)?;
        from_str(&raw).ok_or_else(|| serde::de::Error::custom(format!("tipo desconocido: {raw}")))
    }
}

/// Entrada del historial o de la cola de descargas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DownloadEntry {
    pub id: DownloadId,
    pub url: String,
    #[serde(with = "kind_serde")]
    pub kind: DownloadKind,
    pub format_label: String,
    pub output_dir: PathBuf,
    pub file_path: Option<PathBuf>,
    pub state: DownloadState,
    pub fraction: Option<f32>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<f64>,
    pub error: Option<String>,
    pub title: String,
    /// Backend que atiende la descarga (`direct`, `hls`, `yt-dlp`, `gallery-dl`).
    #[serde(default)]
    pub backend: String,
    /// Identificador del formato elegido, necesario para reanudar o reintentar.
    #[serde(default)]
    pub format_id: String,
    /// Extensión esperada del resultado (sin punto).
    #[serde(default)]
    pub extension: String,
    /// Archivo parcial (`.part`) gestionado por el backend directo.
    #[serde(default)]
    pub part_path: Option<PathBuf>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl DownloadEntry {
    pub fn new(
        id: DownloadId,
        url: String,
        format: &DownloadFormat,
        output_dir: PathBuf,
        backend: impl Into<String>,
        title: String,
    ) -> Self {
        let now = Utc::now();
        Self {
            id,
            url,
            kind: format.kind,
            format_label: format.label.clone(),
            output_dir,
            file_path: None,
            state: DownloadState::Queued,
            fraction: None,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: None,
            error: None,
            title,
            backend: backend.into(),
            format_id: format.id.clone(),
            extension: format.extension.clone(),
            part_path: None,
            created_at: now,
            updated_at: now,
        }
    }
}

/// Eventos que emite el motor tras cada cambio relevante.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadEvent {
    Queued(DownloadId),
    Started(DownloadId),
    Progress {
        id: DownloadId,
        progress: DownloadProgress,
    },
    Completed {
        id: DownloadId,
        path: PathBuf,
    },
    Paused(DownloadId),
    Resumed(DownloadId),
    Failed {
        id: DownloadId,
        error: String,
    },
    Cancelled(DownloadId),
}

impl DownloadEvent {
    pub fn id(&self) -> DownloadId {
        match self {
            DownloadEvent::Queued(id)
            | DownloadEvent::Started(id)
            | DownloadEvent::Progress { id, .. }
            | DownloadEvent::Completed { id, .. }
            | DownloadEvent::Paused(id)
            | DownloadEvent::Resumed(id)
            | DownloadEvent::Failed { id, .. }
            | DownloadEvent::Cancelled(id) => *id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrada_y_tipo_json_roundtrip() {
        let format = DownloadFormat::new("direct", "Archivo", "zip", DownloadKind::File);
        let entry = DownloadEntry::new(
            DownloadId(7),
            "https://ejemplo.test/a.zip".into(),
            &format,
            PathBuf::from(r"C:\descargas"),
            "direct",
            "a.zip".into(),
        );
        let text = serde_json::to_string(&entry).unwrap();
        let back: DownloadEntry = serde_json::from_str(&text).unwrap();
        assert_eq!(back, entry);
        assert!(text.contains("\"kind\":\"file\""));
        assert!(text.contains("\"state\":\"queued\""));
    }

    #[test]
    fn estados_terminales_y_activos() {
        assert!(DownloadState::Completed.is_terminal());
        assert!(DownloadState::Failed.is_terminal());
        assert!(DownloadState::Cancelled.is_terminal());
        assert!(!DownloadState::Running.is_terminal());
        assert!(DownloadState::Paused.is_active());
        assert!(!DownloadState::Paused.is_terminal());
        assert_eq!(DownloadState::Running.to_string(), "running");
    }

    #[test]
    fn tipo_desconocido_falla() {
        assert_eq!(kind_serde::from_str("video"), Some(DownloadKind::Video));
        assert_eq!(kind_serde::from_str("raro"), None);
        let format = DownloadFormat::new("direct", "Archivo", "bin", DownloadKind::File);
        let entry = DownloadEntry::new(
            DownloadId(1),
            "https://ejemplo.test/a.bin".into(),
            &format,
            PathBuf::from("."),
            "direct",
            "a.bin".into(),
        );
        let mut value = serde_json::to_value(&entry).unwrap();
        assert_eq!(value["kind"], "file");
        value["kind"] = serde_json::json!("raro");
        assert!(serde_json::from_value::<DownloadEntry>(value).is_err());
    }

    #[test]
    fn evento_expone_su_id() {
        assert_eq!(DownloadEvent::Cancelled(DownloadId(3)).id(), DownloadId(3));
    }
}
