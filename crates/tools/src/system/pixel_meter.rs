//! Medidor de píxeles (tanda 5, `system.pixel_meter`).
//!
//! Overlay con la captura congelada del monitor bajo el cursor: una etiqueta siguiendo al
//! ratón muestra las coordenadas locales del monitor y el color del píxel. Un clic izquierdo
//! o Escape termina y devuelve `X, Y · #RRGGBB`.

use std::cell::RefCell;
use std::rc::Rc;

use dux_contracts::result::{ColorView, ResultView};
use dux_contracts::tool::{
    Category, RunMode, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, choose_position,
    dim_outside, draw_guides, draw_hint_pill, draw_pill_with_swatch, draw_pixel_cursor,
    hint_pill_rect, pill_size_with_swatch, rgb_hex, scaled, ui_scale,
};

const LABEL_PX: i32 = 15;

/// Lectura del medidor: posición local del monitor y color del píxel.
type Reading = Rc<RefCell<Option<(i32, i32, [u8; 3])>>>;

/// Lectura del medidor: `X, Y · #RRGGBB`.
pub fn format_reading(x: i32, y: i32, rgb: [u8; 3]) -> String {
    format!("{x}, {y} · {}", rgb_hex(rgb))
}

/// Vista de la lectura: muestra de color con la posición del píxel.
pub fn format_reading_view(x: i32, y: i32, rgb: [u8; 3], position: &str) -> ColorView {
    super::color_picker::format_color_view(rgb, x, y, position)
}

fn escape_pressed() -> bool {
    (unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } as u16 & 0x8000) != 0
}

struct PixelMeter;

impl Tool for PixelMeter {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "system.pixel_meter",
            name_key: "tools.system.pixel_meter.title",
            description_key: "tools.system.pixel_meter.description",
            categories: &[Category::Misc],
            fields: &[],
            custom_view: false,
            run_mode: RunMode::Manual,
        }
    }

    fn run(&self, _input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let screen = Rc::new(FrozenScreen::capture_under_cursor()?);
        let current = Rc::new(RefCell::new(screen.cursor_local()));
        let reading: Reading = Rc::new(RefCell::new(None));
        let current_on_event = Rc::clone(&current);
        let reading_on_event = Rc::clone(&reading);
        let end = FrozenOverlay::run(&screen, ctx, move |ov, event| match event {
            OverlayEvent::Tick => {
                let point = ov.screen.cursor_local();
                *current_on_event.borrow_mut() = point;
                // Escape también termina aunque la ventana no tenga el foco de teclado.
                if escape_pressed() {
                    *reading_on_event.borrow_mut() =
                        Some((point.0, point.1, ov.screen.pixel_clamped(point.0, point.1)));
                    OverlayAction::Finish
                } else {
                    OverlayAction::Continue
                }
            }
            OverlayEvent::MouseMove { .. } => {
                *current_on_event.borrow_mut() = ov.screen.cursor_local();
                OverlayAction::Continue
            }
            OverlayEvent::LeftDown { x, y } => {
                if let Some(rgb) = ov.screen.pixel(x, y) {
                    *reading_on_event.borrow_mut() = Some((x, y, rgb));
                    OverlayAction::Finish
                } else {
                    OverlayAction::Continue
                }
            }
            OverlayEvent::Key { vk } if vk == u32::from(VK_ESCAPE.0) => {
                let (x, y) = *current_on_event.borrow();
                *reading_on_event.borrow_mut() = Some((x, y, ov.screen.pixel_clamped(x, y)));
                OverlayAction::Finish
            }
            OverlayEvent::Paint { hdc } => {
                let (x, y) = *current_on_event.borrow();
                paint_meter(hdc, ov.screen, (x, y));
                OverlayAction::Continue
            }
            _ => OverlayAction::Continue,
        })?;
        if end == OverlayEnd::Cancelled {
            return Err(ToolError::Cancelled);
        }
        let Some((x, y, rgb)) = *reading.borrow() else {
            return Err(ToolError::Cancelled);
        };
        let text = format_reading(x, y, rgb);
        let position = t("tools.system.color_picker.out.position");
        let view = format_reading_view(x, y, rgb, &position);
        Ok(ToolOutput::text(&text).with_view(ResultView::Color(view)))
    }
}

/// Herramienta `system.pixel_meter`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(PixelMeter)]
}

fn paint_meter(hdc: HDC, screen: &FrozenScreen, (x, y): (i32, i32)) {
    let x = x.clamp(0, (screen.width - 1).max(0));
    let y = y.clamp(0, (screen.height - 1).max(0));
    let rgb = screen.pixel_clamped(x, y);
    let scale = ui_scale(screen.dpi);
    let screen_size = (screen.width, screen.height);
    let margin = scaled(12, scale);
    let label_px = scaled(LABEL_PX, scale);

    // Píldora de instrucciones fija arriba; se calcula antes para no colocarla debajo de la lectura.
    let hint_rect = hint_pill_rect(
        hdc,
        screen_size,
        &t("tools.system.pixel_meter.title"),
        &t("tools.system.pixel_meter.description"),
        label_px,
        scale,
    );

    // Atenuado suave con un claro alrededor del píxel medido, guías finas y marcador exacto.
    let spot = scaled(9, scale);
    dim_outside(
        hdc,
        Some((x - spot, y - spot, x + spot + 1, y + spot + 1)),
        screen.width,
        screen.height,
        54,
    );
    draw_guides(hdc, x, y, screen.width, screen.height, scale);
    draw_pixel_cursor(hdc, x, y, scale);

    let lines = vec![
        format!("X: {x}, Y: {y}"),
        rgb_hex(rgb),
        format!("RGB: {}, {}, {}", rgb[0], rgb[1], rgb[2]),
    ];
    let size = pill_size_with_swatch(hdc, &lines, label_px, scale);
    let offset = scaled(24, scale);
    let gap = scaled(8, scale);
    let candidates = [
        (x + offset, y + offset),
        (x - offset - size.0, y + offset),
        (x + offset, y - offset - size.1),
        (x - offset - size.0, y - offset - size.1),
        (x - size.0 / 2, hint_rect.3 + gap),
    ];
    let (label_x, label_y) = choose_position(&candidates, size, screen_size, margin, &[hint_rect]);
    draw_pill_with_swatch(hdc, label_x, label_y, &lines, label_px, scale, rgb);

    draw_hint_pill(
        hdc,
        screen_size,
        &t("tools.system.pixel_meter.title"),
        &t("tools.system.pixel_meter.description"),
        label_px,
        scale,
    );
}

#[cfg(test)]
#[path = "../../tests/unit/system_pixel_meter_tests.rs"]
mod tests;
