//! Búsqueda unificada: ajustes, herramientas, apps, archivos y web.

pub mod apps;
pub mod files;
pub mod index;
pub mod panel;
pub mod search;
pub mod settings;
pub mod text;
pub mod tools;
pub mod web;

pub use panel::{FILTERS, PanelAction, SEARCH_FILTER, SearchFilter, SearchPanel};
pub use search::*;
