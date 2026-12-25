//! Metadatos y análisis de color: selector de píxel, paletas, EXIF y limpieza.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Cursor};
use std::path::Path;

use dux_contracts::tool::{
    FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use image::RgbaImage;
use img_parts::jpeg::{Jpeg, markers};
use img_parts::png::Png;
use img_parts::riff::RiffContent;
use img_parts::webp::{CHUNK_ICCP, CHUNK_VP8X, CHUNK_XMP, WebP};
use img_parts::{Bytes, ImageEXIF, ImageICC};

use super::{
    FILTER_IMAGES, ImgFormat, REENCODE_QUALITY, decode_image, descriptor, detect_format,
    encode_image, load_image_file, output_format, read_input_bytes, required_integer,
    required_path, resolve_output_suffixed, rgb_hex, write_output,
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
        descriptor!("image.pick_color", || {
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
        })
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
        let text = format!(
            "{}: {}\n{}: rgb({}, {}, {})",
            t("tools.image.pick_color.out.hex"),
            rgb_hex([pixel[0], pixel[1], pixel[2]]),
            t("tools.image.pick_color.out.rgb"),
            pixel[0],
            pixel[1],
            pixel[2],
        );
        Ok(ToolOutput::text(&text))
    }
}

// ---------------------------------------------------------------------------
// Extractor de paletas (median-cut)
// ---------------------------------------------------------------------------

struct Palette;

impl Tool for Palette {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.palette", || {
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
        })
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
        Ok(ToolOutput::text(&text))
    }
}

/// Muestrea una imagen si es muy grande para mantener la paleta rápida.
const MAX_PALETTE_SAMPLES: usize = 200_000;

fn sample_rgb(image: &RgbaImage) -> Vec<[u8; 3]> {
    let total = image.pixels().len().max(1);
    let step = total.div_ceil(MAX_PALETTE_SAMPLES).max(1);
    image
        .pixels()
        .step_by(step)
        .map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect()
}

/// Canal con mayor rango y su amplitud; `None` si todos los píxeles son iguales.
fn widest_channel(pixels: &[[u8; 3]]) -> Option<(usize, u8)> {
    let mut min = [u8::MAX; 3];
    let mut max = [0u8; 3];
    for pixel in pixels {
        for channel in 0..3 {
            min[channel] = min[channel].min(pixel[channel]);
            max[channel] = max[channel].max(pixel[channel]);
        }
    }
    let ranges = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let mut best = 0usize;
    for channel in 1..3 {
        if ranges[channel] > ranges[best] {
            best = channel;
        }
    }
    (ranges[best] > 0).then_some((best, ranges[best]))
}

/// Paleta por median-cut: divide el cubo de color por el canal dominante hasta
/// obtener `max_colors` grupos; cada grupo aporta su color medio y su proporción.
pub(crate) fn extract_palette(image: &RgbaImage, max_colors: usize) -> Vec<([u8; 3], f64)> {
    let samples = sample_rgb(image);
    let total = samples.len().max(1);
    let mut buckets: Vec<Vec<[u8; 3]>> = vec![samples];
    while buckets.len() < max_colors {
        let mut best: Option<(usize, u8)> = None;
        for (index, bucket) in buckets.iter().enumerate() {
            if let Some((channel, range)) = widest_channel(bucket)
                && best.is_none_or(|(_, best_range)| range > best_range)
            {
                best = Some((index, channel as u8));
            }
        }
        let Some((index, channel)) = best else {
            break;
        };
        let channel = usize::from(channel);
        let mut bucket = std::mem::take(&mut buckets[index]);
        bucket.sort_by_key(|pixel| pixel[channel]);
        let right = bucket.split_off(bucket.len() / 2);
        buckets[index] = bucket;
        buckets.push(right);
    }
    let mut merged: BTreeMap<String, (u64, [u8; 3])> = BTreeMap::new();
    for bucket in &buckets {
        if bucket.is_empty() {
            continue;
        }
        let mut sum = [0u64; 3];
        for pixel in bucket {
            for channel in 0..3 {
                sum[channel] += u64::from(pixel[channel]);
            }
        }
        let count = bucket.len() as u64;
        let average = [
            ((sum[0] + count / 2) / count) as u8,
            ((sum[1] + count / 2) / count) as u8,
            ((sum[2] + count / 2) / count) as u8,
        ];
        let entry = merged.entry(rgb_hex(average)).or_insert((0, average));
        entry.0 += count;
    }
    let mut palette: Vec<(String, u64, [u8; 3])> = merged
        .into_iter()
        .map(|(hex, (count, color))| (hex, count, color))
        .collect();
    palette.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    palette
        .into_iter()
        .map(|(_, count, color)| (color, count as f64 * 100.0 / total as f64))
        .collect()
}

// ---------------------------------------------------------------------------
// Visor de metadatos EXIF
// ---------------------------------------------------------------------------

struct ExifView;

impl Tool for ExifView {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.exif_view", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.exif_view.field.file",
                )
                .required(),
            ]
        })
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
        let mut lines = vec![
            format!(
                "{}: {}",
                t("tools.image.exif_view.out.format"),
                format.name()
            ),
            format!(
                "{}: {width} x {height}",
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
        let fields: Vec<String> = exif
            .as_ref()
            .map(|exif| {
                exif.fields()
                    .filter(|field| field.ifd_num == exif::In::PRIMARY)
                    .map(|field| {
                        let mut value = field.display_value().with_unit(exif).to_string();
                        if value.chars().count() > 200 {
                            value = value.chars().take(200).collect::<String>() + "…";
                        }
                        format!("{}: {value}", field.tag)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if fields.is_empty() {
            lines.push(t("tools.image.exif_view.out.no_exif"));
        } else {
            lines.push(format!("{}:", t("tools.image.exif_view.out.exif")));
            lines.extend(fields);
        }
        Ok(ToolOutput::text(&lines.join("\n")))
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
        Ok(ToolOutput::files(vec![output]))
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
mod tests {
    use super::*;
    use crate::image::ImgFormat;
    use crate::image::test_util::{
        TempDir, gradient_jpeg, gradient_png, gradient_rgb, path_text, rgba_png, run, save_webp,
    };
    use image::{DynamicImage, GenericImageView};
    use img_parts::png::PngChunk;

    fn tool_input(path: &Path) -> ToolInput {
        ToolInput::new().with("file", path_text(path))
    }

    fn tiff_with_make(make: &str) -> Vec<u8> {
        let mut text = make.as_bytes().to_vec();
        text.push(0);
        let mut data = Vec::new();
        data.extend_from_slice(b"II*\0");
        data.extend_from_slice(&8u32.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&0x010Fu16.to_le_bytes()); // Make
        data.extend_from_slice(&2u16.to_le_bytes()); // ASCII
        data.extend_from_slice(&(text.len() as u32).to_le_bytes());
        data.extend_from_slice(&26u32.to_le_bytes()); // offset de los datos
        data.extend_from_slice(&0u32.to_le_bytes()); // siguiente IFD
        data.extend_from_slice(&text);
        data
    }

    fn jpeg_with_exif(path: &Path, make: &str) {
        gradient_jpeg(path, 24, 16, 80);
        let base = fs::read(path).unwrap();
        let mut jpeg = Jpeg::from_bytes(Bytes::from(base)).unwrap();
        jpeg.set_exif(Some(Bytes::from(tiff_with_make(make))));
        fs::write(path, jpeg.encoder().bytes()).unwrap();
    }

    #[test]
    fn selector_de_color_por_pixel() {
        let dir = TempDir::new("pick");
        let png = dir.join("pixeles.png");
        let pixels = vec![
            [255, 0, 0, 255],
            [0, 128, 255, 255],
            [10, 20, 30, 255],
            [255, 255, 255, 255],
        ];
        rgba_png(&png, 2, 2, &pixels);
        let out = run(&PickColor, tool_input(&png).with("x", "1").with("y", "0"))
            .unwrap()
            .text
            .unwrap();
        assert_eq!(
            out,
            format!(
                "{}: #0080FF\n{}: rgb(0, 128, 255)",
                t("tools.image.pick_color.out.hex"),
                t("tools.image.pick_color.out.rgb")
            )
        );
        let out = run(&PickColor, tool_input(&png).with("x", "1").with("y", "1"))
            .unwrap()
            .text
            .unwrap();
        assert!(out.contains("#FFFFFF"));
        assert!(out.contains("rgb(255, 255, 255)"));

        for input in [
            tool_input(&png).with("x", "2").with("y", "0"),
            tool_input(&png).with("x", "0").with("y", "2"),
            tool_input(&png).with("x", "-1").with("y", "0"),
            tool_input(&png).with("x", "0"),
            tool_input(&png).with("x", "a").with("y", "0"),
            tool_input(&dir.join("no.png"))
                .with("x", "0")
                .with("y", "0"),
        ] {
            assert!(
                matches!(run(&PickColor, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
    }

    #[test]
    fn paleta_ordena_por_frecuencia() {
        let dir = TempDir::new("palette");
        let png = dir.join("colores.png");
        // 4x1: tres rojos y un azul.
        let pixels = vec![
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 255, 255],
        ];
        rgba_png(&png, 4, 1, &pixels);
        // Con 3 colores el median-cut separa el azul y los rojos; las dos cajas rojas
        // se fusionan y suman el 75 %.
        let out = run(&Palette, tool_input(&png).with("colors", "3"))
            .unwrap()
            .text
            .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("#FF0000 "), "línea: {}", lines[0]);
        assert!(lines[0].ends_with("75.0%"), "línea: {}", lines[0]);
        assert!(lines[1].starts_with("#0000FF "), "línea: {}", lines[1]);
        assert!(lines[1].ends_with("25.0%"), "línea: {}", lines[1]);

        // Empate al 50 %: orden estable por HEX ascendente.
        let empate = dir.join("empate.png");
        rgba_png(&empate, 2, 1, &[[0, 0, 255, 255], [255, 0, 0, 255]]);
        let out = run(
            &Palette,
            ToolInput::new()
                .with("file", path_text(&empate))
                .with("colors", "2"),
        )
        .unwrap()
        .text
        .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("#0000FF "));
        assert!(lines[1].starts_with("#FF0000 "));

        // Un degradado con 8 colores no supera el máximo pedido y suma ~100 %.
        let grad = dir.join("grad.png");
        gradient_png(&grad, 64, 32);
        let out = run(&Palette, tool_input(&grad).with("colors", "8"))
            .unwrap()
            .text
            .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert!(!lines.is_empty() && lines.len() <= 8);
        let sum: f64 = lines
            .iter()
            .map(|line| {
                line.rsplit(' ')
                    .next()
                    .unwrap()
                    .trim_end_matches('%')
                    .parse::<f64>()
                    .unwrap()
            })
            .sum();
        assert!((sum - 100.0).abs() < 0.5, "suma: {sum}");
        assert!(
            lines
                .iter()
                .all(|line| line.starts_with('#') && line.contains('%'))
        );

        for input in [
            tool_input(&png).with("colors", "1"),
            tool_input(&png).with("colors", "33"),
            tool_input(&png).with("colors", "ocho"),
            tool_input(&dir.join("no.png")),
        ] {
            assert!(
                matches!(run(&Palette, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
    }

    #[test]
    fn visor_exif_lee_etiquetas_y_dimensiones() {
        let dir = TempDir::new("exif");
        let jpg = dir.join("camara.jpg");
        jpeg_with_exif(&jpg, "DUX Camara");
        let out = run(&ExifView, tool_input(&jpg)).unwrap().text.unwrap();
        assert!(out.contains(&format!("{}: JPEG", t("tools.image.exif_view.out.format"))));
        assert!(out.contains(&format!(
            "{}: 24 x 16",
            t("tools.image.exif_view.out.dimensions")
        )));
        assert!(out.contains(&format!("{}:", t("tools.image.exif_view.out.exif"))));
        assert!(out.contains("Make:"));
        assert!(out.contains("DUX Camara"), "salida: {out}");

        let sin_exif = dir.join("normal.png");
        gradient_png(&sin_exif, 10, 6);
        let out = run(&ExifView, tool_input(&sin_exif)).unwrap().text.unwrap();
        assert!(out.contains("PNG"));
        assert!(out.contains("10 x 6"));
        assert!(out.contains(&t("tools.image.exif_view.out.no_exif")));

        let falso = dir.join("falso.jpg");
        fs::write(&falso, b"no imagen").unwrap();
        assert!(matches!(
            run(&ExifView, tool_input(&falso)),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&ExifView, tool_input(&dir.join("no.jpg"))),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn eliminar_metadatos_jpeg_sin_recomprimir() {
        let dir = TempDir::new("strip-jpeg");
        let jpg = dir.join("con_exif.jpg");
        gradient_jpeg(&jpg, 32, 24, 90);
        let base = fs::read(&jpg).unwrap();
        let mut jpeg = Jpeg::from_bytes(Bytes::from(base)).unwrap();
        jpeg.set_exif(Some(Bytes::from(tiff_with_make("DUX Camara"))));
        let segment = img_parts::jpeg::JpegSegment::new_with_contents(
            markers::APP1,
            Bytes::from_static(b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>"),
        );
        let comment = img_parts::jpeg::JpegSegment::new_with_contents(
            markers::COM,
            Bytes::from_static(b"comentario"),
        );
        jpeg.segments_mut().push(segment);
        jpeg.segments_mut().push(comment);
        let with_meta = jpeg.encoder().bytes().to_vec();
        fs::write(&jpg, &with_meta).unwrap();
        assert!(
            exif::Reader::new()
                .read_from_container(&mut BufReader::new(Cursor::new(&with_meta)))
                .is_ok()
        );

        let result = run(
            &StripMetadata,
            tool_input(&jpg).with("output", path_text(&dir.join("limpio.jpg"))),
        )
        .unwrap();
        let out = dir.join("limpio.jpg");
        assert_eq!(result.files, vec![out.clone()]);
        let clean = fs::read(&out).unwrap();
        assert!(
            exif::Reader::new()
                .read_from_container(&mut BufReader::new(Cursor::new(&clean)))
                .is_err()
        );
        let parsed = Jpeg::from_bytes(Bytes::from(clean.clone())).unwrap();
        assert!(parsed.segments_by_marker(markers::APP1).next().is_none());
        assert!(parsed.segments_by_marker(markers::COM).next().is_none());
        assert!(parsed.exif().is_none());
        assert!(parsed.icc_profile().is_none());
        // La imagen sigue siendo válida y con los mismos píxeles.
        let original = image::load_from_memory(&fs::read(&jpg).unwrap())
            .unwrap()
            .to_rgba8();
        let stripped = image::load_from_memory(&clean).unwrap().to_rgba8();
        assert_eq!(original.dimensions(), stripped.dimensions());
        assert_eq!(original.as_raw(), stripped.as_raw());

        // Salida por defecto con sufijo.
        let default = run(&StripMetadata, tool_input(&jpg)).unwrap();
        assert_eq!(default.files, vec![dir.join("con_exif-sin-metadatos.jpg")]);
    }

    #[test]
    fn eliminar_metadatos_png_y_webp_y_errores() {
        let dir = TempDir::new("strip-png");
        let png = dir.join("grafico.png");
        gradient_png(&png, 16, 12);
        let mut parsed = Png::from_bytes(Bytes::from(fs::read(&png).unwrap())).unwrap();
        parsed.set_exif(Some(Bytes::from(tiff_with_make("DUX"))));
        parsed.chunks_mut().insert(
            1,
            PngChunk::new(*b"tEXt", Bytes::from_static(b"Comment\0hola")),
        );
        fs::write(&png, parsed.encoder().bytes()).unwrap();

        let result = run(&StripMetadata, tool_input(&png)).unwrap();
        let out = dir.join("grafico-sin-metadatos.png");
        assert_eq!(result.files, vec![out.clone()]);
        let clean = Png::from_bytes(Bytes::from(fs::read(&out).unwrap())).unwrap();
        assert!(clean.chunk_by_type(*b"eXIf").is_none());
        assert!(clean.chunk_by_type(*b"tEXt").is_none());
        assert_eq!(image::open(&out).unwrap().dimensions(), (16, 12));

        // WebP: quitar EXIF/ICC/XMP manteniendo la imagen.
        let webp = dir.join("foto.webp");
        save_webp(&DynamicImage::ImageRgb8(gradient_rgb(16, 12)), &webp, 80);
        let mut w = WebP::from_bytes(Bytes::from(fs::read(&webp).unwrap())).unwrap();
        w.set_exif(Some(Bytes::from(tiff_with_make("DUX"))));
        w.set_icc_profile(Some(Bytes::from_static(b"perfil-falso")));
        fs::write(&webp, w.encoder().bytes()).unwrap();
        let result = run(&StripMetadata, tool_input(&webp)).unwrap();
        let clean_webp =
            WebP::from_bytes(Bytes::from(fs::read(&result.files[0]).unwrap())).unwrap();
        assert!(!clean_webp.has_chunk(*b"EXIF"));
        assert!(!clean_webp.has_chunk(*b"ICCP"));
        assert!(!clean_webp.has_chunk(*b"XMP "));
        assert_eq!(
            image::open(&result.files[0]).unwrap().dimensions(),
            (16, 12)
        );

        // Cambio de formato al vuelo: PNG con metadatos -> JPEG limpio.
        let converted = run(
            &StripMetadata,
            ToolInput::new()
                .with("file", path_text(&png))
                .with("output", path_text(&dir.join("copia.jpg"))),
        )
        .unwrap();
        let jpg = dir.join("copia.jpg");
        assert_eq!(converted.files, vec![jpg.clone()]);
        assert!(
            exif::Reader::new()
                .read_from_container(&mut BufReader::new(Cursor::new(fs::read(&jpg).unwrap())))
                .is_err()
        );
        assert!(ImgFormat::from_extension(&jpg) == Some(ImgFormat::Jpeg));

        let falso = dir.join("falso.png");
        fs::write(&falso, b"no imagen").unwrap();
        assert!(matches!(
            run(&StripMetadata, tool_input(&falso)),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&StripMetadata, tool_input(&dir.join("no.png"))),
            Err(ToolError::Invalid(_))
        ));
    }
}
