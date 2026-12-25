//! Documentos e iconos: SVG a PNG, PNG a ICO, imágenes a PDF y extracción de PDF.

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::tool::{
    FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, GrayImage, RgbImage, RgbaImage};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

use super::{
    FILTER_ICO, FILTER_IMAGES, FILTER_PDF, FILTER_PNG, FILTER_SVG, ImgFormat, center_square,
    decode_image, descriptor, detect_format, encode_image, flatten_rgb8, load_image_file,
    parse_hex_color, read_input_bytes, required_path, resolve_output, resolve_output_folder,
    same_existing_file, write_output,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(SvgToPng),
        Box::new(PngToIco),
        Box::new(ToPdf),
        Box::new(PdfExtract),
    ]
}

// ---------------------------------------------------------------------------
// SVG a PNG
// ---------------------------------------------------------------------------

struct SvgToPng;

fn svg_dimension(input: &ToolInput, key: &str) -> Result<Option<u32>, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let value = input.integer(key)?;
    if !(1..=16384).contains(&value) {
        return Err(ToolError::invalid(format!(
            "el campo '{key}' debe ser un entero entre 1 y 16384 píxeles"
        )));
    }
    Ok(Some(value as u32))
}

impl Tool for SvgToPng {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.svg_to_png", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_SVG),
                    "tools.image.svg_to_png.field.file",
                )
                .required(),
                ToolField::new(
                    "width",
                    FieldKind::Integer,
                    "tools.image.svg_to_png.field.width",
                )
                .placeholder("tools.image.svg_to_png.field.width.placeholder")
                .hint("tools.image.svg_to_png.field.width.hint"),
                ToolField::new(
                    "height",
                    FieldKind::Integer,
                    "tools.image.svg_to_png.field.height",
                )
                .placeholder("tools.image.svg_to_png.field.height.placeholder")
                .hint("tools.image.svg_to_png.field.height.hint"),
                ToolField::new(
                    "background",
                    FieldKind::Text,
                    "tools.image.svg_to_png.field.background",
                )
                .placeholder("tools.image.svg_to_png.field.background.placeholder")
                .hint("tools.image.svg_to_png.field.background.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PNG),
                    "tools.image.svg_to_png.field.output",
                )
                .hint("tools.image.svg_to_png.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo SVG")?;
        let bytes = read_input_bytes(&source)?;
        let options = resvg::usvg::Options {
            resources_dir: source.parent().map(Path::to_path_buf),
            ..resvg::usvg::Options::default()
        };
        let font_resolver = resvg::usvg::FontdbResolver::system();
        let resolvers = resvg::usvg::Resolvers {
            font: &font_resolver,
            ..resvg::usvg::Resolvers::default()
        };
        let tree = resvg::usvg::Tree::from_data(&bytes, &options, &resolvers)
            .map_err(|error| ToolError::invalid(format!("el SVG no es válido: {error}")))?;
        let svg_size = tree.size();
        let svg_width = svg_size.width();
        let svg_height = svg_size.height();
        if !(svg_width > 0.0 && svg_height > 0.0) {
            return Err(ToolError::invalid("el SVG tiene un tamaño nulo"));
        }
        let width = svg_dimension(input, "width")?;
        let height = svg_dimension(input, "height")?;
        let (target_width, target_height) = match (width, height) {
            (None, None) => (svg_width.ceil() as u32, svg_height.ceil() as u32),
            (Some(width), None) => (
                width,
                ((width as f32) * svg_height / svg_width).round().max(1.0) as u32,
            ),
            (None, Some(height)) => (
                ((height as f32) * svg_width / svg_height).round().max(1.0) as u32,
                height,
            ),
            (Some(width), Some(height)) => (width, height),
        };
        if target_width > 16384 || target_height > 16384 || target_width == 0 || target_height == 0
        {
            return Err(ToolError::invalid(
                "el tamaño resultante no es válido (máximo 16384 píxeles por lado)",
            ));
        }
        let background_raw = input.text("background").trim();
        let background = if background_raw.is_empty()
            || matches!(
                background_raw.to_ascii_lowercase().as_str(),
                "transparente" | "transparent" | "none"
            ) {
            None
        } else {
            Some(parse_hex_color(background_raw)?)
        };
        let mut pixmap = resvg::tiny_skia::Pixmap::new(target_width, target_height)
            .ok_or_else(|| ToolError::invalid("no se pudo crear el lienzo PNG con ese tamaño"))?;
        if let Some(color) = background {
            pixmap.fill(resvg::tiny_skia::Color::from_rgba8(
                color[0], color[1], color[2], 255,
            ));
        }
        let transform = resvg::tiny_skia::Transform::from_scale(
            target_width as f32 / svg_width,
            target_height as f32 / svg_height,
        );
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let png = pixmap
            .encode_png()
            .map_err(|error| ToolError::failed(format!("no se pudo codificar el PNG: {error}")))?;
        let output = resolve_output(&source, input.text("output"), "png", "-convertido")?;
        write_output(&output, &png)?;
        Ok(ToolOutput::files(vec![output]))
    }
}

// ---------------------------------------------------------------------------
// PNG (o imagen) a ICO
// ---------------------------------------------------------------------------

struct PngToIco;

const DEFAULT_ICO_SIZES: [u32; 6] = [16, 32, 48, 64, 128, 256];

fn parse_ico_sizes(raw: &str) -> Result<Vec<u32>, ToolError> {
    let mut sizes: Vec<u32> = Vec::new();
    for part in raw.split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace()) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let value: i64 = part
            .parse()
            .map_err(|_| ToolError::invalid(format!("tamaño de icono no válido: '{part}'")))?;
        if !(1..=256).contains(&value) {
            return Err(ToolError::invalid(
                "los tamaños del icono deben estar entre 1 y 256 píxeles",
            ));
        }
        if !sizes.contains(&(value as u32)) {
            sizes.push(value as u32);
        }
    }
    if sizes.is_empty() {
        return Err(ToolError::invalid(
            "indica al menos un tamaño para el icono",
        ));
    }
    sizes.sort_unstable();
    Ok(sizes)
}

/// Construye un ICO con las entradas indicadas a partir de un cuadrado RGBA.
pub(crate) fn build_ico(square: &RgbaImage, sizes: &[u32]) -> Result<Vec<u8>, ToolError> {
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &size in sizes {
        let resized = super::resize_rgba(square, size, size, FilterType::Lanczos3);
        let icon_image = ico::IconImage::from_rgba_data(size, size, resized.into_raw());
        let entry = ico::IconDirEntry::encode(&icon_image).map_err(|error| {
            ToolError::failed(format!(
                "no se pudo codificar el icono de {size} px: {error}"
            ))
        })?;
        icon_dir.add_entry(entry);
    }
    let mut bytes = Vec::new();
    icon_dir
        .write(&mut bytes)
        .map_err(|error| ToolError::failed(format!("no se pudo escribir el ICO: {error}")))?;
    Ok(bytes)
}

impl Tool for PngToIco {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.png_to_ico", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.png_to_ico.field.file",
                )
                .required(),
                ToolField::new(
                    "sizes",
                    FieldKind::Text,
                    "tools.image.png_to_ico.field.sizes",
                )
                .default_value("16,32,48,64,128,256")
                .hint("tools.image.png_to_ico.field.sizes.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_ICO),
                    "tools.image.png_to_ico.field.output",
                )
                .hint("tools.image.png_to_ico.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let (_, image, _) = load_image_file(&source)?;
        let sizes_raw = input.text("sizes").trim();
        let sizes = if sizes_raw.is_empty() {
            DEFAULT_ICO_SIZES.to_vec()
        } else {
            parse_ico_sizes(sizes_raw)?
        };
        let square = center_square(&image);
        let ico_bytes = build_ico(&square, &sizes)?;
        let output = resolve_output(&source, input.text("output"), "ico", "-icono")?;
        write_output(&output, &ico_bytes)?;
        Ok(ToolOutput::files(vec![output]))
    }
}

// ---------------------------------------------------------------------------
// Imágenes a PDF
// ---------------------------------------------------------------------------

struct ToPdf;

/// Flujo de imagen PDF listo para insertar como XObject.
fn pdf_image_stream(
    bytes: &[u8],
    image: &DynamicImage,
    format: ImgFormat,
    source: &Path,
) -> Result<Stream, ToolError> {
    let width = image.width();
    let height = image.height();
    let direct_jpeg =
        format == ImgFormat::Jpeg && matches!(image.color(), ColorType::L8 | ColorType::Rgb8);
    if direct_jpeg {
        let color_space: &[u8] = if image.color() == ColorType::L8 {
            b"DeviceGray"
        } else {
            b"DeviceRGB"
        };
        let mut dict = Dictionary::new();
        dict.set("Type", Object::Name(b"XObject".to_vec()));
        dict.set("Subtype", Object::Name(b"Image".to_vec()));
        dict.set("Width", i64::from(width));
        dict.set("Height", i64::from(height));
        dict.set("ColorSpace", Object::Name(color_space.to_vec()));
        dict.set("BitsPerComponent", 8i64);
        dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
        return Ok(Stream::new(dict, bytes.to_vec()));
    }
    let rgb = flatten_rgb8(image);
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", i64::from(width));
    dict.set("Height", i64::from(height));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", 8i64);
    let mut stream = Stream::new(dict, rgb.into_raw());
    stream.compress().map_err(|error| {
        ToolError::failed(format!(
            "no se pudo comprimir la imagen '{}': {error}",
            source.display()
        ))
    })?;
    Ok(stream)
}

impl Tool for ToPdf {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.to_pdf", || {
            vec![
                ToolField::new(
                    "files",
                    FieldKind::Files(FILTER_IMAGES),
                    "tools.image.to_pdf.field.files",
                )
                .hint("tools.image.to_pdf.field.files.hint"),
                ToolField::new(
                    "folder",
                    FieldKind::Folder,
                    "tools.image.to_pdf.field.folder",
                )
                .hint("tools.image.to_pdf.field.folder.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.image.to_pdf.field.output",
                )
                .hint("tools.image.to_pdf.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let inputs = super::collect_image_inputs(
            input,
            "files",
            "folder",
            "indica las imágenes o una carpeta con imágenes",
        )?;
        let raw_output = input.text("output").trim();
        let output = if raw_output.is_empty() {
            let first = &inputs[0];
            let parent = first
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let stem = first
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .filter(|stem| !stem.is_empty())
                .ok_or_else(|| ToolError::invalid("el nombre de la primera imagen no es válido"))?;
            if inputs.len() == 1 {
                parent.join(format!("{stem}.pdf"))
            } else {
                parent.join(format!("{stem}-imagenes.pdf"))
            }
        } else {
            let mut path = PathBuf::from(raw_output);
            if path.extension().is_none() {
                path.set_extension("pdf");
            }
            path
        };
        if inputs
            .iter()
            .any(|input| same_existing_file(input, &output))
        {
            return Err(ToolError::invalid(
                "la salida no puede ser una de las imágenes de entrada",
            ));
        }

        let message = t("tools.image.to_pdf.progress");
        let total = inputs.len();
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut page_ids: Vec<lopdf::ObjectId> = Vec::with_capacity(total);
        for (index, source) in inputs.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / total as f32, &message);
            let bytes = read_input_bytes(source)?;
            let format = detect_format(&bytes, source)?;
            let image = decode_image(&bytes, source)?;
            let width = image.width();
            let height = image.height();
            if width == 0 || height == 0 {
                return Err(ToolError::invalid(format!(
                    "'{}' no tiene dimensiones válidas",
                    source.display()
                )));
            }
            let stream = pdf_image_stream(&bytes, &image, format, source)?;
            let image_id = doc.add_object(stream);
            let content = format!("q {width} 0 0 {height} 0 0 cm /Im0 Do Q");
            let content_id = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
                "Resources" => dictionary! {
                    "XObject" => dictionary! { "Im0" => image_id },
                },
                "Contents" => content_id,
            });
            page_ids.push(page_id);
        }
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>(),
            "Count" => page_ids.len() as i64,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        if let Some(parent) = output
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| {
                ToolError::failed(format!(
                    "no se pudo crear la carpeta '{}': {error}",
                    parent.display()
                ))
            })?;
        }
        if let Err(error) = doc.save(&output) {
            let _ = fs::remove_file(&output);
            return Err(ToolError::failed(format!(
                "no se pudo escribir '{}': {error}",
                output.display()
            )));
        }
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.image.to_pdf.out.pages"),
            page_ids.len(),
            t("tools.image.to_pdf.out.output"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
    }
}

// ---------------------------------------------------------------------------
// Extraer imágenes de PDF
// ---------------------------------------------------------------------------

struct PdfExtract;

impl Tool for PdfExtract {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.pdf_extract", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.image.pdf_extract.field.file",
                )
                .required(),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.image.pdf_extract.field.output_folder",
                )
                .hint("tools.image.pdf_extract.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let metadata = fs::metadata(&source).map_err(|error| {
            ToolError::invalid(format!("no se puede leer '{}': {error}", source.display()))
        })?;
        if !metadata.is_file() {
            return Err(ToolError::invalid(format!(
                "'{}' no es un archivo",
                source.display()
            )));
        }
        let doc = Document::load(&source).map_err(|error| {
            ToolError::invalid(format!(
                "'{}' no es un PDF válido: {error}",
                source.display()
            ))
        })?;
        let folder = resolve_output_folder(&source, input.text("output_folder"));
        fs::create_dir_all(&folder).map_err(|error| {
            ToolError::failed(format!(
                "no se pudo crear la carpeta '{}': {error}",
                folder.display()
            ))
        })?;
        let candidates: Vec<&Stream> = doc
            .objects
            .values()
            .filter_map(|object| match object {
                Object::Stream(stream) if is_image_stream(stream) => Some(stream),
                _ => None,
            })
            .collect();
        let total = candidates.len();
        let message = t("tools.image.pdf_extract.progress");
        let mut extracted: Vec<PathBuf> = Vec::new();
        let mut omitted = 0usize;
        let result = (|| -> Result<(), ToolError> {
            for (index, stream) in candidates.iter().enumerate() {
                if ctx.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                ctx.progress(index as f32 / total.max(1) as f32, &message);
                match extract_image(stream, &folder, extracted.len() + 1)? {
                    Some(path) => extracted.push(path),
                    None => omitted += 1,
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            for path in &extracted {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.image.pdf_extract.out.extracted"),
            extracted.len(),
            t("tools.image.pdf_extract.out.omitted"),
            omitted,
            t("tools.image.pdf_extract.out.folder"),
            folder.display()
        );
        Ok(ToolOutput::mixed(Some(text), extracted, Some(folder)))
    }
}

fn is_image_stream(stream: &Stream) -> bool {
    matches!(
        stream.dict.get(b"Subtype"),
        Ok(Object::Name(name)) if name.as_slice() == b"Image"
    )
}

fn dict_i64(dict: &Dictionary, key: &[u8]) -> Option<i64> {
    dict.get(key).ok()?.as_i64().ok()
}

fn stream_filters(dict: &Dictionary) -> Option<Vec<Vec<u8>>> {
    match dict.get(b"Filter") {
        Err(_) => Some(Vec::new()),
        Ok(Object::Name(name)) => Some(vec![name.clone()]),
        Ok(Object::Array(items)) => {
            let mut names = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Object::Name(name) => names.push(name.clone()),
                    _ => return None,
                }
            }
            Some(names)
        }
        Ok(_) => None,
    }
}

fn color_components(dict: &Dictionary) -> Option<usize> {
    match dict.get(b"ColorSpace") {
        Ok(Object::Name(name)) => match name.as_slice() {
            b"DeviceRGB" | b"RGB" => Some(3),
            b"DeviceGray" | b"G" => Some(1),
            b"DeviceCMYK" | b"CMYK" => Some(4),
            _ => None,
        },
        _ => None,
    }
}

/// Extrae una imagen embebida; devuelve `Ok(None)` si el formato no se admite.
fn extract_image(
    stream: &Stream,
    folder: &Path,
    number: usize,
) -> Result<Option<PathBuf>, ToolError> {
    let Some(width) = dict_i64(&stream.dict, b"Width").filter(|value| *value > 0) else {
        return Ok(None);
    };
    let Some(height) = dict_i64(&stream.dict, b"Height").filter(|value| *value > 0) else {
        return Ok(None);
    };
    let Some(filters) = stream_filters(&stream.dict) else {
        return Ok(None);
    };
    let has_dct = filters
        .iter()
        .any(|filter| filter.as_slice() == b"DCTDecode");
    if has_dct {
        // JPEG incrustado directamente (DCTDecode en solitario).
        if filters.len() == 1 && stream.content.starts_with(&[0xFF, 0xD8]) {
            let path = folder.join(format!("image_{number:03}.jpg"));
            write_output(&path, &stream.content)?;
            return Ok(Some(path));
        }
        return Ok(None);
    }
    let supported = filters.iter().all(|filter| {
        matches!(
            filter.as_slice(),
            b"FlateDecode"
                | b"Fl"
                | b"ASCII85Decode"
                | b"A85"
                | b"ASCIIHexDecode"
                | b"AHx"
                | b"LZWDecode"
                | b"LZW"
        )
    });
    if !supported {
        return Ok(None);
    }
    if dict_i64(&stream.dict, b"BitsPerComponent") != Some(8) {
        return Ok(None);
    }
    let Some(components) = color_components(&stream.dict) else {
        return Ok(None);
    };
    let raw = if filters.is_empty() {
        stream.content.clone()
    } else {
        match stream.decompressed_content() {
            Ok(data) => data,
            Err(_) => return Ok(None),
        }
    };
    let width = width as u32;
    let height = height as u32;
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(components));
    let Some(expected) = expected else {
        return Ok(None);
    };
    if raw.len() < expected {
        return Ok(None);
    }
    let image = match components {
        1 => {
            let gray =
                GrayImage::from_raw(width, height, raw[..expected].to_vec()).ok_or_else(|| {
                    ToolError::failed("no se pudo construir la imagen en escala de grises")
                })?;
            DynamicImage::ImageLuma8(gray)
        }
        3 => {
            let rgb = RgbImage::from_raw(width, height, raw[..expected].to_vec())
                .ok_or_else(|| ToolError::failed("no se pudo construir la imagen RGB"))?;
            DynamicImage::ImageRgb8(rgb)
        }
        4 => {
            let mut rgb = RgbImage::new(width, height);
            for (destination, cmyk) in rgb.pixels_mut().zip(raw[..expected].chunks_exact(4)) {
                let convert = |component: u8| -> u8 {
                    let complement = u16::from(255 - component);
                    let black = u16::from(255 - cmyk[3]);
                    ((complement * black + 127) / 255) as u8
                };
                *destination = image::Rgb([convert(cmyk[0]), convert(cmyk[1]), convert(cmyk[2])]);
            }
            DynamicImage::ImageRgb8(rgb)
        }
        _ => return Ok(None),
    };
    let png = encode_image(&image, ImgFormat::Png, 85)?;
    let path = folder.join(format!("image_{number:03}.png"));
    write_output(&path, &png)?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::test_util::{
        gradient_jpeg, gradient_png, load_rgba, path_text, rgba_png, run, save_jpeg, temp_dir,
    };
    use image::GenericImageView;
    use std::io::BufReader;

    fn tool_input(path: &Path) -> ToolInput {
        ToolInput::new().with("file", path_text(path))
    }

    const MINIMAL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;

    #[test]
    fn svg_a_png_con_tamano_fondo_y_errores() {
        let dir = temp_dir("svg");
        let svg = dir.path().join("logo.svg");
        fs::write(&svg, MINIMAL_SVG).unwrap();

        let result = run(&SvgToPng, tool_input(&svg)).unwrap();
        let out = dir.path().join("logo.png");
        assert_eq!(result.files, vec![out.clone()]);
        let image = load_rgba(&out);
        assert_eq!((image.width(), image.height()), (20, 10));
        assert_eq!(image.get_pixel(10, 5).0, [255, 0, 0, 255]);

        // Solo ancho: mantiene proporción (20x10 -> 40x20).
        let wide = run(&SvgToPng, tool_input(&svg).with("width", "40")).unwrap();
        let image = load_rgba(&wide.files[0]);
        assert_eq!((image.width(), image.height()), (40, 20));

        // Solo alto: 20x10 -> 10x5.
        run(
            &SvgToPng,
            tool_input(&svg)
                .with("height", "5")
                .with("output", path_text(&dir.path().join("alto.png"))),
        )
        .unwrap();
        let image = load_rgba(&dir.path().join("alto.png"));
        assert_eq!((image.width(), image.height()), (10, 5));

        // Fondo transparente y fondo de color con un SVG con zona vacía.
        let hueco = dir.path().join("hueco.svg");
        fs::write(
            &hueco,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="10" height="10" fill="#ff0000"/></svg>"##,
        )
        .unwrap();
        let transparent = run(&SvgToPng, tool_input(&hueco)).unwrap();
        let image = load_rgba(&transparent.files[0]);
        assert_eq!(image.get_pixel(15, 15).0[3], 0);
        assert_eq!(image.get_pixel(5, 5).0, [255, 0, 0, 255]);

        let filled = run(
            &SvgToPng,
            tool_input(&hueco)
                .with("background", "#0000FF")
                .with("width", "10")
                .with("height", "10"),
        )
        .unwrap();
        let image = load_rgba(&filled.files[0]);
        assert_eq!((image.width(), image.height()), (10, 10));
        assert_eq!(image.get_pixel(8, 8).0, [0, 0, 255, 255]);

        let bad_svg = dir.path().join("malo.svg");
        fs::write(&bad_svg, "<svg><rect").unwrap();
        assert!(matches!(
            run(&SvgToPng, tool_input(&bad_svg)),
            Err(ToolError::Invalid(_))
        ));
        for input in [
            tool_input(&svg).with("width", "0"),
            tool_input(&svg).with("height", "-5"),
            tool_input(&svg).with("background", "azul"),
            tool_input(&dir.path().join("no.svg")),
        ] {
            assert!(
                matches!(run(&SvgToPng, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
    }

    #[test]
    fn png_a_ico_con_tamanos_personalizados() {
        let dir = temp_dir("ico");
        let png = dir.path().join("logo.png");
        gradient_png(&png, 64, 48);

        let result = run(&PngToIco, tool_input(&png)).unwrap();
        let out = dir.path().join("logo.ico");
        assert_eq!(result.files, vec![out.clone()]);
        let icon = ico::IconDir::read(BufReader::new(fs::File::open(&out).unwrap())).unwrap();
        let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
        assert_eq!(sizes, vec![16, 32, 48, 64, 128, 256]);
        assert!(
            icon.entries()
                .iter()
                .all(|entry| entry.width() == entry.height())
        );
        assert!(icon.entries()[0].decode().is_ok());

        let custom = run(&PngToIco, tool_input(&png).with("sizes", "32, 16, 32")).unwrap();
        let icon =
            ico::IconDir::read(BufReader::new(fs::File::open(&custom.files[0]).unwrap())).unwrap();
        let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
        assert_eq!(sizes, vec![16, 32]);

        for input in [
            tool_input(&png).with("sizes", "0"),
            tool_input(&png).with("sizes", "257"),
            tool_input(&png).with("sizes", "16,abc"),
            tool_input(&png).with("sizes", " , "),
            tool_input(&dir.path().join("no.png")),
        ] {
            assert!(
                matches!(run(&PngToIco, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
    }

    #[test]
    fn imagenes_a_pdf_y_extraer_de_vuelta() {
        let dir = temp_dir("pdf");
        let png = dir.path().join("primera.png");
        let jpg = dir.path().join("segunda.jpg");
        let mut pixels = Vec::new();
        for y in 0..30u32 {
            for x in 0..40u32 {
                pixels.push([(x * 6) as u8, (y * 8) as u8, 90, 255]);
            }
        }
        rgba_png(&png, 40, 30, &pixels);
        gradient_jpeg(&jpg, 20, 10, 85);

        let pdf = dir.path().join("album.pdf");
        let list = format!("{}\n{}", path_text(&png), path_text(&jpg));
        let result = run(
            &ToPdf,
            ToolInput::new()
                .with("files", list)
                .with("output", path_text(&pdf)),
        )
        .unwrap();
        assert_eq!(result.files, vec![pdf.clone()]);
        assert!(
            result
                .text
                .unwrap()
                .contains(&format!("{}: 2", t("tools.image.to_pdf.out.pages")))
        );

        // Comprobar el PDF con lopdf: dos páginas y los dos XObject de imagen.
        let doc = Document::load(&pdf).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 2);
        let sizes: Vec<(u32, u32)> = pages
            .values()
            .map(|page_id| {
                let dict = doc.get_dictionary(*page_id).unwrap();
                let media = dict.get(b"MediaBox").unwrap().as_array().unwrap();
                let values: Vec<i64> = media.iter().map(|value| value.as_i64().unwrap()).collect();
                (values[2] as u32, values[3] as u32)
            })
            .collect();
        assert_eq!(sizes, vec![(40, 30), (20, 10)]);
        let image_streams: Vec<&Stream> = doc
            .objects
            .values()
            .filter_map(|object| match object {
                Object::Stream(stream) if is_image_stream(stream) => Some(stream),
                _ => None,
            })
            .collect();
        assert_eq!(image_streams.len(), 2);
        let filters: Vec<Vec<u8>> = image_streams
            .iter()
            .map(|stream| match stream.dict.get(b"Filter") {
                Ok(Object::Name(name)) => name.clone(),
                other => panic!("filtro inesperado: {other:?}"),
            })
            .collect();
        assert!(filters.iter().any(|name| name == b"FlateDecode"));
        assert!(filters.iter().any(|name| name == b"DCTDecode"));

        // Extraer imágenes del PDF generado.
        let extraidas = dir.path().join("extraidas");
        let output = run(
            &PdfExtract,
            tool_input(&pdf).with("output_folder", path_text(&extraidas)),
        )
        .unwrap();
        assert_eq!(output.folder, Some(extraidas.clone()));
        assert_eq!(output.files.len(), 2);
        assert_eq!(
            output.files,
            vec![
                extraidas.join("image_001.png"),
                extraidas.join("image_002.jpg")
            ]
        );
        assert_eq!(
            image::open(&output.files[0]).unwrap().dimensions(),
            (40, 30)
        );
        assert_eq!(
            image::open(&output.files[1]).unwrap().dimensions(),
            (20, 10)
        );
        let text = output.text.unwrap();
        assert!(text.contains(&format!(
            "{}: 2",
            t("tools.image.pdf_extract.out.extracted")
        )));
        assert!(text.contains(&format!("{}: 0", t("tools.image.pdf_extract.out.omitted"))));

        // Extracción por defecto: junto al PDF.
        let salida_defecto = dir.path().join("salida.pdf");
        fs::copy(&pdf, &salida_defecto).unwrap();
        let _ = fs::remove_file(&pdf);
        let default_output = run(&PdfExtract, tool_input(&salida_defecto)).unwrap();
        assert_eq!(default_output.folder, Some(dir.path().to_path_buf()));
        assert_eq!(default_output.files.len(), 2);
        for path in default_output.files {
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn imagenes_a_pdf_por_carpeta_y_errores() {
        let dir = temp_dir("pdf-folder");
        let folder = dir.path().join("fotos");
        fs::create_dir_all(&folder).unwrap();
        gradient_png(&folder.join("b.png"), 8, 8);
        gradient_png(&folder.join("a.png"), 12, 6);
        fs::write(folder.join("nota.txt"), b"x").unwrap();

        let result = run(&ToPdf, ToolInput::new().with("folder", path_text(&folder))).unwrap();
        let expected = folder.join("a-imagenes.pdf");
        assert_eq!(result.files, vec![expected.clone()]);
        assert_eq!(Document::load(&expected).unwrap().get_pages().len(), 2);

        // Una sola imagen: nombre por defecto <nombre>.pdf.
        let single = folder.join("a.png");
        let result = run(&ToPdf, ToolInput::new().with("files", path_text(&single))).unwrap();
        assert_eq!(result.files, vec![folder.join("a.pdf")]);
        assert_eq!(
            Document::load(&result.files[0]).unwrap().get_pages().len(),
            1
        );

        let bad = folder.join("malo.png");
        fs::write(&bad, b"no es imagen").unwrap();
        let empty = dir.path().join("vacia");
        fs::create_dir_all(&empty).unwrap();
        for input in [
            ToolInput::new(),
            ToolInput::new()
                .with("files", path_text(&single))
                .with("folder", path_text(&folder)),
            ToolInput::new().with("folder", path_text(&empty)),
            ToolInput::new().with("folder", path_text(&dir.path().join("no-existe"))),
            ToolInput::new().with("files", path_text(&folder.join("no.png"))),
            ToolInput::new().with("files", path_text(&bad)),
            ToolInput::new()
                .with("files", path_text(&single))
                .with("output", path_text(&single)),
        ] {
            assert!(
                matches!(run(&ToPdf, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
    }

    #[test]
    fn pdf_extract_omite_formatos_no_admitidos_y_valida_entrada() {
        let dir = temp_dir("pdf-raro");
        // PDF mínimo con una imagen JPX (no admitida) y una imagen RGB sin comprimir.
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut jpx = Dictionary::new();
        jpx.set("Type", Object::Name(b"XObject".to_vec()));
        jpx.set("Subtype", Object::Name(b"Image".to_vec()));
        jpx.set("Width", 4i64);
        jpx.set("Height", 4i64);
        jpx.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        jpx.set("BitsPerComponent", 8i64);
        jpx.set("Filter", Object::Name(b"JPXDecode".to_vec()));
        let jpx_id = doc.add_object(Stream::new(jpx, vec![1, 2, 3, 4]));
        let raw_rgb: Vec<u8> = [255u8, 0, 0].repeat(4 * 4);
        let mut raw_dict = Dictionary::new();
        raw_dict.set("Type", Object::Name(b"XObject".to_vec()));
        raw_dict.set("Subtype", Object::Name(b"Image".to_vec()));
        raw_dict.set("Width", 4i64);
        raw_dict.set("Height", 4i64);
        raw_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
        raw_dict.set("BitsPerComponent", 8i64);
        let raw_id = doc.add_object(Stream::new(raw_dict, raw_rgb));
        let content_id = doc.add_object(Stream::new(Dictionary::new(), b"".to_vec()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Resources" => dictionary! {
                "XObject" => dictionary! { "J" => jpx_id, "R" => raw_id },
            },
            "Contents" => content_id,
        });
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        let weird = dir.path().join("raro.pdf");
        doc.save(&weird).unwrap();

        let out_dir = dir.path().join("fuera");
        let result = run(
            &PdfExtract,
            tool_input(&weird).with("output_folder", path_text(&out_dir)),
        )
        .unwrap();
        assert_eq!(result.files.len(), 1);
        assert_eq!(result.files[0].file_name().unwrap(), "image_001.png");
        assert_eq!(image::open(&result.files[0]).unwrap().dimensions(), (4, 4));
        let text = result.text.unwrap();
        assert!(text.contains(&format!(
            "{}: 1",
            t("tools.image.pdf_extract.out.extracted")
        )));
        assert!(text.contains(&format!("{}: 1", t("tools.image.pdf_extract.out.omitted"))));

        // PDF sin imágenes: cero extraídas.
        let vacio = dir.path().join("vacio.pdf");
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 10.into(), 10.into()],
        });
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        doc.save(&vacio).unwrap();
        let result = run(
            &PdfExtract,
            tool_input(&vacio).with("output_folder", path_text(&dir.path().join("vacio-out"))),
        )
        .unwrap();
        assert!(result.files.is_empty());
        assert!(result.text.unwrap().contains(&format!(
            "{}: 0",
            t("tools.image.pdf_extract.out.extracted")
        )));

        let no_pdf = dir.path().join("texto.pdf");
        fs::write(&no_pdf, b"no soy un pdf").unwrap();
        assert!(matches!(
            run(&PdfExtract, tool_input(&no_pdf)),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&PdfExtract, tool_input(&dir.path().join("no.pdf"))),
            Err(ToolError::Invalid(_))
        ));
        // Un JPEG no es un PDF.
        let jpg = dir.path().join("imagen.jpg");
        save_jpeg(
            &DynamicImage::ImageRgb8(image::RgbImage::new(4, 4)),
            &jpg,
            80,
        );
        assert!(matches!(
            run(&PdfExtract, tool_input(&jpg)),
            Err(ToolError::Invalid(_))
        ));
    }
}
