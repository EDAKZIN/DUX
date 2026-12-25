//! Contrato de control de reproducción multimedia (lo implementa el módulo Music sobre GSMTC).

/// Estado de reproducción de la sesión de medios activa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlaybackStatus {
    Closed,
    Stopped,
    Playing,
    Paused,
    Changing,
}

/// Instantánea de la sesión de medios activa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaSnapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// Aplicación que expone la sesión (por ejemplo, el navegador o el reproductor).
    pub source_app: String,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            status: PlaybackStatus::Closed,
            position_ms: 0,
            duration_ms: 0,
            can_play: false,
            can_pause: false,
            can_next: false,
            can_previous: false,
            source_app: String::new(),
        }
    }
}

/// Control de la sesión de medios activa. Las acciones deben ser rápidas y no bloqueantes.
pub trait MediaController: Send + Sync {
    fn snapshot(&self) -> MediaSnapshot;
    fn play_pause(&self);
    fn next(&self);
    fn previous(&self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instantanea_por_defecto_esta_cerrada() {
        let snapshot = MediaSnapshot::default();
        assert_eq!(snapshot.status, PlaybackStatus::Closed);
        assert!(snapshot.title.is_empty());
        assert!(!snapshot.can_play);
        assert_eq!(snapshot.position_ms, 0);
        assert_eq!(snapshot.duration_ms, 0);
    }
}
