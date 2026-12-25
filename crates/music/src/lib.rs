//! Control y estado de la sesión de medios del sistema (GSMTC / WinRT).

pub mod metadata;
pub mod panel;
pub mod system;

pub use metadata::{
    friendly_app_name, parse_title_artist, playback_status_from_raw, ticks_to_ms, timeline_ms,
};
pub use panel::{MusicPanel, PanelAction};
pub use system::SystemMedia;
