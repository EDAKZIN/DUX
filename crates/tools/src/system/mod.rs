//! Herramientas de sistema (tanda 5): selector de color de pantalla, regla, medidor de píxeles
//! y lector de códigos QR. Todas pertenecen a la categoría `Misc`.

pub mod capture;
pub mod color_picker;
pub mod pixel_meter;
pub mod qr;
pub mod ruler;

#[cfg(test)]
#[path = "../../tests/unit/system_manual_tests.rs"]
mod manual_tests;

use dux_contracts::tool::Tool;

/// Las cuatro herramientas de sistema.
pub fn tools() -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = Vec::new();
    tools.extend(color_picker::tools());
    tools.extend(ruler::tools());
    tools.extend(pixel_meter::tools());
    tools.extend(qr::tools());
    tools
}

#[cfg(test)]
#[path = "../../tests/unit/system_tests.rs"]
mod tests;
