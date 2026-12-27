//! Selector de color de pantalla (tanda 5, `system.color_picker`).
//!
//! Captura el monitor bajo el cursor y lo muestra congelado en una ventana overlay propia.
//! Al mover el ratón se dibuja una lupa de 15x15 píxeles ampliada 8x y una etiqueta con la
//! posición y el color; el clic izquierdo confirma y Escape cancela.

use std::cell::RefCell;
use std::rc::Rc;

use dux_contracts::result::{ColorView, KeyValueRow, ResultView};
use dux_contracts::tool::{
    Category, RunMode, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, choose_position,
    dim_outside, draw_contrast_line, draw_guides, draw_hint_pill, draw_pill_with_swatch,
    draw_pixel_cursor, draw_rect, fill_rect, fill_round_rect, grid_color, hint_pill_rect,
    pill_size_with_swatch, place_below_or_above, rgb_hex, scaled, ui_scale,
};

const ZOOM: i32 = 8;
/// Celdas por lado de la lupa (impar para centrar el píxel bajo el cursor).
const CELLS: i32 = 15;
const LABEL_PX: i32 = 15;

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

/// Vista de color con sus formatos y la posición en una fila extra.
pub fn format_color_view(rgb: [u8; 3], x: i32, y: i32, position: &str) -> ColorView {
    let (hue, saturation, lightness) = rgb_to_hsl(rgb);
    ColorView {
        red: rgb[0],
        green: rgb[1],
        blue: rgb[2],
        hex: rgb_hex(rgb),
        rgb: format!("rgb({}, {}, {})", rgb[0], rgb[1], rgb[2]),
        hsl: Some(format!("hsl({hue:.0}, {saturation:.0}%, {lightness:.0}%)")),
        extra: vec![KeyValueRow::new(position, format!("{x}, {y}"))],
    }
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
            run_mode: RunMode::Manual,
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
        let text = format_color(rgb, x, y, &labels);
        let view = format_color_view(rgb, x, y, &position_label);
        Ok(ToolOutput::text(&text).with_view(ResultView::Color(view)))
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
    let scale = ui_scale(screen.dpi);
    let screen_size = (screen.width, screen.height);
    let margin = scaled(12, scale);
    let label_px = scaled(LABEL_PX, scale);
    let gap = scaled(8, scale);

    // Píldora de instrucciones fija arriba; se calcula antes para que la lupa no la tape.
    let hint_rect = hint_pill_rect(
        hdc,
        screen_size,
        &t("tools.system.color_picker.title"),
        &t("tools.system.color_picker.description"),
        label_px,
        scale,
    );

    // Atenuado suave con un claro alrededor del píxel que se va a muestrear.
    let spot = scaled(9, scale);
    dim_outside(
        hdc,
        Some((hx - spot, hy - spot, hx + spot + 1, hy + spot + 1)),
        screen.width,
        screen.height,
        58,
    );
    draw_guides(hdc, hx, hy, screen.width, screen.height, scale);

    // Píxel exacto que se va a capturar.
    draw_pixel_cursor(hdc, hx, hy, scale);

    // Lupa: rejilla de celdas de `cell` píxeles, una por píxel de pantalla.
    let cell = scaled(ZOOM, scale);
    let half = CELLS / 2;
    let grid_size = CELLS * cell;
    let frame_border = scaled(3, scale);
    let frame_size = grid_size + frame_border * 2;
    let offset = scaled(28, scale);
    let candidates = [
        (hx + offset, hy + offset),
        (hx - offset - frame_size, hy + offset),
        (hx + offset, hy - offset - frame_size),
        (hx - offset - frame_size, hy - offset - frame_size),
        (hx - frame_size / 2, hint_rect.3 + gap),
    ];
    let (lx, ly) = choose_position(
        &candidates,
        (frame_size, frame_size),
        screen_size,
        margin,
        &[hint_rect],
    );
    let gx = lx + frame_border;
    let gy = ly + frame_border;

    // Sombra y marco redondeado oscuro de la lupa.
    let radius = scaled(12, scale);
    let shadow = scaled(2, scale);
    fill_round_rect(
        hdc,
        lx + shadow,
        ly + shadow,
        lx + frame_size + shadow,
        ly + frame_size + shadow,
        radius,
        [0, 0, 0],
    );
    fill_round_rect(
        hdc,
        lx,
        ly,
        lx + frame_size,
        ly + frame_size,
        radius,
        [14, 16, 21],
    );
    for cy in 0..CELLS {
        for cx in 0..CELLS {
            let color = screen.pixel_clamped(hx + cx - half, hy + cy - half);
            let left = gx + cx * cell;
            let top = gy + cy * cell;
            fill_rect(hdc, left, top, left + cell, top + cell, color);
        }
    }
    // Rejilla adaptativa: la línea se oscurece sobre celdas claras y se aclara sobre oscuras.
    for index in 1..CELLS {
        let line_x = gx + index * cell;
        for row in 0..CELLS {
            let base = screen.pixel_clamped(hx + (index - 1) - half, hy + row - half);
            let line_top = gy + row * cell;
            fill_rect(
                hdc,
                line_x,
                line_top,
                line_x + 1,
                line_top + cell,
                grid_color(base),
            );
        }
        let line_y = gy + index * cell;
        for col in 0..CELLS {
            let base = screen.pixel_clamped(hx + col - half, hy + (index - 1) - half);
            let line_left = gx + col * cell;
            fill_rect(
                hdc,
                line_left,
                line_y,
                line_left + cell,
                line_y + 1,
                grid_color(base),
            );
        }
    }
    // Filete claro alrededor de la imagen de la lupa.
    draw_rect(
        hdc,
        gx - 1,
        gy - 1,
        gx + grid_size + 1,
        gy + grid_size + 1,
        [255, 255, 255],
        1,
    );
    // Celda central resaltada con marco de doble contraste.
    let center_left = gx + half * cell;
    let center_top = gy + half * cell;
    draw_rect(
        hdc,
        center_left,
        center_top,
        center_left + cell,
        center_top + cell,
        [0, 0, 0],
        scaled(2, scale).min((cell / 3).max(1)),
    );
    draw_rect(
        hdc,
        center_left,
        center_top,
        center_left + cell,
        center_top + cell,
        [255, 255, 255],
        1,
    );
    // Mira: cuatro brazos de alto contraste desde la celda central hacia fuera del marco.
    let center_x = center_left + cell / 2;
    let center_y = center_top + cell / 2;
    let reticle = scaled(8, scale);
    draw_contrast_line(hdc, lx - reticle, center_y, lx, center_y);
    draw_contrast_line(
        hdc,
        lx + frame_size,
        center_y,
        lx + frame_size + reticle,
        center_y,
    );
    draw_contrast_line(hdc, center_x, ly - reticle, center_x, ly);
    draw_contrast_line(
        hdc,
        center_x,
        ly + frame_size,
        center_x,
        ly + frame_size + reticle,
    );

    // Píldora con muestra de color y valores, debajo o encima de la lupa según el espacio.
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
    let label_size = pill_size_with_swatch(hdc, &lines, label_px, scale);
    let (label_x, label_y) = place_below_or_above(
        (lx, ly, lx + frame_size, ly + frame_size),
        label_size,
        screen_size,
        margin,
        gap,
    );
    draw_pill_with_swatch(hdc, label_x, label_y, &lines, label_px, scale, rgb);

    // Instrucciones fijas arriba, siempre por encima del resto.
    draw_hint_pill(
        hdc,
        screen_size,
        &t("tools.system.color_picker.title"),
        &t("tools.system.color_picker.description"),
        label_px,
        scale,
    );
}

#[cfg(test)]
#[path = "../../tests/unit/system_color_picker_tests.rs"]
mod tests;
