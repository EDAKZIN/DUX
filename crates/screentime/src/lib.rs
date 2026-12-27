//! Registro de tiempo de uso por aplicación.

mod icon_sources;
mod icons;
pub mod panel;
pub mod sampler;
pub mod service;
pub mod tracker;

pub use panel::{DayView, PanelAction, ScreenTimePanel};
pub use sampler::{
    Sample, Sampler, SystemSampler, display_required, foreground_app, user_idle_seconds,
};
pub use service::{DEFAULT_SAMPLE_INTERVAL, DEFAULT_SAVE_INTERVAL, ScreenTimeService};
pub use tracker::{AppUsage, DayUsage, HISTORY_DAYS, Tracker, app_key, normalize_hidden_apps};
