//! Plataforma Windows: ventanas, composición, entrada, DPI y ciclo de vida de la interfaz.

pub mod appearance;
pub mod clipboard;
pub mod dialog;
pub mod drop;
pub mod foreground;
pub mod gfx;
pub mod hud;
pub mod icons;
pub mod input;
pub mod overlay;
pub mod shell;
pub mod startup;
pub mod tray;
pub mod window;
pub mod winver;

pub use hud::{Anchor, Hud};
pub use overlay::{Event, Overlay, Waker};
pub use window::{Panel, PanelEvent};
