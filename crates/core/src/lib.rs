//! Servicios transversales: configuración, almacenamiento, i18n, tareas, logging y rutas.

pub mod config;
pub mod i18n;
pub mod logging;
pub mod paths;
pub mod storage;
pub mod tasks;

pub use tasks::{TaskContext, TaskManager, TaskOutcome};
