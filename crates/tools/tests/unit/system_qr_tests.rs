use std::fs;
use std::path::Path;

use image::{GenericImageView, Luma, Rgb, RgbImage};

use super::*;
use crate::SimpleContext;
use crate::temp_dir;

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Genera un PNG con el QR indicado usando el mismo crate que `dev.qr.generate`.
fn save_qr_png(path: &Path, text: &str, module_px: u32, quiet: u32) {
    let code =
        qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).unwrap();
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
fn etiqueta_de_tamano_de_la_seleccion() {
    assert_eq!(size_label(320, 240), "320 × 240 px");
    assert_eq!(size_label(0, 0), "0 × 0 px");
}

#[test]
fn catalogo_y_descriptor() {
    let tool = tools().remove(0);
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.id, "system.qr_read");
    assert_eq!(descriptor.categories, &[Category::Misc]);
    assert!(!descriptor.custom_view);
    // Manual: el boton Ejecutar lanza la captura de pantalla cuando el archivo esta vacio.
    assert_eq!(descriptor.run_mode, RunMode::Manual);
    assert_eq!(descriptor.fields.len(), 1);
    let field = descriptor.fields[0];
    assert_eq!(field.key, "file");
    assert!(!field.required, "el archivo es opcional");
    assert!(matches!(field.kind, FieldKind::File(filters) if !filters.is_empty()));
}

#[test]
fn decodifica_qr_desde_archivo_png() {
    let dir = temp_dir("archivo");
    let png = dir.path().join("qr.png");
    save_qr_png(&png, "https://dux.local/hola?x=1", 8, 4);
    let output = run_file(&png).unwrap();
    assert_eq!(output.text.as_deref(), Some("https://dux.local/hola?x=1"));
    assert_eq!(
        output.view,
        Some(ResultView::Code(CodeView {
            title: Some(dux_core::i18n::t("tools.panel.result")),
            source: "https://dux.local/hola?x=1".to_string(),
        }))
    );
    assert!(output.files.is_empty());
}

#[test]
fn decodifica_qr_rotado_y_pequeno() {
    let dir = temp_dir("rotado");
    let png = dir.path().join("qr.png");
    let content = "DUX lector QR 123";
    save_qr_png(&png, content, 8, 4);

    // Rotado 90 grados: debe leerse igual (se prueba la imagen tal cual y rotaciones).
    let rotated = dir.path().join("rotado.png");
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
    let small_png = dir.path().join("pequeno.png");
    small.save(&small_png).unwrap();
    assert_eq!(run_file(&small_png).unwrap().text.as_deref(), Some(content));
}

#[test]
fn decodifica_varios_qr_en_la_misma_imagen() {
    let dir = temp_dir("varios");
    let first = dir.path().join("uno.png");
    let second = dir.path().join("dos.png");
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
    let combined = dir.path().join("combinado.png");
    DynamicImage::ImageRgb8(canvas).save(&combined).unwrap();
    let output = run_file(&combined).unwrap();
    let view = output.view.clone();
    let text = output.text.unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"PRIMERO"), "texto: {text}");
    assert!(lines.contains(&"SEGUNDO"), "texto: {text}");
    assert_eq!(lines.len(), 2, "texto: {text}");
    assert_eq!(
        view,
        Some(ResultView::Code(CodeView {
            title: Some(dux_core::i18n::t("tools.panel.result")),
            source: text.clone(),
        }))
    );
}

#[test]
fn imagen_sin_qr_y_archivos_invalidos() {
    let dir = temp_dir("errores");
    let plain = dir.path().join("degradado.png");
    let mut image = RgbImage::new(160, 120);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        *pixel = Rgb([(x * 255 / 160) as u8, (y * 255 / 120) as u8, 128]);
    }
    DynamicImage::ImageRgb8(image).save(&plain).unwrap();
    assert!(decode_qr(&image::open(&plain).unwrap()).is_empty());
    let result = run_file(&plain);
    assert!(matches!(result, Err(ToolError::Failed(_))), "{result:?}");

    let missing = run_file(&dir.path().join("no-existe.png"));
    assert!(matches!(missing, Err(ToolError::Invalid(_))));

    let text_file = dir.path().join("texto.png");
    fs::write(&text_file, b"no soy una imagen").unwrap();
    let invalid = run_file(&text_file);
    assert!(matches!(invalid, Err(ToolError::Invalid(_))));
}
