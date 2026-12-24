//! Servicios transversales: configuración, almacenamiento, i18n, tareas, logging y sidecars.

pub mod clock;
pub mod config;
pub mod i18n;
pub mod island;
pub mod logging;
pub mod paths;
pub mod sidecars;
pub mod storage;
pub mod tasks;

pub use tasks::{TaskContext, TaskManager, TaskOutcome};
