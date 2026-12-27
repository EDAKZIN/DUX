//! Edición: rotar, voltear, marcas de agua y eliminación de fondo por color.

use std::collections::VecDeque;
use std::path::PathBuf;

use ab_glyph::{FontArc, PxScale};
use dux_contracts::result::{KeyValueGroup, KeyValueRow, KeyValuesView, ResultView};
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use image::{DynamicImage, Rgba, RgbaImage};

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
        remove_background(&mut canvas, background, tolerance, feather);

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
        let tolerance_text = if tolerance.fract() == 0.0 {
            format!("{tolerance:.0}")
        } else {
            format!("{tolerance}")
        };
        let view = ResultView::KeyValues(KeyValuesView {
            groups: vec![KeyValueGroup {
                title: String::new(),
                rows: vec![
                    KeyValueRow::new(
                        t("tools.image.remove_background.out.background"),
                        rgb_hex(background),
                    )
                    .mono(),
                    KeyValueRow::new(
                        t("tools.image.remove_background.field.tolerance"),
                        tolerance_text,
                    )
                    .mono(),
                    KeyValueRow::new(
                        t("tools.image.exif_view.out.dimensions"),
                        dimensions_text(image.width(), image.height()),
                    )
                    .mono(),
                    KeyValueRow::new(t("tools.image.exif_view.out.format"), ImgFormat::Png.name())
                        .mono(),
                ],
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

#[cfg(test)]
#[path = "../../tests/unit/image_edit_tests.rs"]
mod tests;
