//! Herramientas de red (tanda 5): test de velocidad de Internet.

pub mod speed;

use dux_contracts::tool::Tool;

pub fn tools() -> Vec<Box<dyn Tool>> {
    speed::tools()
}
