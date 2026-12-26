//! Control y estado de la sesión de medios del sistema (GSMTC / WinRT).

pub mod metadata;
pub mod panel;
pub mod system;

pub use metadata::{
    friendly_app_name, ms_to_ticks, parse_title_artist, playback_status_from_raw,
    repeat_mode_from_raw, repeat_mode_to_raw, seek_target, ticks_to_ms, timeline_ms,
};
pub use panel::{MusicPanel, PanelAction};
pub use system::SystemMedia;
