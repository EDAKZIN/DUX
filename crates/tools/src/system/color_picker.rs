//! Selector de color de pantalla (tanda 5, `system.color_picker`).
//!
//! Captura el monitor bajo el cursor y lo muestra congelado en una ventana overlay propia.
//! Al mover el ratón se dibuja una lupa de 15x15 píxeles ampliada 8x y una etiqueta con la
//! posición y el color; el clic izquierdo confirma y Escape cancela.

use std::cell::RefCell;
use std::rc::Rc;

use dux_contracts::tool::{
    Category, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, draw_contrast_rect,
    draw_label, draw_line, fill_rect, label_size, place_near, rgb_hex,
};

const ZOOM: i32 = 8;
/// Celdas por lado de la lupa (impar para centrar el píxel bajo el cursor).
const CELLS: i32 = 15;
const LABEL_PX: i32 = 15;
const GRID_COLOR: [u8; 3] = [70, 74, 84];

/// Color capturado con la posición local del monitor donde se hizo clic.
type Picked = Rc<RefCell<Option<([u8; 3], i32, i32)>>>;

/// Convierte RGB (0..255) a HSL: tono en grados [0, 360), saturación y luminosidad en %.
pub fn rgb_to_hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let r = f64::from(rgb[0]) / 255.0;
    let g = f64::from(rgb[1]) / 255.0;
    let b = f64::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta <= f64::EPSILON {
        return (0.0, 0.0, lightness * 100.0);
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if (max - r).abs() <= f64::EPSILON {
        60.0 * (((g - b) / delta) % 6.0)
    } else if (max - g).abs() <= f64::EPSILON {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let hue = if hue < 0.0 { hue + 360.0 } else { hue };
    (hue, saturation * 100.0, lightness * 100.0)
}

/// Etiquetas traducidas del resultado del selector.
pub struct ColorLabels<'a> {
    pub hex: &'a str,
    pub rgb: &'a str,
    pub hsl: &'a str,
    pub position: &'a str,
}

/// Texto de resultado: `HEX #RRGGBB`, `RGB: r, g, b`, `HSL: h°, s%, l%` y posición.
pub fn format_color(rgb: [u8; 3], x: i32, y: i32, labels: &ColorLabels<'_>) -> String {
    let (hue, saturation, lightness) = rgb_to_hsl(rgb);
    format!(
        "{} {}\n{}: {}, {}, {}\n{}: {:.0}°, {:.0}%, {:.0}%\n{}: {}, {}",
        labels.hex,
        rgb_hex(rgb),
        labels.rgb,
        rgb[0],
        rgb[1],
        rgb[2],
        labels.hsl,
        hue,
        saturation,
        lightness,
        labels.position,
        x,
        y
    )
}

struct ColorPicker;

impl Tool for ColorPicker {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "system.color_picker",
            name_key: "tools.system.color_picker.title",
            description_key: "tools.system.color_picker.description",
            categories: &[Category::Misc],
            fields: &[],
            custom_view: false,
        }
    }

    fn run(&self, _input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let screen = Rc::new(FrozenScreen::capture_under_cursor()?);
        let hover = Rc::new(RefCell::new(screen.cursor_local()));
        let picked: Picked = Rc::new(RefCell::new(None));
        let hover_on_paint = Rc::clone(&hover);
        let picked_on_click = Rc::clone(&picked);
        let end = FrozenOverlay::run(&screen, ctx, move |ov, event| match event {
            OverlayEvent::Tick | OverlayEvent::MouseMove { .. } => {
                *hover_on_paint.borrow_mut() = ov.screen.cursor_local();
                OverlayAction::Continue
            }
            OverlayEvent::LeftDown { x, y } => {
                if let Some(rgb) = ov.screen.pixel(x, y) {
                    *picked_on_click.borrow_mut() = Some((rgb, x, y));
                    OverlayAction::Finish
                } else {
                    OverlayAction::Continue
                }
            }
            OverlayEvent::Key { vk } if vk == u32::from(VK_ESCAPE.0) => OverlayAction::Cancel,
            OverlayEvent::Paint { hdc } => {
                let (x, y) = *hover_on_paint.borrow();
                let hover = (
                    x.clamp(0, (ov.screen.width - 1).max(0)),
                    y.clamp(0, (ov.screen.height - 1).max(0)),
                );
                paint_picker(hdc, ov.screen, hover);
                OverlayAction::Continue
            }
            _ => OverlayAction::Continue,
        })?;
        if end == OverlayEnd::Cancelled {
            return Err(ToolError::Cancelled);
        }
        let Some((rgb, x, y)) = *picked.borrow() else {
            return Err(ToolError::Cancelled);
        };
        let hex = t("tools.system.color_picker.out.hex");
        let rgb_label = t("tools.system.color_picker.out.rgb");
        let hsl_label = t("tools.system.color_picker.out.hsl");
        let position_label = t("tools.system.color_picker.out.position");
        let labels = ColorLabels {
            hex: &hex,
            rgb: &rgb_label,
            hsl: &hsl_label,
            position: &position_label,
        };
        Ok(ToolOutput::text(&format_color(rgb, x, y, &labels)))
    }
}

/// Herramienta `system.color_picker`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(ColorPicker)]
}

fn paint_picker(hdc: HDC, screen: &FrozenScreen, (hx, hy): (i32, i32)) {
    let (hx, hy) = (
        hx.clamp(0, (screen.width - 1).max(0)),
        hy.clamp(0, (screen.height - 1).max(0)),
    );
    let rgb = screen.pixel_clamped(hx, hy);

    // Píxel exacto que se va a capturar.
    draw_contrast_rect(hdc, hx - 7, hy - 7, hx + 8, hy + 8);

    // Lupa: rejilla de celdas de ZOOM píxeles, una por píxel de pantalla.
    let size = CELLS * ZOOM;
    let (lx, ly) = place_near(
        (hx, hy),
        (size, size),
        (screen.width, screen.height),
        12,
        28,
    );
    fill_rect(
        hdc,
        lx - 2,
        ly - 2,
        lx + size + 2,
        ly + size + 2,
        [245, 247, 250],
    );
    fill_rect(
        hdc,
        lx - 1,
        ly - 1,
        lx + size + 1,
        ly + size + 1,
        [18, 19, 23],
    );
    let half = CELLS / 2;
    for cy in 0..CELLS {
        for cx in 0..CELLS {
            let color = screen.pixel_clamped(hx + cx - half, hy + cy - half);
            let left = lx + cx * ZOOM;
            let top = ly + cy * ZOOM;
            fill_rect(hdc, left, top, left + ZOOM, top + ZOOM, color);
        }
    }
    // Rejilla de la lupa y celda central resaltada.
    for index in 1..CELLS {
        let offset = index * ZOOM;
        draw_line(hdc, lx + offset, ly, lx + offset, ly + size, GRID_COLOR, 1);
        draw_line(hdc, lx, ly + offset, lx + size, ly + offset, GRID_COLOR, 1);
    }
    let center_left = lx + half * ZOOM;
    let center_top = ly + half * ZOOM;
    draw_contrast_rect(
        hdc,
        center_left,
        center_top,
        center_left + ZOOM,
        center_top + ZOOM,
    );

    let (hue, saturation, lightness) = rgb_to_hsl(rgb);
    let lines = vec![
        format!(
            "{} {}",
            t("tools.system.color_picker.out.hex"),
            rgb_hex(rgb)
        ),
        format!(
            "{}: {}, {}, {}",
            t("tools.system.color_picker.out.rgb"),
            rgb[0],
            rgb[1],
            rgb[2]
        ),
        format!(
            "{}: {:.0}°, {:.0}%, {:.0}%",
            t("tools.system.color_picker.out.hsl"),
            hue,
            saturation,
            lightness
        ),
        format!(
            "{}: {}, {}",
            t("tools.system.color_picker.out.position"),
            hx,
            hy
        ),
    ];
    let (label_w, label_h) = label_size(hdc, &lines, LABEL_PX);
    let label_x = lx.clamp(12, (screen.width - label_w - 12).max(12));
    let below = ly + size + 8;
    let label_y = if below + label_h <= screen.height - 8 {
        below
    } else {
        (ly - label_h - 8).max(8)
    };
    draw_label(hdc, label_x, label_y, &lines, LABEL_PX);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: (f64, f64, f64), expected: (f64, f64, f64), tolerance: f64) {
        assert!(
            (actual.0 - expected.0).abs() <= tolerance
                && (actual.1 - expected.1).abs() <= tolerance
                && (actual.2 - expected.2).abs() <= tolerance,
            "obtenido {actual:?}, esperado {expected:?}"
        );
    }

    #[test]
    fn conversions_rgb_a_hsl() {
        approx(rgb_to_hsl([255, 0, 0]), (0.0, 100.0, 50.0), 0.01);
        approx(rgb_to_hsl([0, 255, 0]), (120.0, 100.0, 50.0), 0.01);
        approx(rgb_to_hsl([0, 0, 255]), (240.0, 100.0, 50.0), 0.01);
        approx(rgb_to_hsl([255, 128, 0]), (30.1, 100.0, 50.0), 0.05);
        approx(rgb_to_hsl([255, 255, 255]), (0.0, 0.0, 100.0), 0.01);
        approx(rgb_to_hsl([0, 0, 0]), (0.0, 0.0, 0.0), 0.01);
        approx(rgb_to_hsl([128, 128, 128]), (0.0, 0.0, 50.2), 0.05);
        // Azul violáceo: el tono negativo se corrige sumando 360.
        let (hue, saturation, lightness) = rgb_to_hsl([128, 0, 255]);
        assert!((hue - 270.1).abs() < 0.1, "tono {hue}");
        assert!((saturation - 100.0).abs() < 0.01);
        assert!((lightness - 50.0).abs() < 0.01);
    }

    #[test]
    fn formato_de_resultado() {
        let labels = ColorLabels {
            hex: "HEX",
            rgb: "RGB",
            hsl: "HSL",
            position: "Posición",
        };
        assert_eq!(
            format_color([255, 128, 0], 10, 20, &labels),
            "HEX #FF8000\nRGB: 255, 128, 0\nHSL: 30°, 100%, 50%\nPosición: 10, 20"
        );
        assert_eq!(
            format_color([0, 255, 136], 0, 0, &labels),
            "HEX #00FF88\nRGB: 0, 255, 136\nHSL: 152°, 100%, 50%\nPosición: 0, 0"
        );
    }

    #[test]
    fn descriptor_de_la_herramienta() {
        let tool = tools().remove(0);
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.id, "system.color_picker");
        assert_eq!(descriptor.categories, &[Category::Misc]);
        assert!(descriptor.fields.is_empty());
        assert!(!descriptor.custom_view);
    }
}
