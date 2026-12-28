//! Lector de códigos QR (tanda 5, `system.qr_read`).
//!
//! Con archivo decodifica esa imagen; si el campo queda vacío, captura el monitor bajo el
//! cursor y pide arrastrar un rectángulo sobre el código (Escape cancela). La detección usa
//! `rqrr` (Rust puro) y prueba la imagen original, rotaciones de 90° y varias escalas.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;

use dux_contracts::result::{CodeView, ResultView};
use dux_contracts::tool::{
    Category, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput,
    ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, dim_outside, draw_guides,
    draw_hint_pill, draw_pill, draw_pixel_cursor, draw_selection_frame, pill_size,
    place_beside_rect, rect_from_points, scaled, ui_scale,
};

const LABEL_PX: i32 = 15;
/// Lado mínimo de la región seleccionada en pantalla.
const MIN_REGION: i32 = 8;
const MAX_SCALED_SIDE: f32 = 6000.0;

/// Rectángulo seleccionado sobre la captura: inicio y fin en coordenadas locales.
type Selection = Rc<RefCell<Option<(i32, i32, i32, i32)>>>;

/// Decodifica todos los QR legibles de una imagen: primero la original, luego rotaciones de
/// 90° y por último escalas (ampliar o reducir) hasta encontrar alguno.
pub fn decode_qr(image: &DynamicImage) -> Vec<String> {
    let luma = image.to_luma8();
    let (width, height) = (luma.width(), luma.height());
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let found = decode_luma(&luma);
    if !found.is_empty() {
        return found;
    }
    let mut rotated = luma.clone();
    for _ in 0..3 {
        rotated = image::imageops::rotate90(&rotated);
        let found = decode_luma(&rotated);
        if !found.is_empty() {
            return found;
        }
    }
    for factor in [2.0f32, 0.5, 3.0, 0.35] {
        let scaled_width = (width as f32 * factor).round().max(1.0) as u32;
        let scaled_height = (height as f32 * factor).round().max(1.0) as u32;
        if scaled_width == width && scaled_height == height {
            continue;
        }
        if scaled_width < 32 || scaled_height < 32 {
            continue;
        }
        if scaled_width as f32 > MAX_SCALED_SIDE || scaled_height as f32 > MAX_SCALED_SIDE {
            continue;
        }
        let scaled =
            image::imageops::resize(&luma, scaled_width, scaled_height, FilterType::Triangle);
        let found = decode_luma(&scaled);
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

fn decode_luma(luma: &GrayImage) -> Vec<String> {
    let mut prepared = rqrr::PreparedImage::prepare(luma.clone());
    let grids = prepared.detect_grids();
    let mut texts: Vec<String> = Vec::new();
    for grid in grids {
        let mut bytes = Vec::new();
        if grid.decode_to(&mut bytes).is_ok() {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if !text.is_empty() && !texts.contains(&text) {
                texts.push(text);
            }
        }
    }
    texts
}

#[derive(Clone, Copy)]
struct QrDrag {
    start: Option<(i32, i32)>,
    current: (i32, i32),
}

struct QrRead;

impl Tool for QrRead {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "system.qr_read",
            name_key: "tools.system.qr_read.title",
            description_key: "tools.system.qr_read.description",
            categories: &[Category::Misc],
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "file",
                        FieldKind::File(crate::image::FILTER_IMAGES),
                        "tools.system.qr_read.field.file",
                    )
                    .placeholder("tools.system.qr_read.placeholder.file")
                    .hint("tools.system.qr_read.hint.file"),
                ]
            }),
            custom_view: false,
            // Manual: con el archivo vacio se pulsa Ejecutar para capturar la pantalla.
            run_mode: RunMode::Manual,
        }
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let file = input.text("file").trim();
        let texts = if file.is_empty() {
            decode_from_screen(ctx)?
        } else {
            let path = PathBuf::from(file);
            let bytes = crate::image::read_input_bytes(&path)?;
            let image = crate::image::decode_image(&bytes, &path)?;
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(0.4, &t("tools.system.qr_read.progress.decode"));
            decode_qr(&image)
        };
        if texts.is_empty() {
            return Err(ToolError::failed(
                "no se detectó ningún código QR legible en la imagen",
            ));
        }
        ctx.progress(1.0, &t("tools.system.qr_read.progress.done"));
        let text = texts.join("\n");
        let view = ResultView::Code(CodeView {
            title: Some(t("tools.panel.result")),
            source: text.clone(),
        });
        Ok(ToolOutput::text(&text).with_view(view))
    }
}

/// Herramienta `system.qr_read`.
pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(QrRead)]
}

fn decode_from_screen(ctx: &dyn ToolRunContext) -> Result<Vec<String>, ToolError> {
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    ctx.progress(0.05, &t("tools.system.qr_read.progress.capture"));
    let screen = Rc::new(FrozenScreen::capture_under_cursor()?);
    let drag = Rc::new(RefCell::new(QrDrag {
        start: None,
        current: screen.cursor_local(),
    }));
    let selection: Selection = Rc::new(RefCell::new(None));
    let state = Rc::clone(&drag);
    let chosen = Rc::clone(&selection);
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
            if (x - start_x).abs() >= MIN_REGION && (y - start_y).abs() >= MIN_REGION {
                *chosen.borrow_mut() = Some((start_x, start_y, x, y));
                OverlayAction::Finish
            } else {
                OverlayAction::Continue
            }
        }
        OverlayEvent::Key { vk } if vk == u32::from(VK_ESCAPE.0) => OverlayAction::Cancel,
        OverlayEvent::Paint { hdc } => {
            paint_selection(hdc, ov.screen, *state.borrow());
            OverlayAction::Continue
        }
        _ => OverlayAction::Continue,
    })?;
    if end == OverlayEnd::Cancelled {
        return Err(ToolError::Cancelled);
    }
    let Some((start_x, start_y, end_x, end_y)) = *selection.borrow() else {
        return Err(ToolError::Cancelled);
    };
    let left = start_x.min(end_x).clamp(0, screen.width);
    let top = start_y.min(end_y).clamp(0, screen.height);
    let right = start_x.max(end_x).clamp(0, screen.width);
    let bottom = start_y.max(end_y).clamp(0, screen.height);
    let width = right - left;
    let height = bottom - top;
    if width < MIN_REGION || height < MIN_REGION {
        return Err(ToolError::invalid(
            "la región seleccionada es demasiado pequeña para leer un código QR",
        ));
    }
    if ctx.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    ctx.progress(0.5, &t("tools.system.qr_read.progress.decode"));
    let cropped = screen.crop_rgb(left, top, width, height);
    Ok(decode_qr(&DynamicImage::ImageRgb8(cropped)))
}

/// Texto de la píldora de medidas de la región seleccionada.
fn size_label(width: i32, height: i32) -> String {
    format!("{width} × {height} px")
}

fn paint_selection(hdc: HDC, screen: &FrozenScreen, drag: QrDrag) {
    let scale = ui_scale(screen.dpi);
    let screen_size = (screen.width, screen.height);
    let margin = scaled(12, scale);
    let label_px = scaled(LABEL_PX, scale);
    let (cur_x, cur_y) = (
        drag.current.0.clamp(0, (screen.width - 1).max(0)),
        drag.current.1.clamp(0, (screen.height - 1).max(0)),
    );
    if let Some((start_x, start_y)) = drag.start {
        let start_x = start_x.clamp(0, (screen.width - 1).max(0));
        let start_y = start_y.clamp(0, (screen.height - 1).max(0));
        let (left, top, right, bottom) = rect_from_points((start_x, start_y), (cur_x, cur_y));
        let rect = (left, top, right, bottom);
        // El fondo se atenúa fuera de la selección y la región del QR queda nítida.
        dim_outside(hdc, Some(rect), screen.width, screen.height, 118);
        draw_guides(hdc, cur_x, cur_y, screen.width, screen.height, scale);
        draw_selection_frame(hdc, rect, scale);
        let lines = [size_label(right - left, bottom - top)];
        let size = pill_size(hdc, &lines, label_px, scale);
        let (label_x, label_y) =
            place_beside_rect(rect, size, screen_size, margin, scaled(10, scale));
        draw_pill(hdc, label_x, label_y, &lines, label_px, scale);
        return;
    }
    // Sin arrastre: foco suave alrededor del cursor, guías, marcador y aviso fijo arriba.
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
        &t("tools.system.qr_read.out.hint_title"),
        &t("tools.system.qr_read.out.hint_body"),
        label_px,
        scale,
    );
}

#[cfg(test)]
#[path = "../../tests/unit/system_qr_tests.rs"]
mod tests;
