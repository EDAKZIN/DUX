//! Lector de códigos QR (tanda 5, `system.qr_read`).
//!
//! Con archivo decodifica esa imagen; si el campo queda vacío, captura el monitor bajo el
//! cursor y pide arrastrar un rectángulo sobre el código (Escape cancela). La detección usa
//! `rqrr` (Rust puro) y prueba la imagen original, rotaciones de 90° y varias escalas.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;

use dux_contracts::tool::{
    Category, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

use super::capture::{
    FrozenOverlay, FrozenScreen, OverlayAction, OverlayEnd, OverlayEvent, draw_contrast_line,
    draw_contrast_rect, draw_label, label_size, place_near,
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
        Ok(ToolOutput::text(&texts.join("\n")))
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

fn paint_selection(hdc: HDC, screen: &FrozenScreen, drag: QrDrag) {
    let (cur_x, cur_y) = (
        drag.current.0.clamp(0, (screen.width - 1).max(0)),
        drag.current.1.clamp(0, (screen.height - 1).max(0)),
    );
    let lines = if let Some((start_x, start_y)) = drag.start {
        let start_x = start_x.clamp(0, (screen.width - 1).max(0));
        let start_y = start_y.clamp(0, (screen.height - 1).max(0));
        let left = start_x.min(cur_x);
        let top = start_y.min(cur_y);
        let right = start_x.max(cur_x);
        let bottom = start_y.max(cur_y);
        draw_contrast_rect(hdc, left, top, right, bottom);
        draw_contrast_line(hdc, start_x, start_y, cur_x, cur_y);
        vec![format!("{} × {} px", right - left, bottom - top)]
    } else {
        draw_contrast_rect(hdc, cur_x - 6, cur_y - 6, cur_x + 7, cur_y + 7);
        vec![
            t("tools.system.qr_read.out.hint_title"),
            t("tools.system.qr_read.out.hint_body"),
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
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use image::{GenericImageView, Luma, Rgb, RgbImage};

    use super::*;
    use crate::SimpleContext;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(1);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("dux-qr-{}-{id}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn path_text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    /// Genera un PNG con el QR indicado usando el mismo crate que `dev.qr.generate`.
    fn save_qr_png(path: &Path, text: &str, module_px: u32, quiet: u32) {
        let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
            .unwrap();
        let width = code.width() as u32;
        let modules = code.to_colors();
        let side = (width + quiet * 2) * module_px;
        let mut canvas = GrayImage::from_pixel(side, side, Luma([255u8]));
        for (index, color) in modules.iter().enumerate() {
            if *color != qrcode::Color::Dark {
                continue;
            }
            let origin_x = (index as u32 % width) * module_px + quiet * module_px;
            let origin_y = (index as u32 / width) * module_px + quiet * module_px;
            for dy in 0..module_px {
                for dx in 0..module_px {
                    canvas.put_pixel(origin_x + dx, origin_y + dy, Luma([0u8]));
                }
            }
        }
        canvas.save(path).unwrap();
    }

    fn run_file(path: &Path) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(path.parent().unwrap_or(Path::new(".")));
        tools()
            .remove(0)
            .run(&ToolInput::new().with("file", path_text(path)), &ctx)
    }

    #[test]
    fn catalogo_y_descriptor() {
        let tool = tools().remove(0);
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.id, "system.qr_read");
        assert_eq!(descriptor.categories, &[Category::Misc]);
        assert!(!descriptor.custom_view);
        assert_eq!(descriptor.fields.len(), 1);
        let field = descriptor.fields[0];
        assert_eq!(field.key, "file");
        assert!(!field.required, "el archivo es opcional");
        assert!(matches!(field.kind, FieldKind::File(filters) if !filters.is_empty()));
    }

    #[test]
    fn decodifica_qr_desde_archivo_png() {
        let dir = TempDir::new("archivo");
        let png = dir.join("qr.png");
        save_qr_png(&png, "https://dux.local/hola?x=1", 8, 4);
        let output = run_file(&png).unwrap();
        assert_eq!(output.text.as_deref(), Some("https://dux.local/hola?x=1"));
        assert!(output.files.is_empty());
    }

    #[test]
    fn decodifica_qr_rotado_y_pequeno() {
        let dir = TempDir::new("rotado");
        let png = dir.join("qr.png");
        let content = "DUX lector QR 123";
        save_qr_png(&png, content, 8, 4);

        // Rotado 90 grados: debe leerse igual (se prueba la imagen tal cual y rotaciones).
        let rotated = dir.join("rotado.png");
        image::open(&png)
            .unwrap()
            .rotate90()
            .save(&rotated)
            .unwrap();
        assert_eq!(
            decode_qr(&image::open(&rotated).unwrap()),
            vec![content.to_string()]
        );
        assert_eq!(run_file(&rotated).unwrap().text.as_deref(), Some(content));

        // Reducido a 110 px: la primera pasada puede fallar y se recupera ampliando.
        let small = image::open(&png)
            .unwrap()
            .resize_exact(110, 110, FilterType::Triangle);
        assert_eq!(decode_qr(&small), vec![content.to_string()]);
        let small_png = dir.join("pequeno.png");
        small.save(&small_png).unwrap();
        assert_eq!(run_file(&small_png).unwrap().text.as_deref(), Some(content));
    }

    #[test]
    fn decodifica_varios_qr_en_la_misma_imagen() {
        let dir = TempDir::new("varios");
        let first = dir.join("uno.png");
        let second = dir.join("dos.png");
        save_qr_png(&first, "PRIMERO", 6, 4);
        save_qr_png(&second, "SEGUNDO", 6, 4);
        let first_image = image::open(&first).unwrap();
        let second_image = image::open(&second).unwrap();
        let (width, height) = first_image.dimensions();
        let mut canvas = RgbImage::from_pixel(width * 2 + 40, height + 40, Rgb([255, 255, 255]));
        image::imageops::replace(&mut canvas, &first_image.to_rgb8(), 10i64, 10i64);
        image::imageops::replace(
            &mut canvas,
            &second_image.to_rgb8(),
            i64::from(width) + 30,
            10i64,
        );
        let combined = dir.join("combinado.png");
        DynamicImage::ImageRgb8(canvas).save(&combined).unwrap();
        let output = run_file(&combined).unwrap();
        let text = output.text.unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.contains(&"PRIMERO"), "texto: {text}");
        assert!(lines.contains(&"SEGUNDO"), "texto: {text}");
        assert_eq!(lines.len(), 2, "texto: {text}");
    }

    #[test]
    fn imagen_sin_qr_y_archivos_invalidos() {
        let dir = TempDir::new("errores");
        let plain = dir.join("degradado.png");
        let mut image = RgbImage::new(160, 120);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = Rgb([(x * 255 / 160) as u8, (y * 255 / 120) as u8, 128]);
        }
        DynamicImage::ImageRgb8(image).save(&plain).unwrap();
        assert!(decode_qr(&image::open(&plain).unwrap()).is_empty());
        let result = run_file(&plain);
        assert!(matches!(result, Err(ToolError::Failed(_))), "{result:?}");

        let missing = run_file(&dir.join("no-existe.png"));
        assert!(matches!(missing, Err(ToolError::Invalid(_))));

        let text_file = dir.join("texto.png");
        fs::write(&text_file, b"no soy una imagen").unwrap();
        let invalid = run_file(&text_file);
        assert!(matches!(invalid, Err(ToolError::Invalid(_))));
    }
}
