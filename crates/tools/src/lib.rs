//! Registro y motor de herramientas, con las herramientas por categoría.

pub mod calc;
pub mod context;
pub mod dev;
pub mod documents;
pub mod files;
pub mod image;
pub mod media;
pub mod misc;
pub mod network;
pub mod registry;
pub mod system;
pub mod text;

mod rng;

pub use context::{LocalContext, ProgressEvent, SimpleContext};
pub use registry::ToolRegistry;
