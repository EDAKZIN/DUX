//! Edición: rotar, voltear, marcas de agua y eliminación de fondo por color.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ab_glyph::{FontArc, PxScale};
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use image::{DynamicImage, Rgba, RgbaImage};

use super::{
    FILTER_IMAGES, FILTER_PNG, ImgFormat, REENCODE_QUALITY, encode_image, load_image_file,
    optional_number, output_format, parse_hex_color, required_path, resolve_output_suffixed,
    rgb_hex, write_output,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Rotate),
        Box::new(Flip),
        Box::new(Watermark),
        Box::new(RemoveBackground),
    ]
}

const ROTATE_ANGLES: &[Choice] = &[
    Choice {
        value: "90",
        label_key: "tools.image.rotate.opt.90",
    },
    Choice {
        value: "180",
        label_key: "tools.image.rotate.opt.180",
    },
    Choice {
        value: "270",
        label_key: "tools.image.rotate.opt.270",
    },
];

// ---------------------------------------------------------------------------
// Rotar
// ---------------------------------------------------------------------------

struct Rotate;

impl Tool for Rotate {
    fn descriptor(&self) -> super::ToolDescriptor {
        super::descriptor!("image.rotate", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.rotate.field.file",
                )
                .required(),
                ToolField::new(
                    "angle",
                    FieldKind::Choice(ROTATE_ANGLES),
                    "tools.image.rotate.field.angle",
                )
                .default_value("90"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.rotate.field.output",
                )
                .hint("tools.image.rotate.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, format) = load_image_file(&source)?;
        let rotated = match input.choice("angle").unwrap_or("90") {
            "90" => image.rotate90(),
            "180" => image.rotate180(),
            "270" => image.rotate270(),
            other => {
                return Err(ToolError::invalid(format!(
                    "ángulo no válido: {other} (usa 90, 180 o 270)"
                )));
            }
        };
        let target_format = output_format(format, input.text("output"));
        let bytes = encode_image(&rotated, target_format, REENCODE_QUALITY)?;
        let output = resolve_output_suffixed(
            &source,
            input.text("output"),
            target_format.extension(),
            "-rotado",
        )?;
        write_output(&output, &bytes)?;
        Ok(ToolOutput::files(vec![output]))
    }
}

// ---------------------------------------------------------------------------
// Voltear
// ---------------------------------------------------------------------------

const FLIP_DIRECTIONS: &[Choice] = &[
    Choice {
        value: "horizontal",
        label_key: "tools.image.flip.opt.horizontal",
    },
    Choice {
        value: "vertical",
        label_key: "tools.image.flip.opt.vertical",
    },
    Choice {
        value: "both",
        label_key: "tools.image.flip.opt.both",
    },
];

struct Flip;

impl Tool for Flip {
    fn descriptor(&self) -> super::ToolDescriptor {
        super::descriptor!("image.flip", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.flip.field.file",
                )
                .required(),
                ToolField::new(
                    "direction",
                    FieldKind::Choice(FLIP_DIRECTIONS),
                    "tools.image.flip.field.direction",
                )
                .default_value("horizontal"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.flip.field.output",
                )
                .hint("tools.image.flip.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, format) = load_image_file(&source)?;
        let flipped = match input.choice("direction").unwrap_or("horizontal") {
            "horizontal" => image.fliph(),
            "vertical" => image.flipv(),
            "both" => image.fliph().flipv(),
            other => {
                return Err(ToolError::invalid(format!(
                    "dirección no válida: {other} (usa horizontal, vertical o both)"
                )));
            }
        };
        let target_format = output_format(format, input.text("output"));
        let bytes = encode_image(&flipped, target_format, REENCODE_QUALITY)?;
        let output = resolve_output_suffixed(
            &source,
            input.text("output"),
            target_format.extension(),
            "-volteado",
        )?;
        write_output(&output, &bytes)?;
        Ok(ToolOutput::files(vec![output]))
    }
}

// ---------------------------------------------------------------------------
// Marca de agua
// ---------------------------------------------------------------------------

const POSITIONS: &[Choice] = &[
    Choice {
        value: "top_left",
        label_key: "tools.image.watermark.opt.top_left",
    },
    Choice {
        value: "top_center",
        label_key: "tools.image.watermark.opt.top_center",
    },
    Choice {
        value: "top_right",
        label_key: "tools.image.watermark.opt.top_right",
    },
    Choice {
        value: "middle_left",
        label_key: "tools.image.watermark.opt.middle_left",
    },
    Choice {
        value: "center",
        label_key: "tools.image.watermark.opt.center",
    },
    Choice {
        value: "middle_right",
        label_key: "tools.image.watermark.opt.middle_right",
    },
    Choice {
        value: "bottom_left",
        label_key: "tools.image.watermark.opt.bottom_left",
    },
    Choice {
        value: "bottom_center",
        label_key: "tools.image.watermark.opt.bottom_center",
    },
    Choice {
        value: "bottom_right",
        label_key: "tools.image.watermark.opt.bottom_right",
    },
];

#[derive(Clone, Copy)]
enum AxisAlign {
    Start,
    Center,
    End,
}

fn position_align(value: &str) -> Result<(AxisAlign, AxisAlign), ToolError> {
    let (vertical, horizontal) = match value {
        "top_left" => (AxisAlign::Start, AxisAlign::Start),
        "top_center" => (AxisAlign::Start, AxisAlign::Center),
        "top_right" => (AxisAlign::Start, AxisAlign::End),
        "middle_left" => (AxisAlign::Center, AxisAlign::Start),
        "center" => (AxisAlign::Center, AxisAlign::Center),
        "middle_right" => (AxisAlign::Center, AxisAlign::End),
        "bottom_left" => (AxisAlign::End, AxisAlign::Start),
        "bottom_center" => (AxisAlign::End, AxisAlign::Center),
        "bottom_right" => (AxisAlign::End, AxisAlign::End),
        other => {
            return Err(ToolError::invalid(format!("posición no válida: {other}")));
        }
    };
    Ok((horizontal, vertical))
}

/// Carga la primera fuente TTF disponible del sistema (Segoe UI o Arial).
fn load_font() -> Result<FontArc, ToolError> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        let fonts = PathBuf::from(windir).join("Fonts");
        candidates.push(fonts.join("segoeui.ttf"));
        candidates.push(fonts.join("arial.ttf"));
    }
    candidates.push(PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"));
    candidates.push(PathBuf::from(r"C:\Windows\Fonts\arial.ttf"));
    for path in candidates {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Ok(font) = FontArc::try_from_vec(bytes) {
            return Ok(font);
        }
    }
    Err(ToolError::failed(
        "no se encontró una fuente TTF del sistema (segoeui.ttf o arial.ttf) para dibujar la marca de agua",
    ))
}

struct Watermark;

impl Tool for Watermark {
    fn descriptor(&self) -> super::ToolDescriptor {
        super::descriptor!("image.watermark", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.watermark.field.file",
                )
                .required(),
                ToolField::new("text", FieldKind::Text, "tools.image.watermark.field.text")
                    .required()
                    .placeholder("tools.image.watermark.field.text.placeholder"),
                ToolField::new(
                    "position",
                    FieldKind::Choice(POSITIONS),
                    "tools.image.watermark.field.position",
                )
                .default_value("bottom_right")
                .hint("tools.image.watermark.hint.position"),
                ToolField::new(
                    "size",
                    FieldKind::Number,
                    "tools.image.watermark.field.size",
                )
                .hint("tools.image.watermark.field.size.hint"),
                ToolField::new(
                    "opacity",
                    FieldKind::Number,
                    "tools.image.watermark.field.opacity",
                )
                .default_value("60")
                .hint("tools.image.watermark.hint.opacity"),
                ToolField::new(
                    "color",
                    FieldKind::Text,
                    "tools.image.watermark.field.color",
                )
                .placeholder("tools.image.watermark.field.color.placeholder")
                .hint("tools.image.watermark.field.color.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.watermark.field.output",
                )
                .hint("tools.image.watermark.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, format) = load_image_file(&source)?;
        let text = input.required_text("text")?;
        let (horizontal, vertical) =
            position_align(input.choice("position").unwrap_or("bottom_right"))?;
        let size_raw = input.text("size").trim();
        let requested_size = if size_raw.is_empty() {
            None
        } else {
            let value = input.number("size")?;
            if !(1.0..=1024.0).contains(&value) {
                return Err(ToolError::invalid(
                    "el tamaño de la letra debe estar entre 1 y 1024 píxeles",
                ));
            }
            Some(value as f32)
        };
        let opacity = optional_number(
            input,
            "opacity",
            60.0,
            0.0,
            100.0,
            "la opacidad debe estar entre 0 y 100",
        )?;
        let color_raw = input.text("color").trim();
        let color = if color_raw.is_empty() {
            [255, 255, 255]
        } else {
            parse_hex_color(color_raw)?
        };

        let mut canvas = image.to_rgba8();
        let width = canvas.width() as f32;
        let height = canvas.height() as f32;
        let margin = (width.min(height) * 0.03).clamp(4.0, 32.0);
        let available_width = (width - 2.0 * margin).max(1.0);
        let available_height = (height - 2.0 * margin).max(1.0);

        let font = load_font()?;
        let base_size =
            requested_size.unwrap_or_else(|| (width.min(height) * 0.08).clamp(12.0, 120.0));
        let (mut font_size, mut text_width, mut text_height) = measure_text(&font, text, base_size);
        if text_width > available_width || text_height > available_height {
            let shrink = (available_width / text_width.max(1.0))
                .min(available_height / text_height.max(1.0))
                .clamp(0.01, 1.0);
            font_size = (font_size * shrink).max(1.0);
            (font_size, text_width, text_height) = measure_text(&font, text, font_size);
        }
        let margin_px = margin.round() as i32;
        let image_width = canvas.width() as i32;
        let image_height = canvas.height() as i32;
        let text_w = text_width.round() as i32;
        let text_h = text_height.round() as i32;
        let x = match horizontal {
            AxisAlign::Start => margin_px,
            AxisAlign::Center => (image_width - text_w) / 2,
            AxisAlign::End => image_width - text_w - margin_px,
        };
        let y = match vertical {
            AxisAlign::Start => margin_px,
            AxisAlign::Center => (image_height - text_h) / 2,
            AxisAlign::End => image_height - text_h - margin_px,
        };
        let alpha = (opacity / 100.0 * 255.0).round().clamp(0.0, 255.0) as u8;
        let paint = Rgba([color[0], color[1], color[2], alpha]);
        imageproc::drawing::draw_text_mut(
            &mut canvas,
            paint,
            x,
            y,
            PxScale::from(font_size),
            &font,
            text,
        );

        let target_format = output_format(format, input.text("output"));
        let bytes = encode_image(
            &DynamicImage::ImageRgba8(canvas),
            target_format,
            REENCODE_QUALITY,
        )?;
        let output = resolve_output_suffixed(
            &source,
            input.text("output"),
            target_format.extension(),
            "-marca",
        )?;
        write_output(&output, &bytes)?;
        Ok(ToolOutput::files(vec![output]))
    }
}

fn measure_text(font: &FontArc, text: &str, size: f32) -> (f32, f32, f32) {
    let scale = PxScale::from(size);
    let (width, height) = imageproc::drawing::text_size(scale, font, text);
    (size, width as f32, height as f32)
}

// ---------------------------------------------------------------------------
// Eliminar fondo por color
// ---------------------------------------------------------------------------

struct RemoveBackground;

impl Tool for RemoveBackground {
    fn descriptor(&self) -> super::ToolDescriptor {
        super::descriptor!("image.remove_background", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.remove_background.field.file",
                )
                .required(),
                ToolField::new(
                    "color",
                    FieldKind::Text,
                    "tools.image.remove_background.field.color",
                )
                .placeholder("tools.image.remove_background.field.color.placeholder")
                .hint("tools.image.remove_background.hint.color"),
                ToolField::new(
                    "tolerance",
                    FieldKind::Number,
                    "tools.image.remove_background.field.tolerance",
                )
                .default_value("15")
                .hint("tools.image.remove_background.hint.tolerance"),
                ToolField::new(
                    "feather",
                    FieldKind::Bool,
                    "tools.image.remove_background.field.feather",
                )
                .default_value("true")
                .hint("tools.image.remove_background.field.feather.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PNG),
                    "tools.image.remove_background.field.output",
                )
                .hint("tools.image.remove_background.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, _) = load_image_file(&source)?;
        let tolerance = optional_number(
            input,
            "tolerance",
            15.0,
            0.0,
            100.0,
            "la tolerancia debe estar entre 0 y 100",
        )?;
        let color_raw = input.text("color").trim();
        let mut canvas = image.to_rgba8();
        let background = if color_raw.is_empty() {
            detect_background(&canvas)
        } else {
            parse_hex_color(color_raw)?
        };
        let feather = input.bool("feather");
        remove_background_color(&mut canvas, background, tolerance, feather);

        let raw_output = input.text("output").trim();
        let output = if raw_output.is_empty() {
            resolve_output_suffixed(&source, "", "png", "-sin-fondo")?
        } else {
            let mut path = PathBuf::from(raw_output);
            if path.extension().is_none() {
                path.set_extension("png");
            }
            let is_png = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
            if !is_png {
                return Err(ToolError::invalid(
                    "la salida del eliminador de fondo debe ser un archivo PNG (.png)",
                ));
            }
            if super::same_existing_file(&source, &path) {
                return Err(ToolError::invalid(
                    "la salida no puede ser el archivo de entrada",
                ));
            }
            path
        };
        let bytes = encode_image(&DynamicImage::ImageRgba8(canvas), ImgFormat::Png, 85)?;
        write_output(&output, &bytes)?;
        let text = format!(
            "{}: {}",
            t("tools.image.remove_background.out.background"),
            rgb_hex(background)
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
    }
}

/// Color dominante del borde (esquinas incluidas), agrupado en cubos de 5 bits.
fn detect_background(image: &RgbaImage) -> [u8; 3] {
    let width = image.width();
    let height = image.height();
    let mut buckets: BTreeMap<u16, (u32, [u64; 3])> = BTreeMap::new();
    let mut add = |pixel: &Rgba<u8>| {
        if pixel[3] == 0 {
            return;
        }
        let key = (u16::from(pixel[0] >> 3) << 10)
            | (u16::from(pixel[1] >> 3) << 5)
            | u16::from(pixel[2] >> 3);
        let entry = buckets.entry(key).or_insert((0, [0; 3]));
        entry.0 += 1;
        entry.1[0] += u64::from(pixel[0]);
        entry.1[1] += u64::from(pixel[1]);
        entry.1[2] += u64::from(pixel[2]);
    };
    for x in 0..width {
        add(image.get_pixel(x, 0));
        add(image.get_pixel(x, height - 1));
    }
    if height > 2 {
        for y in 1..height - 1 {
            add(image.get_pixel(0, y));
            add(image.get_pixel(width - 1, y));
        }
    }
    let Some((_, (count, sum))) = buckets
        .iter()
        .max_by(|left, right| left.1.0.cmp(&right.1.0).then_with(|| right.0.cmp(left.0)))
    else {
        return [0, 0, 0];
    };
    let count = u64::from(*count).max(1);
    [
        ((sum[0] + count / 2) / count) as u8,
        ((sum[1] + count / 2) / count) as u8,
        ((sum[2] + count / 2) / count) as u8,
    ]
}

/// Distancia euclídea máxima entre dos colores RGB (0..255).
const MAX_COLOR_DISTANCE: f64 = 441.672_955_930_063_7;

fn remove_background_color(
    image: &mut RgbaImage,
    background: [u8; 3],
    tolerance: f64,
    feather: bool,
) {
    let threshold = tolerance / 100.0 * MAX_COLOR_DISTANCE;
    for pixel in image.pixels_mut() {
        let dr = f64::from(pixel[0]) - f64::from(background[0]);
        let dg = f64::from(pixel[1]) - f64::from(background[1]);
        let db = f64::from(pixel[2]) - f64::from(background[2]);
        let distance = (dr * dr + dg * dg + db * db).sqrt();
        if distance < 1e-9 {
            pixel[3] = 0;
        } else if distance < threshold {
            if feather {
                let factor = distance / threshold;
                pixel[3] = (f64::from(pixel[3]) * factor).round().clamp(0.0, 255.0) as u8;
            } else {
                pixel[3] = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::test_util::{
        gradient_png, load_rgba, path_text, rgba_png, run, solid_png, temp_dir,
    };
    use std::fs;

    fn tool_input(path: &std::path::Path) -> ToolInput {
        ToolInput::new().with("file", path_text(path))
    }

    #[test]
    fn rotar_90_180_y_270() {
        let dir = temp_dir("rotate");
        let png = dir.path().join("foto.png");
        // 2x3: píxeles con el índice en el canal R.
        let mut pixels = Vec::new();
        for value in 0..6u8 {
            pixels.push([value, 0, 0, 255]);
        }
        rgba_png(&png, 2, 3, &pixels); // filas: [0,1], [2,3], [4,5]

        let r90 = run(&Rotate, tool_input(&png).with("angle", "90")).unwrap();
        assert_eq!(r90.files, vec![dir.path().join("foto-rotado.png")]);
        let image = load_rgba(&dir.path().join("foto-rotado.png"));
        assert_eq!((image.width(), image.height()), (3, 2));
        // rotate90 (horario): la primera columna original pasa a la última fila invertida.
        let reds: Vec<u8> = image.pixels().map(|pixel| pixel[0]).collect();
        assert_eq!(reds, vec![4, 2, 0, 5, 3, 1]);

        let r180 = run(
            &Rotate,
            tool_input(&png)
                .with("angle", "180")
                .with("output", path_text(&dir.path().join("r180.png"))),
        )
        .unwrap();
        assert_eq!(r180.files, vec![dir.path().join("r180.png")]);
        let image = load_rgba(&dir.path().join("r180.png"));
        let reds: Vec<u8> = image.pixels().map(|pixel| pixel[0]).collect();
        assert_eq!(reds, vec![5, 4, 3, 2, 1, 0]);

        let r270 = run(
            &Rotate,
            tool_input(&png)
                .with("angle", "270")
                .with("output", path_text(&dir.path().join("r270.png"))),
        )
        .unwrap();
        assert_eq!(r270.files.len(), 1);
        let image = load_rgba(&dir.path().join("r270.png"));
        assert_eq!((image.width(), image.height()), (3, 2));
        let reds: Vec<u8> = image.pixels().map(|pixel| pixel[0]).collect();
        assert_eq!(reds, vec![1, 3, 5, 0, 2, 4]);

        assert!(matches!(
            run(&Rotate, tool_input(&png).with("angle", "45")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Rotate, tool_input(&dir.path().join("no.png"))),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn voltear_horizontal_vertical_y_ambos() {
        let dir = temp_dir("flip");
        let png = dir.path().join("foto.png");
        let pixels = vec![
            [1, 0, 0, 255],
            [2, 0, 0, 255],
            [3, 0, 0, 255],
            [4, 0, 0, 255],
        ];
        rgba_png(&png, 2, 2, &pixels);

        let horizontal = run(&Flip, tool_input(&png)).unwrap();
        assert_eq!(horizontal.files, vec![dir.path().join("foto-volteado.png")]);
        let reds: Vec<u8> = load_rgba(&dir.path().join("foto-volteado.png"))
            .pixels()
            .map(|pixel| pixel[0])
            .collect();
        assert_eq!(reds, vec![2, 1, 4, 3]);

        run(
            &Flip,
            tool_input(&png)
                .with("direction", "vertical")
                .with("output", path_text(&dir.path().join("v.png"))),
        )
        .unwrap();
        let reds: Vec<u8> = load_rgba(&dir.path().join("v.png"))
            .pixels()
            .map(|pixel| pixel[0])
            .collect();
        assert_eq!(reds, vec![3, 4, 1, 2]);

        run(
            &Flip,
            tool_input(&png)
                .with("direction", "both")
                .with("output", path_text(&dir.path().join("b.png"))),
        )
        .unwrap();
        let reds: Vec<u8> = load_rgba(&dir.path().join("b.png"))
            .pixels()
            .map(|pixel| pixel[0])
            .collect();
        assert_eq!(reds, vec![4, 3, 2, 1]);

        assert!(matches!(
            run(&Flip, tool_input(&png).with("direction", "diagonal")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Flip, tool_input(&dir.path().join("no.png"))),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn marca_de_agua_con_color_posicion_y_opacidad() {
        let dir = temp_dir("watermark");
        let png = dir.path().join("foto.png");
        solid_png(&png, 160, 100, [255, 255, 255, 255]);

        let result = run(
            &Watermark,
            tool_input(&png)
                .with("text", "DUX")
                .with("position", "bottom_right")
                .with("size", "28")
                .with("opacity", "100")
                .with("color", "#FF0000"),
        )
        .unwrap();
        let out = dir.path().join("foto-marca.png");
        assert_eq!(result.files, vec![out.clone()]);
        let marked = load_rgba(&out);
        assert_eq!((marked.width(), marked.height()), (160, 100));
        let mut red_pixels = 0;
        for (x, y, pixel) in marked.enumerate_pixels() {
            if x >= 80 && y >= 50 && pixel[0] > 200 && pixel[1] < 90 && pixel[2] < 90 {
                red_pixels += 1;
            }
        }
        assert!(red_pixels > 20, "píxeles rojos en la esquina: {red_pixels}");
        assert_eq!(marked.get_pixel(2, 2).0, [255, 255, 255, 255]);

        // Opacidad 0: la imagen queda igual.
        run(
            &Watermark,
            tool_input(&png)
                .with("text", "DUX")
                .with("opacity", "0")
                .with("output", path_text(&dir.path().join("invisible.png"))),
        )
        .unwrap();
        let invisible = load_rgba(&dir.path().join("invisible.png"));
        assert!(
            invisible
                .pixels()
                .all(|pixel| pixel.0 == [255, 255, 255, 255])
        );

        // Posición superior izquierda: aparecen píxeles pintados arriba a la izquierda.
        run(
            &Watermark,
            tool_input(&png)
                .with("text", "DUX")
                .with("position", "top_left")
                .with("size", "20")
                .with("opacity", "100")
                .with("color", "#0000FF")
                .with("output", path_text(&dir.path().join("arriba.png"))),
        )
        .unwrap();
        let top_left = load_rgba(&dir.path().join("arriba.png"));
        let painted = top_left
            .enumerate_pixels()
            .filter(|(x, y, pixel)| *x < 80 && *y < 50 && pixel[2] > 200 && pixel[0] < 90)
            .count();
        assert!(
            painted > 10,
            "píxeles azules arriba a la izquierda: {painted}"
        );

        for input in [
            tool_input(&png).with("position", "bottom_right"),
            tool_input(&png).with("text", "   "),
            tool_input(&png)
                .with("text", "DUX")
                .with("position", "esquina"),
            tool_input(&png).with("text", "DUX").with("opacity", "120"),
            tool_input(&png).with("text", "DUX").with("color", "rojo"),
            tool_input(&png).with("text", "DUX").with("size", "0"),
        ] {
            assert!(
                matches!(run(&Watermark, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
        assert!(matches!(
            run(
                &Watermark,
                tool_input(&dir.path().join("no.png")).with("text", "DUX")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn eliminar_fondo_por_color_detectado() {
        let dir = temp_dir("bg");
        let png = dir.path().join("foto.png");
        let (width, height) = (40u32, 40u32);
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let inside = (12..28).contains(&x) && (12..28).contains(&y);
                if inside {
                    pixels.push([220, 30, 30, 255]);
                } else {
                    pixels.push([255, 255, 255, 255]);
                }
            }
        }
        rgba_png(&png, width, height, &pixels);

        let result = run(
            &RemoveBackground,
            tool_input(&png)
                .with("tolerance", "10")
                .with("feather", "false"),
        )
        .unwrap();
        let out = dir.path().join("foto-sin-fondo.png");
        assert_eq!(result.files, vec![out.clone()]);
        let image = load_rgba(&out);
        assert_eq!(image.get_pixel(0, 0).0, [255, 255, 255, 0]);
        assert_eq!(image.get_pixel(39, 39).0[3], 0);
        assert_eq!(image.get_pixel(20, 20).0, [220, 30, 30, 255]);
        let text = result.text.unwrap();
        assert!(text.contains("#FFFFFF"), "texto: {text}");
        assert!(text.contains(&t("tools.image.remove_background.out.background")));
    }

    #[test]
    fn eliminar_fondo_con_color_elegido_y_suavizado() {
        let dir = temp_dir("bg-extra");
        let png = dir.path().join("fondo.png");
        let (width, height) = (20u32, 20u32);
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let pixel = if (x, y) == (10, 10) {
                    // Gris claro dentro del cuadrado verde para probar el suavizado.
                    [240, 240, 240, 255]
                } else if (8..12).contains(&x) && (8..12).contains(&y) {
                    [0, 200, 0, 255]
                } else {
                    [32, 64, 96, 255]
                };
                pixels.push(pixel);
            }
        }
        rgba_png(&png, width, height, &pixels);

        // Color explícito y sin suavizado: 240,240,240 está a distancia 25.98 de blanco
        // (tolerancia 10 = umbral 44.17), así que se vuelve transparente.
        let result = run(
            &RemoveBackground,
            tool_input(&png)
                .with("color", "#FFFFFF")
                .with("tolerance", "10")
                .with("feather", "false"),
        )
        .unwrap();
        let out = dir.path().join("fondo-sin-fondo.png");
        assert_eq!(result.files, vec![out.clone()]);
        let image = load_rgba(&out);
        assert_eq!(image.get_pixel(10, 10).0[3], 0);
        // El fondo #204060 no se toca (distancia 239 > umbral).
        assert_eq!(image.get_pixel(0, 0).0, [32, 64, 96, 255]);
        assert!(result.text.unwrap().contains("#FFFFFF"));

        // Con suavizado el mismo píxel conserva alfa parcial.
        run(
            &RemoveBackground,
            tool_input(&png)
                .with("color", "#FFFFFF")
                .with("tolerance", "10")
                .with("feather", "true")
                .with("output", path_text(&dir.path().join("suave.png"))),
        )
        .unwrap();
        let soft = load_rgba(&dir.path().join("suave.png")).get_pixel(10, 10).0[3];
        assert!(soft > 0 && soft < 255, "alfa suavizado: {soft}");

        // Detección automática con fondo ligeramente teñido en el borde.
        let teñida = dir.path().join("tenida.png");
        let mut pixels = Vec::new();
        for y in 0..12u32 {
            for x in 0..12u32 {
                if (4..8).contains(&x) && (4..8).contains(&y) {
                    pixels.push([200, 20, 20, 255]);
                } else {
                    let tint = if (x + y) % 2 == 0 { 250 } else { 246 };
                    pixels.push([tint, tint, tint, 255]);
                }
            }
        }
        rgba_png(&teñida, 12, 12, &pixels);
        let auto = run(
            &RemoveBackground,
            tool_input(&teñida)
                .with("tolerance", "10")
                .with("feather", "false"),
        )
        .unwrap();
        let image = load_rgba(&auto.files[0]);
        assert_eq!(image.get_pixel(0, 0).0[3], 0);
        assert_eq!(image.get_pixel(5, 5).0, [200, 20, 20, 255]);

        for input in [
            tool_input(&png).with("tolerance", "101"),
            tool_input(&png).with("tolerance", "-1"),
            tool_input(&png).with("color", "verde"),
            tool_input(&png).with("output", path_text(&dir.path().join("salida.jpg"))),
            tool_input(&dir.path().join("no-existe.png")),
        ] {
            assert!(
                matches!(run(&RemoveBackground, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }

        // Gradiente PNG válido como entrada para comprobar el formato de salida forzado.
        let grad = dir.path().join("grad.png");
        gradient_png(&grad, 8, 8);
        let salida = run(
            &RemoveBackground,
            tool_input(&grad)
                .with("tolerance", "0")
                .with("output", path_text(&dir.path().join("forzado"))),
        )
        .unwrap();
        assert_eq!(salida.files, vec![dir.path().join("forzado.png")]);
        assert!(fs::metadata(&salida.files[0]).is_ok());
    }
}
