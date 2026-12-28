//! Edición: rotar, voltear, marcas de agua y eliminación de fondo (IA o por color).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ab_glyph::{FontArc, PxScale};
use dux_contracts::result::{KeyValueGroup, KeyValueRow, KeyValuesView, ResultView};
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use fast_image_resize::{FilterType as ResampleFilter, ResizeAlg, ResizeOptions, Resizer};
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, Rgba, RgbaImage};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use super::{
    FILTER_IMAGES, FILTER_PNG, ImgFormat, REENCODE_QUALITY, dimensions_text, encode_image,
    file_item_note, files_view, load_image_file, optional_number, output_format, parse_hex_color,
    required_path, resolve_output_suffixed, rgb_hex, write_output,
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
        let angle = input.choice("angle").unwrap_or("90");
        let rotated = match angle {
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
        let note = format!(
            "{angle}° · {}",
            dimensions_text(rotated.width(), rotated.height())
        );
        let view = files_view(vec![file_item_note(&output, target_format.name(), &note)]);
        Ok(ToolOutput::files(vec![output]).with_view(view))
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
        let direction = input.choice("direction").unwrap_or("horizontal");
        let flipped = match direction {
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
        let direction_label = FLIP_DIRECTIONS
            .iter()
            .find(|choice| choice.value == direction)
            .map(|choice| t(choice.label_key))
            .unwrap_or_else(|| direction.to_string());
        let note = format!(
            "{direction_label} · {}",
            dimensions_text(flipped.width(), flipped.height())
        );
        let view = files_view(vec![file_item_note(&output, target_format.name(), &note)]);
        Ok(ToolOutput::files(vec![output]).with_view(view))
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
                .default_value("#FFFFFF")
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
        let position = input.choice("position").unwrap_or("bottom_right");
        let (horizontal, vertical) = position_align(position)?;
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
        let position_label = POSITIONS
            .iter()
            .find(|choice| choice.value == position)
            .map(|choice| t(choice.label_key))
            .unwrap_or_else(|| position.to_string());
        let note = format!(
            "{position_label} · {}",
            dimensions_text(image.width(), image.height())
        );
        let view = files_view(vec![file_item_note(&output, target_format.name(), &note)]);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

fn measure_text(font: &FontArc, text: &str, size: f32) -> (f32, f32, f32) {
    let scale = PxScale::from(size);
    let (width, height) = imageproc::drawing::text_size(scale, font, text);
    (size, width as f32, height as f32)
}

// ---------------------------------------------------------------------------
// Eliminar fondo (IA o por color)
// ---------------------------------------------------------------------------

/// Opciones del campo `method`: `auto` segmenta con IA y `color` usa el relleno por color.
const REMOVE_BACKGROUND_METHODS: &[Choice] = &[
    Choice {
        value: "auto",
        label_key: "tools.image.remove_background.opt.auto",
    },
    Choice {
        value: "color",
        label_key: "tools.image.remove_background.opt.color",
    },
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum BgMethod {
    Ai,
    Color,
}

impl BgMethod {
    fn label(self) -> String {
        match self {
            Self::Ai => tr("tools.image.remove_background.opt.auto", "Automático (IA)"),
            Self::Color => tr("tools.image.remove_background.opt.color", "Por color"),
        }
    }
}

/// Traduce con la clave i18n si existe; si aún no está en los catálogos, usa el español.
fn tr(key: &str, fallback: &str) -> String {
    let value = t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

/// Método efectivo: `auto` (IA) por defecto; sin campo `method`, un color manual manda.
fn bg_method(input: &ToolInput) -> Result<BgMethod, ToolError> {
    match input.choice("method") {
        Some("auto") => Ok(BgMethod::Ai),
        Some("color") => Ok(BgMethod::Color),
        None if !input.text("color").trim().is_empty() => Ok(BgMethod::Color),
        None => Ok(BgMethod::Ai),
        Some(other) => Err(ToolError::invalid(format!(
            "método no válido: {other} (usa 'auto' para IA o 'color' para quitar por color)"
        ))),
    }
}

/// Salida PNG del eliminador de fondo, con las mismas reglas que el modo por color.
fn bg_output_path(source: &Path, raw_output: &str) -> Result<PathBuf, ToolError> {
    let raw_output = raw_output.trim();
    if raw_output.is_empty() {
        return resolve_output_suffixed(source, "", "png", "-sin-fondo");
    }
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
    if super::same_existing_file(source, &path) {
        return Err(ToolError::invalid(
            "la salida no puede ser el archivo de entrada",
        ));
    }
    Ok(path)
}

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
                    "method",
                    FieldKind::Choice(REMOVE_BACKGROUND_METHODS),
                    "tools.image.remove_background.field.method",
                )
                .default_value("auto")
                .hint("tools.image.remove_background.hint.method"),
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
        let method = bg_method(input)?;
        let output = bg_output_path(&source, input.text("output"))?;
        let mut canvas = image.to_rgba8();
        let method_label = method.label();
        let mut rows = vec![KeyValueRow::new(
            tr("tools.image.remove_background.out.method", "Método"),
            method_label.clone(),
        )];
        let text = match method {
            BgMethod::Ai => {
                let mask = remove_background_ai(&canvas).map_err(ToolError::failed)?;
                apply_background_mask(&mut canvas, &mask);
                rows.push(
                    KeyValueRow::new(
                        tr("tools.image.remove_background.out.model", "Modelo"),
                        BG_MODEL.name,
                    )
                    .mono(),
                );
                format!("{method_label} · {}", BG_MODEL.name)
            }
            BgMethod::Color => {
                let tolerance = optional_number(
                    input,
                    "tolerance",
                    15.0,
                    0.0,
                    100.0,
                    "la tolerancia debe estar entre 0 y 100",
                )?;
                let color_raw = input.text("color").trim();
                let background = if color_raw.is_empty() {
                    detect_background(&canvas)
                } else {
                    parse_hex_color(color_raw)?
                };
                let feather = input.bool("feather");
                remove_background(&mut canvas, background, tolerance, feather);
                let tolerance_text = if tolerance.fract() == 0.0 {
                    format!("{tolerance:.0}")
                } else {
                    format!("{tolerance}")
                };
                let background_label = tr(
                    "tools.image.remove_background.out.background",
                    "Color de fondo",
                );
                rows.push(KeyValueRow::new(background_label.clone(), rgb_hex(background)).mono());
                rows.push(
                    KeyValueRow::new(
                        t("tools.image.remove_background.field.tolerance"),
                        tolerance_text,
                    )
                    .mono(),
                );
                format!(
                    "{method_label} · {background_label}: {}",
                    rgb_hex(background)
                )
            }
        };
        rows.push(
            KeyValueRow::new(
                t("tools.image.exif_view.out.dimensions"),
                dimensions_text(image.width(), image.height()),
            )
            .mono(),
        );
        rows.push(
            KeyValueRow::new(t("tools.image.exif_view.out.format"), ImgFormat::Png.name()).mono(),
        );
        let bytes = encode_image(&DynamicImage::ImageRgba8(canvas), ImgFormat::Png, 85)?;
        write_output(&output, &bytes)?;
        let view = ResultView::KeyValues(KeyValuesView {
            groups: vec![KeyValueGroup {
                title: String::new(),
                rows,
            }],
        });
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

/// Color de fondo dominante del borde: mediana por canal, robusta a píxeles sueltos del sujeto.
fn detect_background(image: &RgbaImage) -> [u8; 3] {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return [0, 0, 0];
    }
    let raw = image.as_raw();
    let mut samples: Vec<[u8; 3]> = Vec::new();
    let mut add = |x: u32, y: u32| {
        let base = ((y * width + x) as usize) * 4;
        if raw[base + 3] != 0 {
            samples.push([raw[base], raw[base + 1], raw[base + 2]]);
        }
    };
    for x in 0..width {
        add(x, 0);
        if height > 1 {
            add(x, height - 1);
        }
    }
    for y in 1..height.saturating_sub(1) {
        add(0, y);
        if width > 1 {
            add(width - 1, y);
        }
    }
    if samples.is_empty() {
        return [0, 0, 0];
    }
    let median = |channel: usize| -> u8 {
        let mut values: Vec<u8> = samples.iter().map(|sample| sample[channel]).collect();
        values.sort_unstable();
        let middle = values.len() / 2;
        if values.len().is_multiple_of(2) {
            ((u16::from(values[middle - 1]) + u16::from(values[middle])) / 2) as u8
        } else {
            values[middle]
        }
    };
    [median(0), median(1), median(2)]
}

/// Distancia CIELAB aproximada máxima entre dos colores sRGB (tolerancia 100 quita todo).
const MAX_LAB_DISTANCE: f32 = 235.5;
/// Margen extra de deriva de color para fondos con degradado suave (veces el umbral).
const GRADIENT_RANGE_FACTOR: f32 = 2.0;
/// Cambio máximo entre vecinos al expandir por degradado (fracción del umbral).
const GRADIENT_STEP_FACTOR: f32 = 0.10;
/// Radio en píxeles para estimar el color puro del sujeto en el borde.
const MATTE_RADIUS: i32 = 2;

/// Tabla de linealización sRGB (0..255) a intensidad lineal.
fn srgb_linear_lut() -> [f32; 256] {
    let mut lut = [0.0f32; 256];
    for (value, slot) in lut.iter_mut().enumerate() {
        let channel = value as f32 / 255.0;
        *slot = if channel <= 0.040_45 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        };
    }
    lut
}

/// Convierte sRGB (0..255) a CIELAB con iluminante D65.
fn srgb_to_lab(rgb: [u8; 3], linear: &[f32; 256]) -> [f32; 3] {
    let r = linear[usize::from(rgb[0])];
    let g = linear[usize::from(rgb[1])];
    let b = linear[usize::from(rgb[2])];
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    let pivot = |t: f32| -> f32 {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (pivot(x), pivot(y), pivot(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Distancia euclídea entre dos colores CIELAB (ΔE76).
fn lab_distance(left: [f32; 3], right: [f32; 3]) -> f32 {
    let dl = left[0] - right[0];
    let da = left[1] - right[1];
    let db = left[2] - right[2];
    (dl * dl + da * da + db * db).sqrt()
}

/// Marca el fondo conectado a los bordes (1 = fondo). Crece desde el borde hacia dentro
/// aceptando colores cercanos al fondo y, en degradados suaves, pasos pequeños entre vecinos.
fn flood_background(
    image: &RgbaImage,
    labs: &[[f32; 3]],
    background_lab: [f32; 3],
    threshold: f32,
    gradient_cap: f32,
    step_limit: f32,
) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let total = (width as usize) * (height as usize);
    let raw = image.as_raw();
    let mut is_background = vec![0u8; total];
    let mut queue: VecDeque<usize> = VecDeque::new();
    let seed = |index: usize, is_background: &mut Vec<u8>, queue: &mut VecDeque<usize>| {
        if is_background[index] != 0 {
            return;
        }
        let transparent = raw[index * 4 + 3] == 0;
        if transparent || lab_distance(labs[index], background_lab) <= threshold {
            is_background[index] = 1;
            queue.push_back(index);
        }
    };
    let (w, h) = (width as usize, height as usize);
    for x in 0..w {
        seed(x, &mut is_background, &mut queue);
        if h > 1 {
            seed((h - 1) * w + x, &mut is_background, &mut queue);
        }
    }
    for y in 1..h.saturating_sub(1) {
        seed(y * w, &mut is_background, &mut queue);
        if w > 1 {
            seed(y * w + w - 1, &mut is_background, &mut queue);
        }
    }
    while let Some(index) = queue.pop_front() {
        let x = index % w;
        let y = index / w;
        let parent_lab = labs[index];
        let mut neighbors = [usize::MAX; 4];
        let mut count = 0;
        if x > 0 {
            neighbors[count] = index - 1;
            count += 1;
        }
        if x + 1 < w {
            neighbors[count] = index + 1;
            count += 1;
        }
        if y > 0 {
            neighbors[count] = index - w;
            count += 1;
        }
        if y + 1 < h {
            neighbors[count] = index + w;
            count += 1;
        }
        for &neighbor in &neighbors[..count] {
            if is_background[neighbor] != 0 {
                continue;
            }
            let transparent = raw[neighbor * 4 + 3] == 0;
            let global = lab_distance(labs[neighbor], background_lab);
            let accept = transparent
                || global <= threshold
                || (global <= gradient_cap
                    && lab_distance(labs[neighbor], parent_lab) <= step_limit);
            if accept {
                is_background[neighbor] = 1;
                queue.push_back(neighbor);
            }
        }
    }
    is_background
}

/// Media RGB de los píxeles puros del sujeto (fuera de la banda de transición) cerca de (x, y).
fn estimate_core_color(
    raw: &[u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    band: &[u8],
    is_background: &[u8],
) -> Option<[f32; 3]> {
    let (w, h) = (width as i32, height as i32);
    for radius in MATTE_RADIUS..=MATTE_RADIUS + 1 {
        let mut sum = [0.0f32; 3];
        let mut count = 0u32;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let nx = x + dx;
                let ny = y + dy;
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let neighbor = (ny as u32 * width + nx as u32) as usize;
                if is_background[neighbor] != 0 || band[neighbor] != 0 {
                    continue;
                }
                let base = neighbor * 4;
                if raw[base + 3] == 0 {
                    continue;
                }
                sum[0] += f32::from(raw[base]);
                sum[1] += f32::from(raw[base + 1]);
                sum[2] += f32::from(raw[base + 2]);
                count += 1;
            }
        }
        if count > 0 {
            let count = count as f32;
            return Some([sum[0] / count, sum[1] / count, sum[2] / count]);
        }
    }
    None
}

/// Suaviza el borde del sujeto: estima la cobertura alfa de los píxeles de transición
/// proyectando su color sobre la recta fondo→sujeto y quita el tinte del fondo (despill).
fn soften_background_edges(image: &mut RgbaImage, background: [u8; 3], is_background: &[u8]) {
    let (width, height) = image.dimensions();
    let (w, h) = (width as i32, height as i32);
    let total = (width as usize) * (height as usize);
    let raw = image.as_raw();

    // Banda de transición: píxeles del sujeto a 1 px del fondo.
    let mut band = vec![0u8; total];
    for y in 0..h {
        for x in 0..w {
            let index = (y as u32 * width + x as u32) as usize;
            if is_background[index] != 0 || raw[index * 4 + 3] == 0 {
                continue;
            }
            let mut touches = false;
            'scan: for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x + dx;
                    let ny = y + dy;
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let neighbor = (ny as u32 * width + nx as u32) as usize;
                    if is_background[neighbor] != 0 {
                        touches = true;
                        break 'scan;
                    }
                }
            }
            if touches {
                band[index] = 1;
            }
        }
    }
    // Se dilata una vez para abarcar transiciones de hasta 2 px.
    let mut dilated = band.clone();
    for y in 0..h {
        for x in 0..w {
            let index = (y as u32 * width + x as u32) as usize;
            if band[index] == 0 {
                continue;
            }
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let nx = x + dx;
                    let ny = y + dy;
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    dilated[(ny as u32 * width + nx as u32) as usize] = 1;
                }
            }
        }
    }
    let band = dilated;

    let bg = [
        f32::from(background[0]),
        f32::from(background[1]),
        f32::from(background[2]),
    ];
    let mut updates: Vec<(usize, [u8; 4])> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let index = (y as u32 * width + x as u32) as usize;
            if band[index] == 0 || is_background[index] != 0 {
                continue;
            }
            let base = index * 4;
            let source = [raw[base], raw[base + 1], raw[base + 2], raw[base + 3]];
            if source[3] == 0 {
                continue;
            }
            let Some(foreground) =
                estimate_core_color(raw, width, height, x, y, &band, is_background)
            else {
                continue;
            };
            let delta = [
                foreground[0] - bg[0],
                foreground[1] - bg[1],
                foreground[2] - bg[2],
            ];
            let length_sq = delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2];
            if length_sq < 4.0 {
                continue;
            }
            let offset = [
                f32::from(source[0]) - bg[0],
                f32::from(source[1]) - bg[1],
                f32::from(source[2]) - bg[2],
            ];
            let coverage =
                (offset[0] * delta[0] + offset[1] * delta[1] + offset[2] * delta[2]) / length_sq;
            let residual = [
                offset[0] - coverage * delta[0],
                offset[1] - coverage * delta[1],
                offset[2] - coverage * delta[2],
            ];
            let residual_len =
                (residual[0] * residual[0] + residual[1] * residual[1] + residual[2] * residual[2])
                    .sqrt();
            // Solo es mezcla con el fondo si el color cae sobre la recta fondo-sujeto.
            if residual_len > 0.25 * length_sq.sqrt() + 8.0 {
                continue;
            }
            if coverage <= 0.05 {
                updates.push((index, [source[0], source[1], source[2], 0]));
                continue;
            }
            if coverage >= 0.985 {
                continue;
            }
            // Despill: se descuenta la parte de fondo y se recupera el color puro del sujeto.
            let clean = |channel: usize| -> u8 {
                (bg[channel] + offset[channel] / coverage)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            let alpha = (coverage * f32::from(source[3])).round().clamp(0.0, 255.0) as u8;
            updates.push((index, [clean(0), clean(1), clean(2), alpha]));
        }
    }
    let raw_mut = image.as_mut();
    for (index, pixel) in updates {
        raw_mut[index * 4..index * 4 + 4].copy_from_slice(&pixel);
    }
}

/// Quita el fondo conectado a los bordes y, si `feather`, suaviza el contorno.
fn remove_background(image: &mut RgbaImage, background: [u8; 3], tolerance: f64, feather: bool) {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return;
    }
    let linear = srgb_linear_lut();
    let background_lab = srgb_to_lab(background, &linear);
    let threshold = (tolerance / 100.0 * f64::from(MAX_LAB_DISTANCE)) as f32;
    let gradient_cap = (threshold * GRADIENT_RANGE_FACTOR).min(MAX_LAB_DISTANCE);
    let step_limit = (threshold * GRADIENT_STEP_FACTOR).max(1.5);
    let labs: Vec<[f32; 3]> = image
        .pixels()
        .map(|pixel| srgb_to_lab([pixel[0], pixel[1], pixel[2]], &linear))
        .collect();
    let is_background = flood_background(
        image,
        &labs,
        background_lab,
        threshold,
        gradient_cap,
        step_limit,
    );
    if feather {
        soften_background_edges(image, background, &is_background);
    }
    let raw = image.as_mut();
    for (index, &is_bg) in is_background.iter().enumerate() {
        if is_bg != 0 {
            raw[index * 4 + 3] = 0;
        }
    }
}

// ---------------------------------------------------------------------------
// Eliminar fondo con IA (ONNX Runtime + modelo de segmentación)
// ---------------------------------------------------------------------------

/// Motor de inferencia del proyecto: DLL sidecar cargada dinámicamente.
const BG_RUNTIME_FILE: &str = "onnxruntime.dll";

/// Modelo incluido en `vendor/models` (o `models` junto al ejecutable instalado).
const BG_MODEL: BgModelSpec = BgModelSpec {
    file: "isnet-general-use.onnx",
    name: "isnet-general-use",
    size: 1024,
    mean: [0.5, 0.5, 0.5],
    std: [1.0, 1.0, 1.0],
};

/// Parámetros de preprocesado de un modelo de segmentación (entrada NCHW en RGB).
#[derive(Clone, Copy)]
struct BgModelSpec {
    file: &'static str,
    name: &'static str,
    size: u32,
    mean: [f32; 3],
    std: [f32; 3],
}

struct BgSession {
    session: Mutex<Session>,
    spec: BgModelSpec,
}

static ORT_ENVIRONMENT: OnceLock<Mutex<Option<&'static Environment>>> = OnceLock::new();
static BG_SESSION: OnceLock<Result<BgSession, String>> = OnceLock::new();

/// Inicializa ONNX Runtime una sola vez desde la DLL del proyecto.
fn ort_environment(runtime: &Path) -> Result<&'static Environment, String> {
    let slot = ORT_ENVIRONMENT.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(environment) = *guard {
        return Ok(environment);
    }
    let environment = ort::init_from(runtime)
        .map_err(|error| {
            format!(
                "no se pudo cargar ONNX Runtime ('{}'): {error}",
                runtime.display()
            )
        })?
        .with_name("dux")
        .with_telemetry(false)
        .build()
        .map_err(|error| format!("no se pudo iniciar ONNX Runtime: {error}"))?;
    let environment: &'static Environment = Box::leak(Box::new(environment));
    *guard = Some(environment);
    Ok(environment)
}

/// Carga una sesión ONNX desde rutas explícitas (el motor se reutiliza entre sesiones).
fn load_bg_session(runtime: &Path, model: &Path, spec: BgModelSpec) -> Result<BgSession, String> {
    if !runtime.is_file() {
        return Err(format!(
            "no se encontró el motor ONNX Runtime del proyecto ('{}'); comprueba vendor/bin o la carpeta bin junto al ejecutable",
            runtime.display()
        ));
    }
    if !model.is_file() {
        return Err(format!(
            "no se encontró el modelo de IA '{}' ('{}'); comprueba vendor/models o la carpeta models junto al ejecutable",
            spec.file,
            model.display()
        ));
    }
    let environment = ort_environment(runtime)?;
    let session = Session::builder(environment)
        .map_err(|error| format!("no se pudo configurar ONNX Runtime: {error}"))?
        .commit_from_file(model)
        .map_err(|error| format!("no se pudo cargar el modelo '{}': {error}", model.display()))?;
    Ok(BgSession {
        session: Mutex::new(session),
        spec,
    })
}

/// Carpeta de modelos: hermana de la de sidecars (`vendor/models` o `models` junto al exe).
fn resolve_bg_model(spec: &BgModelSpec) -> Result<PathBuf, String> {
    let directory = dux_core::sidecars::sidecar_dir()
        .and_then(|bin| bin.parent().map(|root| root.join("models")));
    let Some(directory) = directory else {
        return Err(format!(
            "no se encontró la carpeta de modelos de IA del proyecto (falta '{}')",
            spec.file
        ));
    };
    let path = directory.join(spec.file);
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!(
            "no se encontró el modelo de IA '{}' ('{}'); comprueba vendor/models o la carpeta models junto al ejecutable",
            spec.file,
            path.display()
        ))
    }
}

/// Sesión y modelo compartidos: se cargan una vez por proceso y el error también se cachea.
fn ai_session() -> Result<&'static BgSession, String> {
    BG_SESSION
        .get_or_init(|| {
            let runtime = dux_core::sidecars::resolve(BG_RUNTIME_FILE).ok_or_else(|| {
                format!(
                    "no se encontró el motor ONNX Runtime del proyecto ({BG_RUNTIME_FILE}); comprueba vendor/bin o la carpeta bin junto al ejecutable"
                )
            })?;
            let model = resolve_bg_model(&BG_MODEL)?;
            load_bg_session(&runtime, &model, BG_MODEL)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Recorta con IA: devuelve la máscara de opacidad del sujeto con el tamaño de la imagen.
fn remove_background_ai(image: &RgbaImage) -> Result<GrayImage, String> {
    let shared = ai_session()?;
    let mut session = shared
        .session
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    predict_background_mask(&mut session, &shared.spec, image)
}

/// Prepara la entrada (cuadrado `size`, RGB normalizado y en formato NCHW).
fn build_bg_input(image: &RgbaImage, spec: &BgModelSpec) -> Vec<f32> {
    let (width, height) = image.dimensions();
    let size = spec.size;
    let resized = if (width, height) == (size, size) {
        image.clone()
    } else {
        let mut resized = RgbaImage::new(size, size);
        let options =
            ResizeOptions::new().resize_alg(ResizeAlg::Convolution(ResampleFilter::Lanczos3));
        if Resizer::new().resize(image, &mut resized, &options).is_ok() {
            resized
        } else {
            image::imageops::resize(image, size, size, FilterType::Lanczos3)
        }
    };
    // rembg escala por el máximo de la imagen antes de restar media y dividir por desviación.
    let mut max_pixel = 1u8;
    for pixel in resized.pixels() {
        max_pixel = max_pixel.max(pixel[0]).max(pixel[1]).max(pixel[2]);
    }
    let max_pixel = f32::from(max_pixel);
    let side = size as usize;
    let mut input = vec![0.0f32; 3 * side * side];
    for (y, row) in resized.rows().enumerate() {
        for (x, pixel) in row.enumerate() {
            let index = y * side + x;
            for channel in 0..3 {
                let value = f32::from(pixel[channel]) / max_pixel;
                input[channel * side * side + index] =
                    (value - spec.mean[channel]) / spec.std[channel];
            }
        }
    }
    input
}

/// Escala la máscara de vuelta al tamaño original con filtro suave.
fn resize_bg_mask(mask: &GrayImage, width: u32, height: u32) -> GrayImage {
    if mask.dimensions() == (width, height) {
        return mask.clone();
    }
    let mut resized = GrayImage::new(width, height);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(ResampleFilter::Lanczos3));
    if Resizer::new().resize(mask, &mut resized, &options).is_ok() {
        resized
    } else {
        image::imageops::resize(mask, width, height, FilterType::Lanczos3)
    }
}

/// Ejecuta el modelo y devuelve la primera salida como máscara de opacidad (0..255).
fn predict_background_mask(
    session: &mut Session,
    spec: &BgModelSpec,
    image: &RgbaImage,
) -> Result<GrayImage, String> {
    if image.width() == 0 || image.height() == 0 {
        return Err("la imagen no tiene píxeles".to_string());
    }
    let side = spec.size as usize;
    let input = build_bg_input(image, spec);
    let tensor = Tensor::from_array(([1usize, 3, side, side], input))
        .map_err(|error| format!("no se pudo preparar la entrada del modelo: {error}"))?;
    let outputs = session
        .run(ort::inputs![tensor])
        .map_err(|error| format!("falló la inferencia del modelo de IA: {error}"))?;
    // u2net devuelve d0..d6: la primera salida es la máscara final.
    let output = outputs
        .values()
        .next()
        .ok_or_else(|| "el modelo de IA no devolvió ninguna salida".to_string())?;
    let (shape, values) = output
        .try_extract_tensor::<f32>()
        .map_err(|error| format!("la salida del modelo no es válida: {error}"))?;
    let dims: &[i64] = shape;
    if dims.len() < 4 || dims[2] <= 0 || dims[3] <= 0 {
        return Err(format!(
            "la salida del modelo tiene una forma inesperada: {dims:?}"
        ));
    }
    let (mask_height, mask_width) = (dims[2] as usize, dims[3] as usize);
    let count = mask_height * mask_width;
    if values.len() < count {
        return Err(format!(
            "la salida del modelo tiene {} valores y se esperaban al menos {count}",
            values.len()
        ));
    }
    let values = &values[..count];
    let mut minimum = f32::INFINITY;
    let mut maximum = f32::NEG_INFINITY;
    for &value in values {
        minimum = minimum.min(value);
        maximum = maximum.max(value);
    }
    let range = maximum - minimum;
    // Sin sujeto claro (todo por debajo de 0,1) no se estira el ruido, como hace rembg.
    let stretch = minimum < 0.0 || maximum >= 0.1;
    let mut bytes = Vec::with_capacity(count);
    for &value in values {
        let probability = if stretch && range > f32::EPSILON {
            (value - minimum) / range
        } else {
            value
        };
        bytes.push((probability.clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    let mask = GrayImage::from_raw(mask_width as u32, mask_height as u32, bytes)
        .ok_or_else(|| "no se pudo construir la máscara del modelo".to_string())?;
    let (width, height) = image.dimensions();
    Ok(resize_bg_mask(&mask, width, height))
}

/// Multiplica el alfa original por la máscara; el RGB se conserva (PNG con alfa recto).
fn apply_background_mask(image: &mut RgbaImage, mask: &GrayImage) {
    if image.dimensions() != mask.dimensions() {
        return;
    }
    let raw = image.as_mut();
    for (index, alpha) in mask.as_raw().iter().enumerate() {
        let original = u32::from(raw[index * 4 + 3]);
        raw[index * 4 + 3] = ((u32::from(*alpha) * original + 127) / 255) as u8;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/image_edit_tests.rs"]
mod tests;
