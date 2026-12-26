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

/// Modo de repetición de la sesión de medios.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RepeatMode {
    /// Sin repetición.
    #[default]
    Off,
    /// Repite toda la lista o cola.
    All,
    /// Repite la pista actual.
    One,
}

impl RepeatMode {
    /// Siguiente modo al pulsar repetir: `Off -> All -> One -> Off`.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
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
    /// La sesión admite cambiar la posición de reproducción.
    pub can_seek: bool,
    /// La sesión admite activar o desactivar el modo aleatorio.
    pub can_shuffle: bool,
    /// Estado del modo aleatorio; `None` si la sesión no lo informa.
    pub shuffle: Option<bool>,
    /// La sesión admite cambiar el modo de repetición.
    pub can_repeat: bool,
    /// Modo de repetición actual; `None` si la sesión no lo informa.
    pub repeat: Option<RepeatMode>,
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
            can_seek: false,
            can_shuffle: false,
            shuffle: None,
            can_repeat: false,
            repeat: None,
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
    /// Pide mover la reproducción a `position_ms` (limitado a la duración). Devuelve `true` si
    /// la petición se aceptó para ejecutarse; el reproductor puede rechazarla después.
    fn seek(&self, position_ms: u64) -> bool;
    /// Pide activar o desactivar el modo aleatorio. Devuelve `true` si la petición se aceptó.
    fn set_shuffle(&self, on: bool) -> bool;
    /// Pide avanzar al siguiente modo de repetición (`Off -> All -> One -> Off`). Devuelve
    /// `true` si la petición se aceptó.
    fn cycle_repeat(&self) -> bool;
}

#[cfg(test)]
#[path = "../tests/unit/media_tests.rs"]
mod tests;
