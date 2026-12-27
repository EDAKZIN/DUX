//! Regla de pantalla (tanda 5, `system.screen_ruler`).
//!
//! Overlay con la captura congelada del monitor bajo el cursor: el usuario arrastra un
//! rectángulo y se muestra su medida en vivo. Al soltar devuelve ancho y alto en píxeles,
//! la diagonal en píxeles y los DIP según el DPI efectivo del monitor (no usa cm ni pulgadas).
//! Escape cancela.

use std::cell::RefCell;
use std::rc::Rc;

use dux_contracts::result::{KeyValueGroup, KeyValueRow, KeyValuesView, ResultView};
use dux_contracts::tool::{
    Category, RunMode, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, choose_position,
    dim_outside, draw_contrast_line, draw_endpoint, draw_guides, draw_hint_pill, draw_pill,
    draw_pixel_cursor, draw_selection_outline, pill_size, place_beside_rect, rect_from_points,
    scaled, ui_scale,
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

/// Vista clave/valor con las medidas en píxeles y DIP, y el DPI del monitor.
pub fn format_measure_view(measure: Measure, labels: &RulerLabels<'_>) -> ResultView {
    let width = f64::from(measure.width_px.max(0));
    let height = f64::from(measure.height_px.max(0));
    let diagonal = diagonal_px(width, height);
    let dpi = if measure.dpi == 0 { 96 } else { measure.dpi };
    ResultView::KeyValues(KeyValuesView {
        groups: vec![KeyValueGroup {
            title: String::new(),
            rows: vec![
                KeyValueRow::new(
                    labels.width,
                    format!(
                        "{} px ({:.1} DIP)",
                        measure.width_px.max(0),
                        dips(width, dpi)
                    ),
                )
                .mono(),
                KeyValueRow::new(
                    labels.height,
                    format!(
                        "{} px ({:.1} DIP)",
                        measure.height_px.max(0),
                        dips(height, dpi)
                    ),
                )
                .mono(),
                KeyValueRow::new(
                    labels.diagonal,
                    format!("{diagonal:.1} px ({:.1} DIP)", dips(diagonal, dpi)),
                )
                .mono(),
                KeyValueRow::new(labels.dpi, dpi.to_string()).mono(),
            ],
        }],
    })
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
            run_mode: RunMode::Manual,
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
        let text = format_measure(measure, &labels);
        let view = format_measure_view(measure, &labels);
        Ok(ToolOutput::text(&text).with_view(view))
    }
}

/// Herramienta `system.screen_ruler`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(ScreenRuler)]
}

/// Líneas de la píldora de medidas: tamaño, ancho y alto en DIP, y diagonal con el DPI.
fn measure_lines(measure: Measure) -> Vec<String> {
    let width = f64::from(measure.width_px.max(0));
    let height = f64::from(measure.height_px.max(0));
    let diagonal = diagonal_px(width, height);
    let dpi = if measure.dpi == 0 { 96 } else { measure.dpi };
    vec![
        format!(
            "{} × {} px",
            measure.width_px.max(0),
            measure.height_px.max(0)
        ),
        format!(
            "{}: {} px ({:.1} DIP) · {}: {} px ({:.1} DIP)",
            t("tools.system.screen_ruler.out.width"),
            measure.width_px.max(0),
            dips(width, dpi),
            t("tools.system.screen_ruler.out.height"),
            measure.height_px.max(0),
            dips(height, dpi)
        ),
        format!(
            "{}: {:.1} px ({:.1} DIP) · {}: {dpi}",
            t("tools.system.screen_ruler.out.diagonal"),
            diagonal,
            dips(diagonal, dpi),
            t("tools.system.screen_ruler.out.dpi")
        ),
    ]
}

fn paint_ruler(hdc: HDC, screen: &FrozenScreen, drag: Drag) {
    let scale = ui_scale(screen.dpi);
    let screen_size = (screen.width, screen.height);
    let margin = scaled(12, scale);
    let label_px = scaled(LABEL_PX, scale);
    let tag_px = scaled(13, scale);
    let (cur_x, cur_y) = (
        drag.current.0.clamp(0, (screen.width - 1).max(0)),
        drag.current.1.clamp(0, (screen.height - 1).max(0)),
    );
    if let Some((start_x, start_y)) = drag.start {
        let start_x = start_x.clamp(0, (screen.width - 1).max(0));
        let start_y = start_y.clamp(0, (screen.height - 1).max(0));
        let (left, top, right, bottom) = rect_from_points((start_x, start_y), (cur_x, cur_y));
        let rect = (left, top, right, bottom);
        let width = right - left;
        let height = bottom - top;
        let lines = measure_lines(Measure {
            width_px: width,
            height_px: height,
            dpi: screen.dpi,
        });

        // Fondo atenuado fuera de la selección, guías finas, diagonal y extremos.
        dim_outside(hdc, Some(rect), screen.width, screen.height, 112);
        draw_guides(hdc, cur_x, cur_y, screen.width, screen.height, scale);
        draw_contrast_line(hdc, start_x, start_y, cur_x, cur_y);
        draw_selection_outline(hdc, rect, scale);
        draw_endpoint(hdc, start_x, start_y, scale);
        draw_endpoint(hdc, cur_x, cur_y, scale);

        let gap = scaled(10, scale);
        // Píldora principal junto a la selección, fuera del rectángulo si hay sitio.
        let size = pill_size(hdc, &lines, label_px, scale);
        let (label_x, label_y) = place_beside_rect(rect, size, screen_size, margin, gap);
        let main_rect = (label_x, label_y, label_x + size.0, label_y + size.1);

        // Etiquetas de ancho y alto pegadas a las aristas, sin salirse ni tapar la principal.
        let width_lines = [format!("{width} px")];
        let width_size = pill_size(hdc, &width_lines, tag_px, scale);
        let width_candidates = [
            (left + (width - width_size.0) / 2, top - gap - width_size.1),
            (left + (width - width_size.0) / 2, bottom + gap),
            (left + gap, top + gap),
            (left + (width - width_size.0) / 2, top + gap),
        ];
        let (width_x, width_y) = choose_position(
            &width_candidates,
            width_size,
            screen_size,
            margin,
            &[main_rect],
        );
        let width_rect = (
            width_x,
            width_y,
            width_x + width_size.0,
            width_y + width_size.1,
        );
        let height_lines = [format!("{height} px")];
        let height_size = pill_size(hdc, &height_lines, tag_px, scale);
        let height_candidates = [
            (
                left - gap - height_size.0,
                top + (height - height_size.1) / 2,
            ),
            (right + gap, top + (height - height_size.1) / 2),
            (left + gap, top + (height - height_size.1) / 2),
            (
                right - gap - height_size.0,
                top + (height - height_size.1) / 2,
            ),
        ];
        let (height_x, height_y) = choose_position(
            &height_candidates,
            height_size,
            screen_size,
            margin,
            &[main_rect, width_rect],
        );
        draw_pill(hdc, width_x, width_y, &width_lines, tag_px, scale);
        draw_pill(hdc, height_x, height_y, &height_lines, tag_px, scale);
        draw_pill(hdc, label_x, label_y, &lines, label_px, scale);
        return;
    }
    // Sin arrastre: foco alrededor del cursor, guías, marcador y aviso fijo arriba.
    let spot = scaled(48, scale);
    dim_outside(
        hdc,
        Some((cur_x - spot, cur_y - spot, cur_x + spot, cur_y + spot)),
        screen.width,
        screen.height,
        46,
    );
    draw_guides(hdc, cur_x, cur_y, screen.width, screen.height, scale);
    draw_pixel_cursor(hdc, cur_x, cur_y, scale);
    draw_hint_pill(
        hdc,
        screen_size,
        &t("tools.system.screen_ruler.out.hint_title"),
        &t("tools.system.screen_ruler.out.hint_body"),
        label_px,
        scale,
    );
}

#[cfg(test)]
#[path = "../../tests/unit/system_ruler_tests.rs"]
mod tests;
