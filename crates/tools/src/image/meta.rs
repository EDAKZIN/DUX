//! Metadatos y análisis de color: selector de píxel, paletas, EXIF y limpieza.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Cursor};
use std::path::Path;

use auto_palette::{Algorithm, ImageData, Palette as AutoPalette};
use dux_contracts::result::{
    ColorView, KeyValueGroup, KeyValueRow, KeyValuesView, PaletteColor, PaletteView, ResultView,
};
use dux_contracts::tool::{
    FieldKind, RunMode, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;
use image::RgbaImage;
use img_parts::jpeg::{Jpeg, markers};
use img_parts::png::Png;
use img_parts::riff::RiffContent;
use img_parts::webp::{CHUNK_ICCP, CHUNK_VP8X, CHUNK_XMP, WebP};
use img_parts::{Bytes, ImageEXIF, ImageICC};

use super::{
    FILTER_IMAGES, ImgFormat, REENCODE_QUALITY, decode_image, descriptor, detect_format,
    dimensions_from_bytes, dimensions_text, encode_image, load_image_file, output_format,
    read_input_bytes, required_integer, required_path, resolve_output_suffixed, rgb_hex,
    write_output,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(PickColor),
        Box::new(Palette),
        Box::new(ExifView),
        Box::new(StripMetadata),
    ]
}

// ---------------------------------------------------------------------------
// Selector de color desde imagen
// ---------------------------------------------------------------------------

struct PickColor;

impl Tool for PickColor {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!(
            "image.pick_color",
            || {
                vec![
                    ToolField::new(
                        "file",
                        FieldKind::File(FILTER_IMAGES),
                        "tools.image.pick_color.field.file",
                    )
                    .required(),
                    ToolField::new("x", FieldKind::Integer, "tools.image.pick_color.field.x")
                        .required()
                        .placeholder("tools.image.pick_color.field.x.placeholder")
                        .hint("tools.image.pick_color.field.x.hint"),
                    ToolField::new("y", FieldKind::Integer, "tools.image.pick_color.field.y")
                        .required()
                        .placeholder("tools.image.pick_color.field.y.placeholder")
                        .hint("tools.image.pick_color.field.y.hint"),
                ]
            },
            RunMode::Instant
        )
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, _) = load_image_file(&source)?;
        let x = required_integer(input, "x", "indica la coordenada X")?;
        let y = required_integer(input, "y", "indica la coordenada Y")?;
        let width = i64::from(image.width());
        let height = i64::from(image.height());
        if x < 0 || y < 0 || x >= width || y >= height {
            return Err(ToolError::invalid(format!(
                "las coordenadas ({x}, {y}) están fuera de la imagen de {width}x{height} píxeles"
            )));
        }
        let rgba = image.to_rgba8();
        let pixel = rgba.get_pixel(x as u32, y as u32).0;
        let color = [pixel[0], pixel[1], pixel[2]];
        let hex = rgb_hex(color);
        let rgb = format!("rgb({}, {}, {})", pixel[0], pixel[1], pixel[2]);
        let text = format!(
            "{}: {hex}\n{}: {rgb}",
            t("tools.image.pick_color.out.hex"),
            t("tools.image.pick_color.out.rgb"),
        );
        let view = ResultView::Color(ColorView {
            red: pixel[0],
            green: pixel[1],
            blue: pixel[2],
            hex,
            rgb,
            hsl: Some(hsl_text(color)),
            extra: vec![
                KeyValueRow::new(
                    t("tools.image.pick_color.out.position"),
                    format!("({x}, {y})"),
                )
                .mono(),
            ],
        });
        Ok(ToolOutput::text(&text).with_view(view))
    }
}

/// Convierte RGB (0..255) a HSL: tono en grados [0, 360), saturación y luminosidad en %.
fn rgb_to_hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let red = f64::from(rgb[0]) / 255.0;
    let green = f64::from(rgb[1]) / 255.0;
    let blue = f64::from(rgb[2]) / 255.0;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta.abs() < f64::EPSILON {
        return (0.0, 0.0, lightness * 100.0);
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == red {
        60.0 * (((green - blue) / delta).rem_euclid(6.0))
    } else if max == green {
        60.0 * ((blue - red) / delta + 2.0)
    } else {
        60.0 * ((red - green) / delta + 4.0)
    };
    (hue.rem_euclid(360.0), saturation * 100.0, lightness * 100.0)
}

/// HSL en el mismo formato que el conversor de color: `hsl(h, s%, l%)`.
fn hsl_text(rgb: [u8; 3]) -> String {
    let (hue, saturation, lightness) = rgb_to_hsl(rgb);
    format!(
        "hsl({}, {}%, {}%)",
        hue.round() as i64 % 360,
        saturation.round() as i64,
        lightness.round() as i64,
    )
}

// ---------------------------------------------------------------------------
// Extractor de paletas (auto-palette)
// ---------------------------------------------------------------------------

struct Palette;

impl Tool for Palette {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!(
            "image.palette",
            || {
                vec![
                    ToolField::new(
                        "file",
                        FieldKind::File(FILTER_IMAGES),
                        "tools.image.palette.field.file",
                    )
                    .required(),
                    ToolField::new(
                        "colors",
                        FieldKind::Integer,
                        "tools.image.palette.field.colors",
                    )
                    .default_value("8")
                    .hint("tools.image.palette.field.colors.hint"),
                ]
            },
            RunMode::Instant
        )
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, _) = load_image_file(&source)?;
        let colors = super::optional_integer(
            input,
            "colors",
            8,
            2,
            32,
            "el número de colores debe estar entre 2 y 32",
        )? as usize;
        let palette = extract_palette(&image.to_rgba8(), colors);
        let text = palette
            .iter()
            .map(|(color, percent)| format!("{} {percent:.1}%", rgb_hex(*color)))
            .collect::<Vec<_>>()
            .join("\n");
        let title = source
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let view = ResultView::Palette(PaletteView {
            title,
            colors: palette
                .iter()
                .map(|(color, percent)| PaletteColor {
                    hex: rgb_hex(*color),
                    rgb: *color,
                    percent: *percent as f32,
                })
                .collect(),
        });
        Ok(ToolOutput::text(&text).with_view(view))
    }
}

/// Extrae hasta `max_colors` colores dominantes con K-means de `auto-palette` y devuelve
/// cada color con su porcentaje normalizado sobre los colores mostrados.
pub(crate) fn extract_palette(image: &RgbaImage, max_colors: usize) -> Vec<([u8; 3], f64)> {
    let Ok(data) = ImageData::new(image.width(), image.height(), image.as_raw()) else {
        return Vec::new();
    };
    let palette: AutoPalette<f64> = match AutoPalette::builder()
        .algorithm(Algorithm::KMeans)
        .max_swatches(max_colors)
        .build(&data)
    {
        Ok(palette) => palette,
        Err(_) => return Vec::new(),
    };
    // Se fusionan swatches con el mismo HEX y se acumula su proporción.
    let mut merged: BTreeMap<String, (f64, [u8; 3])> = BTreeMap::new();
    for swatch in palette.swatches() {
        let rgb = swatch.color().to_rgb();
        let color = [rgb.r, rgb.g, rgb.b];
        let entry = merged.entry(rgb_hex(color)).or_insert((0.0, color));
        entry.0 += swatch.ratio();
    }
    let total: f64 = merged.values().map(|(ratio, _)| *ratio).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut palette: Vec<(String, f64, [u8; 3])> = merged
        .into_iter()
        .map(|(hex, (ratio, color))| (hex, ratio, color))
        .collect();
    palette.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });
    palette
        .into_iter()
        .map(|(_, ratio, color)| (color, ratio * 100.0 / total))
        .collect()
}

// ---------------------------------------------------------------------------
// Visor de metadatos EXIF
// ---------------------------------------------------------------------------

struct ExifView;

impl Tool for ExifView {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!(
            "image.exif_view",
            || {
                vec![
                    ToolField::new(
                        "file",
                        FieldKind::File(FILTER_IMAGES),
                        "tools.image.exif_view.field.file",
                    )
                    .required(),
                ]
            },
            RunMode::Instant
        )
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let bytes = read_input_bytes(&source)?;
        let format = detect_format(&bytes, &source)?;
        let reader = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|error| {
                ToolError::invalid(format!("no se pudo leer '{}': {error}", source.display()))
            })?;
        let (width, height) = reader.into_dimensions().map_err(|error| {
            ToolError::invalid(format!(
                "'{}' no es una imagen compatible: {error}",
                source.display()
            ))
        })?;
        let dimensions = dimensions_text(width, height);
        let mut lines = vec![
            format!(
                "{}: {}",
                t("tools.image.exif_view.out.format"),
                format.name()
            ),
            format!(
                "{}: {dimensions}",
                t("tools.image.exif_view.out.dimensions")
            ),
        ];

        let exif = {
            let file = fs::File::open(&source).map_err(|error| {
                ToolError::invalid(format!("no se puede leer '{}': {error}", source.display()))
            })?;
            let mut reader = BufReader::new(file);
            exif::Reader::new().read_from_container(&mut reader).ok()
        };
        let mut fields: Vec<String> = Vec::new();
        let mut exif_rows: Vec<KeyValueRow> = Vec::new();
        if let Some(exif) = exif.as_ref() {
            for field in exif
                .fields()
                .filter(|field| field.ifd_num == exif::In::PRIMARY)
            {
                let mut value = field.display_value().with_unit(exif).to_string();
                if value.chars().count() > 200 {
                    value = value.chars().take(200).collect::<String>() + "…";
                }
                exif_rows.push(KeyValueRow::new(field.tag.to_string(), value.clone()).mono());
                fields.push(format!("{}: {value}", field.tag));
            }
        }
        if fields.is_empty() {
            lines.push(t("tools.image.exif_view.out.no_exif"));
        } else {
            lines.push(format!("{}:", t("tools.image.exif_view.out.exif")));
            lines.extend(fields);
        }
        let mut groups = vec![KeyValueGroup {
            title: String::new(),
            rows: vec![
                KeyValueRow::new(t("tools.image.exif_view.out.format"), format.name()).mono(),
                KeyValueRow::new(t("tools.image.exif_view.out.dimensions"), dimensions).mono(),
            ],
        }];
        if exif_rows.is_empty() {
            groups.push(KeyValueGroup {
                title: t("tools.image.exif_view.out.exif"),
                rows: vec![KeyValueRow::new(
                    t("tools.image.exif_view.out.no_exif"),
                    "—",
                )],
            });
        } else {
            groups.push(KeyValueGroup {
                title: t("tools.image.exif_view.out.exif"),
                rows: exif_rows,
            });
        }
        let view = ResultView::KeyValues(KeyValuesView { groups });
        Ok(ToolOutput::text(&lines.join("\n")).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Eliminador de metadatos
// ---------------------------------------------------------------------------

struct StripMetadata;

impl Tool for StripMetadata {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.strip_metadata", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.strip_metadata.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.strip_metadata.field.output",
                )
                .hint("tools.image.strip_metadata.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let original = read_input_bytes(&source)?;
        let input_format = detect_format(&original, &source)?;
        let target_format = output_format(input_format, input.text("output"));
        let stripped = if target_format == input_format {
            strip_lossless(&original, input_format, &source)?
        } else {
            let image = decode_image(&original, &source)?;
            encode_image(&image, target_format, REENCODE_QUALITY)?
        };
        let output = resolve_output_suffixed(
            &source,
            input.text("output"),
            target_format.extension(),
            "-sin-metadatos",
        )?;
        write_output(&output, &stripped)?;
        let before = original.len() as u64;
        let after = stripped.len() as u64;
        let percent = if before == 0 {
            0.0
        } else {
            (before as f64 - after as f64) * 100.0 / before as f64
        };
        let mut rows = vec![
            KeyValueRow::new(t("tools.image.exif_view.out.format"), target_format.name()).mono(),
        ];
        if let Some((width, height)) = dimensions_from_bytes(&stripped) {
            rows.push(
                KeyValueRow::new(
                    t("tools.image.exif_view.out.dimensions"),
                    dimensions_text(width, height),
                )
                .mono(),
            );
        }
        rows.push(KeyValueRow::new(
            t("tools.image.compress.out.before"),
            human_bytes(before),
        ));
        rows.push(KeyValueRow::new(
            t("tools.image.compress.out.after"),
            human_bytes(after),
        ));
        rows.push(
            KeyValueRow::new(
                t("tools.image.compress.out.saved"),
                format!("{percent:.1} %"),
            )
            .mono(),
        );
        let view = ResultView::KeyValues(KeyValuesView {
            groups: vec![KeyValueGroup {
                title: String::new(),
                rows,
            }],
        });
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

/// Quita EXIF, ICC y XMP sin recomprimir en JPEG, PNG y WebP.
fn strip_lossless(bytes: &[u8], format: ImgFormat, source: &Path) -> Result<Vec<u8>, ToolError> {
    match format {
        ImgFormat::Jpeg => {
            let mut jpeg = Jpeg::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|error| {
                ToolError::invalid(format!(
                    "'{}' no es un JPEG válido: {error}",
                    source.display()
                ))
            })?;
            jpeg.set_exif(None);
            jpeg.set_icc_profile(None);
            // APP1 restantes (XMP y XMP extendido), IPTC (APP13) y comentarios.
            jpeg.remove_segments_by_marker(markers::APP1);
            jpeg.remove_segments_by_marker(markers::APP13);
            jpeg.remove_segments_by_marker(markers::COM);
            Ok(jpeg.encoder().bytes().to_vec())
        }
        ImgFormat::Png => {
            let mut png = Png::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|error| {
                ToolError::invalid(format!(
                    "'{}' no es un PNG válido: {error}",
                    source.display()
                ))
            })?;
            for kind in [*b"eXIf", *b"iCCP", *b"iTXt", *b"zTXt", *b"tEXt", *b"tIME"] {
                png.remove_chunks_by_type(kind);
            }
            Ok(png.encoder().bytes().to_vec())
        }
        ImgFormat::WebP => {
            let mut webp = WebP::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|error| {
                ToolError::invalid(format!(
                    "'{}' no es un WebP válido: {error}",
                    source.display()
                ))
            })?;
            webp.remove_chunks_by_id(CHUNK_XMP);
            webp.remove_chunks_by_id(CHUNK_ICCP);
            // set_exif(None) quita el chunk EXIF y recalcula los flags de VP8X.
            webp.set_exif(None);
            // El flag XMP (bit 2) no lo recalcula el crate: se limpia a mano.
            if let Some(chunk) = webp
                .chunks_mut()
                .iter_mut()
                .find(|chunk| chunk.id() == CHUNK_VP8X)
                && let RiffContent::Data(data) = chunk.content_mut()
                && !data.is_empty()
            {
                let mut updated = data.to_vec();
                updated[0] &= !0x04;
                *data = Bytes::from(updated);
            }
            Ok(webp.encoder().bytes().to_vec())
        }
        _ => {
            let image = decode_image(bytes, source)?;
            encode_image(&image, format, REENCODE_QUALITY)
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/image_meta_tests.rs"]
mod tests;
