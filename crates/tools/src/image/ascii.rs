//! Conversor de imágenes a arte ASCII (con opción de color ANSI).

use std::fmt::Write as _;

use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use image::imageops::FilterType;

use super::{FILTER_IMAGES, descriptor, load_image_file, optional_integer, required_path};

/// Caracteres ordenados de oscuro a claro (10 niveles).
const DETAILED_CHARSET: &[u8] = b"@%#*+=-:. ";
/// Caracteres ordenados de oscuro a claro (5 niveles).
const COMPACT_CHARSET: &[u8] = b"#+-. ";

const CHARSETS: &[Choice] = &[
    Choice {
        value: "detailed",
        label_key: "tools.image.to_ascii.opt.detailed",
    },
    Choice {
        value: "compact",
        label_key: "tools.image.to_ascii.opt.compact",
    },
];

/// Máximo de filas generadas para imágenes extremadamente altas.
const MAX_ROWS: u32 = 2000;

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(ToAscii)]
}

struct ToAscii;

impl Tool for ToAscii {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.to_ascii", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.to_ascii.field.file",
                )
                .required(),
                ToolField::new(
                    "width",
                    FieldKind::Integer,
                    "tools.image.to_ascii.field.width",
                )
                .default_value("80")
                .hint("tools.image.to_ascii.field.width.hint"),
                ToolField::new(
                    "charset",
                    FieldKind::Choice(CHARSETS),
                    "tools.image.to_ascii.field.charset",
                )
                .default_value("detailed"),
                ToolField::new(
                    "invert",
                    FieldKind::Bool,
                    "tools.image.to_ascii.field.invert",
                )
                .default_value("false")
                .hint("tools.image.to_ascii.field.invert.hint"),
                ToolField::new("color", FieldKind::Bool, "tools.image.to_ascii.field.color")
                    .default_value("false")
                    .hint("tools.image.to_ascii.field.color.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, _) = load_image_file(&source)?;
        let columns = optional_integer(
            input,
            "width",
            80,
            20,
            300,
            "el ancho de columnas debe estar entre 20 y 300",
        )? as u32;
        let charset = match input.choice("charset").unwrap_or("detailed") {
            "detailed" => DETAILED_CHARSET,
            "compact" => COMPACT_CHARSET,
            other => {
                return Err(ToolError::invalid(format!(
                    "juego de caracteres no válido: {other} (usa detailed o compact)"
                )));
            }
        };
        let invert = input.bool("invert");
        let color = input.bool("color");
        let art = to_ascii(&image.to_rgba8(), columns, charset, invert, color);
        Ok(ToolOutput::text(&art))
    }
}

/// Genera el arte ASCII ajustando la proporción 2:1 de los caracteres.
pub(crate) fn to_ascii(
    image: &image::RgbaImage,
    columns: u32,
    charset: &[u8],
    invert: bool,
    color: bool,
) -> String {
    let source_width = image.width().max(1);
    let source_height = image.height().max(1);
    let rows = ((f64::from(columns) * f64::from(source_height) / f64::from(source_width)) * 0.5)
        .round()
        .clamp(1.0, f64::from(MAX_ROWS)) as u32;
    let resized = super::resize_rgba(image, columns, rows, FilterType::Triangle);
    let last_index = (charset.len() - 1) as f32;
    let mut lines = Vec::with_capacity(rows as usize);
    for y in 0..rows {
        let mut line = String::new();
        for x in 0..columns {
            let pixel = resized.get_pixel(x, y);
            let mut luminance = 0.299 * f32::from(pixel[0])
                + 0.587 * f32::from(pixel[1])
                + 0.114 * f32::from(pixel[2]);
            if invert {
                luminance = 255.0 - luminance;
            }
            let index = ((luminance / 255.0) * last_index)
                .round()
                .clamp(0.0, last_index) as usize;
            let ch = charset[index] as char;
            if color {
                let _ = write!(
                    line,
                    "\x1b[38;2;{};{};{}m{ch}",
                    pixel[0], pixel[1], pixel[2]
                );
            } else {
                line.push(ch);
            }
        }
        if color {
            line.push_str("\x1b[0m");
        }
        lines.push(line);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::test_util::{path_text, rgba_png, run, solid_png, temp_dir};

    #[test]
    fn ascii_blanco_y_negro_respeta_proporcion_e_inversion() {
        let dir = temp_dir("ascii");
        let png = dir.path().join("mitades.png");
        let mut pixels = Vec::new();
        for _y in 0..40u32 {
            for x in 0..40u32 {
                if x < 20 {
                    pixels.push([0, 0, 0, 255]);
                } else {
                    pixels.push([255, 255, 255, 255]);
                }
            }
        }
        rgba_png(&png, 40, 40, &pixels);
        let out = run(
            &ToAscii,
            ToolInput::new()
                .with("file", path_text(&png))
                .with("width", "40")
                .with("invert", "false")
                .with("color", "false"),
        )
        .unwrap()
        .text
        .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        // 40 columnas y proporción 2:1 sobre una imagen cuadrada -> 20 filas.
        assert_eq!(lines.len(), 20);
        for line in &lines {
            assert_eq!(line.chars().count(), 40);
            assert!(line.starts_with('@'), "inicio: {line}");
            assert!(line.ends_with(' '), "fin: {line}");
        }

        let inverted = run(
            &ToAscii,
            ToolInput::new()
                .with("file", path_text(&png))
                .with("width", "40")
                .with("invert", "true")
                .with("color", "false"),
        )
        .unwrap()
        .text
        .unwrap();
        for line in inverted.lines() {
            assert!(line.starts_with(' '), "inicio invertido: {line}");
            assert!(line.ends_with('@'), "fin invertido: {line}");
        }

        let compact = run(
            &ToAscii,
            ToolInput::new()
                .with("file", path_text(&png))
                .with("width", "40")
                .with("charset", "compact")
                .with("invert", "false")
                .with("color", "false"),
        )
        .unwrap()
        .text
        .unwrap();
        for line in compact.lines() {
            assert!(line.starts_with('#'));
            assert!(line.ends_with(' '));
        }
    }

    #[test]
    fn ascii_con_color_ansi_y_errores() {
        let dir = temp_dir("ascii-color");
        let red = dir.path().join("rojo.png");
        solid_png(&red, 20, 20, [255, 0, 0, 255]);
        let out = run(
            &ToAscii,
            ToolInput::new()
                .with("file", path_text(&red))
                .with("width", "20")
                .with("color", "true"),
        )
        .unwrap()
        .text
        .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 10);
        for line in &lines {
            assert!(line.starts_with("\x1b[38;2;255;0;0m"), "línea: {line:?}");
            assert!(line.ends_with("\x1b[0m"));
        }
        assert!(
            !out.contains("\x1b[38;2;255;0;0m "),
            "todos los píxeles son rojos"
        );

        // Ancho por defecto (80 columnas): un cuadrado de 20x20 da 40 filas.
        let default = run(&ToAscii, ToolInput::new().with("file", path_text(&red)))
            .unwrap()
            .text
            .unwrap();
        assert_eq!(default.lines().count(), 40);
        assert_eq!(default.lines().next().unwrap().chars().count(), 80);

        for input in [
            ToolInput::new()
                .with("file", path_text(&red))
                .with("width", "10"),
            ToolInput::new()
                .with("file", path_text(&red))
                .with("width", "301"),
            ToolInput::new()
                .with("file", path_text(&red))
                .with("width", "ochenta"),
            ToolInput::new()
                .with("file", path_text(&red))
                .with("charset", "bloques"),
            ToolInput::new().with("file", path_text(&dir.path().join("no.png"))),
        ] {
            assert!(
                matches!(run(&ToAscii, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
        let fake = dir.path().join("falso.png");
        std::fs::write(&fake, b"texto").unwrap();
        assert!(matches!(
            run(&ToAscii, ToolInput::new().with("file", path_text(&fake))),
            Err(ToolError::Invalid(_))
        ));
    }
}
