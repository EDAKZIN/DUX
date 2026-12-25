//! Servicios transversales: configuración, almacenamiento, i18n, tareas, logging y sidecars.

pub mod clock;
pub mod config;
pub mod format;
pub mod i18n;
pub mod island;
pub mod logging;
pub mod natural;
pub mod paths;
pub mod process;
pub mod sidecars;
pub mod storage;
pub mod tasks;

pub use tasks::{TaskContext, TaskManager, TaskOutcome};
