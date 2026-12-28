//! Edición: rotar, voltear y marcas de agua.

use std::path::PathBuf;

use ab_glyph::{FontArc, PxScale};
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use image::{DynamicImage, Rgba};

use super::{
    FILTER_IMAGES, REENCODE_QUALITY, dimensions_text, encode_image, file_item_note, files_view,
    load_image_file, optional_number, output_format, parse_hex_color, required_path,
    resolve_output_suffixed, write_output,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(Rotate), Box::new(Flip), Box::new(Watermark)]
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
