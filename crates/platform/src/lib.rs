//! Plataforma Windows: ventanas, composición, entrada, DPI y ciclo de vida de la interfaz.

pub mod gfx;
pub mod overlay;
pub mod startup;
pub mod winver;

pub use overlay::{Event, Overlay};
