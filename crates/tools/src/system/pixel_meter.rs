//! Medidor de píxeles (tanda 5, `system.pixel_meter`).
//!
//! Overlay con la captura congelada del monitor bajo el cursor: una etiqueta siguiendo al
//! ratón muestra las coordenadas locales del monitor y el color del píxel. Un clic izquierdo
//! o Escape termina y devuelve `X, Y · #RRGGBB`.

use std::cell::RefCell;
use std::rc::Rc;

use dux_contracts::tool::{
    Category, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, draw_contrast_rect,
    draw_label, draw_line, label_size, place_near, rgb_hex,
};

const LABEL_PX: i32 = 15;

/// Lectura del medidor: posición local del monitor y color del píxel.
type Reading = Rc<RefCell<Option<(i32, i32, [u8; 3])>>>;

/// Lectura del medidor: `X, Y · #RRGGBB`.
pub fn format_reading(x: i32, y: i32, rgb: [u8; 3]) -> String {
    format!("{x}, {y} · {}", rgb_hex(rgb))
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
        Ok(ToolOutput::text(&format_reading(x, y, rgb)))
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

    // Líneas de referencia hasta los bordes del monitor.
    draw_line(hdc, 0, y, screen.width, y, [0, 0, 0], 3);
    draw_line(hdc, 0, y, screen.width, y, [255, 255, 255], 1);
    draw_line(hdc, x, 0, x, screen.height, [0, 0, 0], 3);
    draw_line(hdc, x, 0, x, screen.height, [255, 255, 255], 1);
    draw_contrast_rect(hdc, x - 6, y - 6, x + 7, y + 7);

    let lines = vec![
        format!("X: {x}, Y: {y}"),
        rgb_hex(rgb),
        format!("RGB: {}, {}, {}", rgb[0], rgb[1], rgb[2]),
    ];
    let (label_w, label_h) = label_size(hdc, &lines, LABEL_PX);
    let (label_x, label_y) = place_near(
        (x, y),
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
    fn lectura_legible() {
        assert_eq!(
            format_reading(123, 456, [0xAA, 0xBB, 0xCC]),
            "123, 456 · #AABBCC"
        );
        assert_eq!(format_reading(0, 0, [0, 0, 0]), "0, 0 · #000000");
        assert_eq!(
            format_reading(-1, 1080, [255, 255, 255]),
            "-1, 1080 · #FFFFFF"
        );
    }

    #[test]
    fn descriptor_de_la_herramienta() {
        let tool = tools().remove(0);
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.id, "system.pixel_meter");
        assert_eq!(descriptor.categories, &[Category::Misc]);
        assert!(descriptor.fields.is_empty());
        assert!(!descriptor.custom_view);
    }
}
