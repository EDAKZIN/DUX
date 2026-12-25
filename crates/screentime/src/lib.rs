//! Registro de tiempo de uso por aplicación.

pub mod sampler;
pub mod service;
pub mod tracker;

pub use sampler::{Sample, Sampler, SystemSampler, foreground_app, user_idle_seconds};
pub use service::{DEFAULT_SAMPLE_INTERVAL, DEFAULT_SAVE_INTERVAL, ScreenTimeService};
pub use tracker::{DayUsage, HISTORY_DAYS, Tracker, app_key};
