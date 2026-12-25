//! Regla de pantalla (tanda 5, `system.screen_ruler`).
//!
//! Overlay con la captura congelada del monitor bajo el cursor: el usuario arrastra un
//! rectángulo y se muestra su medida en vivo. Al soltar devuelve ancho y alto en píxeles,
//! la diagonal en píxeles y los DIP según el DPI efectivo del monitor (no usa cm ni pulgadas).
//! Escape cancela.

use std::cell::RefCell;
use std::rc::Rc;

use dux_contracts::tool::{
    Category, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, draw_contrast_line,
    draw_contrast_rect, draw_label, label_size, place_near,
};

const LABEL_PX: i32 = 15;
/// Movimiento mínimo para considerar una medición válida; un clic suelto no termina.
const MIN_DRAG: i32 = 3;

/// Medida de un rectángulo en píxeles físicos del monitor y su DPI efectivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measure {
    pub width_px: i32,
    pub height_px: i32,
    pub dpi: u32,
}

/// Diagonal en píxeles de un rectángulo.
pub fn diagonal_px(width_px: f64, height_px: f64) -> f64 {
    (width_px * width_px + height_px * height_px).sqrt()
}

/// Píxeles físicos a DIP (píxeles lógicos de 96 DPI) según el DPI del monitor.
pub fn dips(px: f64, dpi: u32) -> f64 {
    let dpi = if dpi == 0 { 96 } else { dpi };
    px * 96.0 / f64::from(dpi)
}

/// Etiquetas traducidas del resultado de la regla.
pub struct RulerLabels<'a> {
    pub width: &'a str,
    pub height: &'a str,
    pub diagonal: &'a str,
    pub dpi: &'a str,
}

/// Texto de resultado: ancho, alto, diagonal (px y DIP) y DPI del monitor.
pub fn format_measure(measure: Measure, labels: &RulerLabels<'_>) -> String {
    let width = f64::from(measure.width_px.max(0));
    let height = f64::from(measure.height_px.max(0));
    let diagonal = diagonal_px(width, height);
    let dpi = if measure.dpi == 0 { 96 } else { measure.dpi };
    format!(
        "{}: {} px ({:.1} DIP)\n{}: {} px ({:.1} DIP)\n{}: {:.1} px ({:.1} DIP)\n{}: {}",
        labels.width,
        measure.width_px.max(0),
        dips(width, dpi),
        labels.height,
        measure.height_px.max(0),
        dips(height, dpi),
        labels.diagonal,
        diagonal,
        dips(diagonal, dpi),
        labels.dpi,
        dpi
    )
}

#[derive(Clone, Copy)]
struct Drag {
    start: Option<(i32, i32)>,
    current: (i32, i32),
}

struct ScreenRuler;

impl Tool for ScreenRuler {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "system.screen_ruler",
            name_key: "tools.system.screen_ruler.title",
            description_key: "tools.system.screen_ruler.description",
            categories: &[Category::Misc],
            fields: &[],
            custom_view: false,
        }
    }

    fn run(&self, _input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let screen = Rc::new(FrozenScreen::capture_under_cursor()?);
        let drag = Rc::new(RefCell::new(Drag {
            start: None,
            current: screen.cursor_local(),
        }));
        let done: Rc<RefCell<Option<Measure>>> = Rc::new(RefCell::new(None));
        let state = Rc::clone(&drag);
        let result = Rc::clone(&done);
        let end = FrozenOverlay::run(&screen, ctx, move |ov, event| match event {
            OverlayEvent::Tick => {
                let mut current = state.borrow_mut();
                if current.start.is_none() {
                    current.current = ov.screen.cursor_local();
                }
                OverlayAction::Continue
            }
            OverlayEvent::MouseMove { x, y } => {
                state.borrow_mut().current = (x, y);
                OverlayAction::Continue
            }
            OverlayEvent::LeftDown { x, y } => {
                let mut current = state.borrow_mut();
                current.start = Some((x, y));
                current.current = (x, y);
                OverlayAction::Continue
            }
            OverlayEvent::LeftUp { x, y } => {
                let mut current = state.borrow_mut();
                current.current = (x, y);
                let Some((start_x, start_y)) = current.start.take() else {
                    return OverlayAction::Continue;
                };
                let width = (x - start_x).abs();
                let height = (y - start_y).abs();
                if width >= MIN_DRAG || height >= MIN_DRAG {
                    *result.borrow_mut() = Some(Measure {
                        width_px: width,
                        height_px: height,
                        dpi: ov.screen.dpi,
                    });
                    OverlayAction::Finish
                } else {
                    OverlayAction::Continue
                }
            }
            OverlayEvent::Key { vk } if vk == u32::from(VK_ESCAPE.0) => OverlayAction::Cancel,
            OverlayEvent::Paint { hdc } => {
                paint_ruler(hdc, ov.screen, *state.borrow());
                OverlayAction::Continue
            }
            _ => OverlayAction::Continue,
        })?;
        if end == OverlayEnd::Cancelled {
            return Err(ToolError::Cancelled);
        }
        let Some(measure) = *done.borrow() else {
            return Err(ToolError::Cancelled);
        };
        let width = t("tools.system.screen_ruler.out.width");
        let height = t("tools.system.screen_ruler.out.height");
        let diagonal = t("tools.system.screen_ruler.out.diagonal");
        let dpi = t("tools.system.screen_ruler.out.dpi");
        let labels = RulerLabels {
            width: &width,
            height: &height,
            diagonal: &diagonal,
            dpi: &dpi,
        };
        Ok(ToolOutput::text(&format_measure(measure, &labels)))
    }
}

/// Herramienta `system.screen_ruler`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(ScreenRuler)]
}

fn paint_ruler(hdc: HDC, screen: &FrozenScreen, drag: Drag) {
    let (cur_x, cur_y) = (
        drag.current.0.clamp(0, (screen.width - 1).max(0)),
        drag.current.1.clamp(0, (screen.height - 1).max(0)),
    );
    draw_contrast_rect(hdc, cur_x - 6, cur_y - 6, cur_x + 7, cur_y + 7);

    let lines = if let Some((start_x, start_y)) = drag.start {
        let start_x = start_x.clamp(0, (screen.width - 1).max(0));
        let start_y = start_y.clamp(0, (screen.height - 1).max(0));
        let left = start_x.min(cur_x);
        let top = start_y.min(cur_y);
        let right = start_x.max(cur_x);
        let bottom = start_y.max(cur_y);
        draw_contrast_rect(hdc, left, top, right, bottom);
        draw_contrast_line(hdc, start_x, start_y, cur_x, cur_y);
        let width = right - left;
        let height = bottom - top;
        let diagonal = diagonal_px(f64::from(width), f64::from(height));
        vec![
            format!("{width} × {height} px"),
            format!(
                "{}: {:.1} px ({:.1} DIP)",
                t("tools.system.screen_ruler.out.diagonal"),
                diagonal,
                dips(diagonal, screen.dpi)
            ),
        ]
    } else {
        vec![
            t("tools.system.screen_ruler.out.hint_title"),
            t("tools.system.screen_ruler.out.hint_body"),
        ]
    };
    let (label_w, label_h) = label_size(hdc, &lines, LABEL_PX);
    let (label_x, label_y) = place_near(
        (cur_x, cur_y),
        (label_w, label_h),
        (screen.width, screen.height),
        12,
        22,
    );
    draw_label(hdc, label_x, label_y, &lines, LABEL_PX);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_a_dip_y_diagonal() {
        assert_eq!(dips(100.0, 96), 100.0);
        assert_eq!(dips(150.0, 144), 100.0);
        assert_eq!(dips(200.0, 192), 100.0);
        // DPI ausente: se asume 96.
        assert_eq!(dips(50.0, 0), 50.0);
        assert!((diagonal_px(3.0, 4.0) - 5.0).abs() < 1e-9);
        assert_eq!(diagonal_px(0.0, 0.0), 0.0);
        assert!((diagonal_px(1920.0, 1080.0) - 2202.9071700822983).abs() < 1e-6);
    }

    #[test]
    fn formato_de_medida() {
        let labels = RulerLabels {
            width: "Ancho",
            height: "Alto",
            diagonal: "Diagonal",
            dpi: "DPI",
        };
        let at_96 = Measure {
            width_px: 1920,
            height_px: 1080,
            dpi: 96,
        };
        assert_eq!(
            format_measure(at_96, &labels),
            "Ancho: 1920 px (1920.0 DIP)\nAlto: 1080 px (1080.0 DIP)\nDiagonal: 2202.9 px (2202.9 DIP)\nDPI: 96"
        );
        let at_144 = Measure {
            width_px: 1920,
            height_px: 1080,
            dpi: 144,
        };
        assert_eq!(
            format_measure(at_144, &labels),
            "Ancho: 1920 px (1280.0 DIP)\nAlto: 1080 px (720.0 DIP)\nDiagonal: 2202.9 px (1468.6 DIP)\nDPI: 144"
        );
        let empty = Measure {
            width_px: -4,
            height_px: 0,
            dpi: 0,
        };
        assert_eq!(
            format_measure(empty, &labels),
            "Ancho: 0 px (0.0 DIP)\nAlto: 0 px (0.0 DIP)\nDiagonal: 0.0 px (0.0 DIP)\nDPI: 96"
        );
    }

    #[test]
    fn conversion_de_dips_ida_y_vuelta() {
        // 1 DIP = dpi/96 píxeles físicos.
        for dpi in [96u32, 120, 144, 168, 192, 240] {
            let pixels = 600.0 * f64::from(dpi) / 96.0;
            assert!((dips(pixels, dpi) - 600.0).abs() < 1e-9, "dpi {dpi}");
        }
    }

    #[test]
    fn descriptor_de_la_herramienta() {
        let tool = tools().remove(0);
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.id, "system.screen_ruler");
        assert_eq!(descriptor.categories, &[Category::Misc]);
        assert!(descriptor.fields.is_empty());
        assert!(!descriptor.custom_view);
    }
}
