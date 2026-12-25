//! Herramientas de imagen: conversión, edición, metadatos, iconos, PDF y ASCII.

mod ascii;
mod convert;
mod docs;
mod edit;
mod icons;
mod meta;

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::tool::{
    Category, Choice, FileFilter, Tool, ToolDescriptor, ToolError, ToolInput,
};
use fast_image_resize::{FilterType as ResampleFilter, ResizeAlg, ResizeOptions, Resizer};
use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::codecs::tiff::TiffEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, Rgb, RgbImage};

const CATEGORIES: &[Category] = &[Category::Image];

/// Filtro común para archivos de imagen compatibles.
pub(crate) const FILTER_IMAGES: &[FileFilter] = &[FileFilter {
    name_key: "tools.image.filter.images",
    extensions: &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif"],
}];

pub(crate) const FILTER_PNG: &[FileFilter] = &[FileFilter {
    name_key: "tools.image.filter.png",
    extensions: &["png"],
}];

pub(crate) const FILTER_SVG: &[FileFilter] = &[FileFilter {
    name_key: "tools.image.filter.svg",
    extensions: &["svg"],
}];

pub(crate) const FILTER_PDF: &[FileFilter] = &[FileFilter {
    name_key: "tools.image.filter.pdf",
    extensions: &["pdf"],
}];

pub(crate) const FILTER_ICO: &[FileFilter] = &[FileFilter {
    name_key: "tools.image.filter.ico",
    extensions: &["ico"],
}];

/// Opciones de formato de salida compartidas por convertidor y lote.
pub(crate) const FORMAT_CHOICES: &[Choice] = &[
    Choice {
        value: "png",
        label_key: "tools.image.convert.opt.png",
    },
    Choice {
        value: "jpg",
        label_key: "tools.image.convert.opt.jpg",
    },
    Choice {
        value: "webp",
        label_key: "tools.image.convert.opt.webp",
    },
    Choice {
        value: "bmp",
        label_key: "tools.image.convert.opt.bmp",
    },
    Choice {
        value: "tiff",
        label_key: "tools.image.convert.opt.tiff",
    },
    Choice {
        value: "gif",
        label_key: "tools.image.convert.opt.gif",
    },
];

/// Opciones de formato del conversor por lotes (claves propias de la herramienta).
pub(crate) const BATCH_FORMAT_CHOICES: &[Choice] = &[
    Choice {
        value: "png",
        label_key: "tools.image.batch_convert.opt.png",
    },
    Choice {
        value: "jpg",
        label_key: "tools.image.batch_convert.opt.jpg",
    },
    Choice {
        value: "webp",
        label_key: "tools.image.batch_convert.opt.webp",
    },
    Choice {
        value: "bmp",
        label_key: "tools.image.batch_convert.opt.bmp",
    },
    Choice {
        value: "tiff",
        label_key: "tools.image.batch_convert.opt.tiff",
    },
    Choice {
        value: "gif",
        label_key: "tools.image.batch_convert.opt.gif",
    },
];

/// Formatos de imagen que se leen y escriben en esta tanda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ImgFormat {
    Png,
    Jpeg,
    WebP,
    Bmp,
    Tiff,
    Gif,
}

impl ImgFormat {
    pub(crate) fn parse(value: &str) -> Result<Self, ToolError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Ok(Self::Jpeg),
            "webp" => Ok(Self::WebP),
            "bmp" => Ok(Self::Bmp),
            "tiff" | "tif" => Ok(Self::Tiff),
            "gif" => Ok(Self::Gif),
            other => Err(ToolError::invalid(format!(
                "formato de imagen no válido: {other}"
            ))),
        }
    }

    pub(crate) fn from_extension(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        Self::parse(extension).ok()
    }

    fn from_image_format(format: image::ImageFormat) -> Option<Self> {
        match format {
            image::ImageFormat::Png => Some(Self::Png),
            image::ImageFormat::Jpeg => Some(Self::Jpeg),
            image::ImageFormat::WebP => Some(Self::WebP),
            image::ImageFormat::Bmp => Some(Self::Bmp),
            image::ImageFormat::Tiff => Some(Self::Tiff),
            image::ImageFormat::Gif => Some(Self::Gif),
            _ => None,
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Gif => "gif",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Gif => "GIF",
        }
    }
}

/// Calidad usada al recomprimir JPG/WebP en transformaciones que conservan el formato.
pub(crate) const REENCODE_QUALITY: u8 = 92;

/// Registro de todas las herramientas de imagen implementadas.
pub fn tools() -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = Vec::new();
    tools.extend(convert::tools());
    tools.extend(edit::tools());
    tools.extend(meta::tools());
    tools.extend(ascii::tools());
    tools.extend(docs::tools());
    tools.extend(icons::tools());
    tools
}

/// Descriptor común: la herramienta pertenece siempre a la categoría Imagen.
macro_rules! descriptor {
    ($id:literal, $fields:expr) => {{
        static FIELDS: std::sync::OnceLock<Vec<dux_contracts::tool::ToolField>> =
            std::sync::OnceLock::new();
        dux_contracts::tool::ToolDescriptor {
            id: $id,
            name_key: concat!("tools.", $id, ".title"),
            description_key: concat!("tools.", $id, ".description"),
            categories: crate::image::CATEGORIES,
            fields: FIELDS.get_or_init($fields),
            custom_view: false,
        }
    }};
}

pub(crate) use descriptor;

/// Lee una ruta de un campo obligatorio con mensaje propio si está vacío.
pub(crate) fn required_path(
    input: &ToolInput,
    key: &str,
    empty_message: &str,
) -> Result<PathBuf, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Err(ToolError::invalid(empty_message));
    }
    Ok(PathBuf::from(raw))
}

/// Lee los bytes de un archivo de entrada validando que exista y sea un archivo.
pub(crate) fn read_input_bytes(path: &Path) -> Result<Vec<u8>, ToolError> {
    let metadata = fs::metadata(path).map_err(|error| {
        ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
    })?;
    if !metadata.is_file() {
        return Err(ToolError::invalid(format!(
            "'{}' no es un archivo",
            path.display()
        )));
    }
    fs::read(path).map_err(|error| {
        ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
    })
}

/// Decodifica una imagen de memoria con un mensaje legible.
pub(crate) fn decode_image(bytes: &[u8], path: &Path) -> Result<DynamicImage, ToolError> {
    image::load_from_memory(bytes).map_err(|error| {
        ToolError::invalid(format!(
            "'{}' no es una imagen compatible: {error}",
            path.display()
        ))
    })
}

/// Detecta el formato real por el contenido (no por la extensión).
pub(crate) fn detect_format(bytes: &[u8], path: &Path) -> Result<ImgFormat, ToolError> {
    let format = image::guess_format(bytes).map_err(|_| unsupported_format(path))?;
    ImgFormat::from_image_format(format).ok_or_else(|| unsupported_format(path))
}

fn unsupported_format(path: &Path) -> ToolError {
    ToolError::invalid(format!(
        "el formato de '{}' no es compatible (se admiten PNG, JPG, WebP, BMP, TIFF y GIF)",
        path.display()
    ))
}

/// Lee, decodifica y detecta el formato de una imagen de entrada.
pub(crate) fn load_image_file(
    path: &Path,
) -> Result<(Vec<u8>, DynamicImage, ImgFormat), ToolError> {
    let bytes = read_input_bytes(path)?;
    let format = detect_format(&bytes, path)?;
    let image = decode_image(&bytes, path)?;
    Ok((bytes, image, format))
}

/// Escribe bytes en la ruta indicada creando las carpetas necesarias.
pub(crate) fn write_output(path: &Path, bytes: &[u8]) -> Result<(), ToolError> {
    if let Some(parent) = path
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
    fs::write(path, bytes).map_err(|error| {
        ToolError::failed(format!("no se pudo escribir '{}': {error}", path.display()))
    })
}

/// Comprueba si dos rutas existentes apuntan al mismo archivo.
pub(crate) fn same_existing_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Resuelve la ruta de salida de una herramienta de un solo archivo.
///
/// - Si se indica `raw_output`, se usa tal cual (se añade la extensión si falta).
/// - Si está vacío, se escribe junto a la entrada como `<nombre>.<ext>`; si eso
///   coincide con la entrada, se usa `<nombre><suffix>.<ext>`.
pub(crate) fn resolve_output(
    input: &Path,
    raw_output: &str,
    ext: &str,
    suffix: &str,
) -> Result<PathBuf, ToolError> {
    let raw = raw_output.trim();
    if !raw.is_empty() {
        let mut path = PathBuf::from(raw);
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        if same_existing_file(input, &path) {
            return Err(ToolError::invalid(
                "la salida no puede ser el archivo de entrada",
            ));
        }
        return Ok(path);
    }
    let parent = input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| ToolError::invalid("el nombre del archivo de entrada no es válido"))?;
    let direct = parent.join(format!("{stem}.{ext}"));
    if same_existing_file(input, &direct) {
        Ok(parent.join(format!("{stem}{suffix}.{ext}")))
    } else {
        Ok(direct)
    }
}

/// Variante de `resolve_output` que siempre usa el sufijo cuando no se indica salida.
pub(crate) fn resolve_output_suffixed(
    input: &Path,
    raw_output: &str,
    ext: &str,
    suffix: &str,
) -> Result<PathBuf, ToolError> {
    if !raw_output.trim().is_empty() {
        return resolve_output(input, raw_output, ext, suffix);
    }
    let parent = input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| ToolError::invalid("el nombre del archivo de entrada no es válido"))?;
    Ok(parent.join(format!("{stem}{suffix}.{ext}")))
}

/// Formato de salida: el de la extensión indicada si es compatible; si no, el de entrada.
pub(crate) fn output_format(input: ImgFormat, raw_output: &str) -> ImgFormat {
    let raw = raw_output.trim();
    if raw.is_empty() {
        return input;
    }
    ImgFormat::from_extension(Path::new(raw)).unwrap_or(input)
}

/// Entero obligatorio con mensaje propio si está vacío.
pub(crate) fn required_integer(
    input: &ToolInput,
    key: &str,
    empty_message: &str,
) -> Result<i64, ToolError> {
    if input.text(key).trim().is_empty() {
        return Err(ToolError::invalid(empty_message));
    }
    input.integer(key)
}

/// Número opcional con valor por defecto y rango validado.
pub(crate) fn optional_number(
    input: &ToolInput,
    key: &str,
    default: f64,
    min: f64,
    max: f64,
    message: &str,
) -> Result<f64, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(default);
    }
    let value = input.number(key)?;
    if !(min..=max).contains(&value) {
        return Err(ToolError::invalid(message));
    }
    Ok(value)
}

/// Entero opcional con valor por defecto y rango validado.
pub(crate) fn optional_integer(
    input: &ToolInput,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
    message: &str,
) -> Result<i64, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(default);
    }
    let value = input.integer(key)?;
    if !(min..=max).contains(&value) {
        return Err(ToolError::invalid(message));
    }
    Ok(value)
}

/// Color HEX de 3 o 6 dígitos con prefijo opcional `#`.
pub(crate) fn parse_hex_color(raw: &str) -> Result<[u8; 3], ToolError> {
    let value = raw.trim().trim_start_matches('#');
    let expanded = if value.len() == 3 {
        value.chars().flat_map(|ch| [ch, ch]).collect::<String>()
    } else {
        value.to_string()
    };
    if expanded.len() != 6 || !expanded.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(ToolError::invalid(
            "color no válido: usa el formato HEX #RRGGBB o #RGB",
        ));
    }
    let parse = |range: std::ops::Range<usize>| -> Result<u8, ToolError> {
        u8::from_str_radix(&expanded[range], 16)
            .map_err(|_| ToolError::invalid("color no válido: usa el formato HEX #RRGGBB o #RGB"))
    };
    Ok([parse(0..2)?, parse(2..4)?, parse(4..6)?])
}

/// Color RGB a texto `#RRGGBB` en mayúsculas.
pub(crate) fn rgb_hex(color: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])
}

/// Convierte a RGB de 8 bits aplanando la transparencia sobre blanco.
pub(crate) fn flatten_rgb8(image: &DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (destination, source) in rgb.pixels_mut().zip(rgba.pixels()) {
        let alpha = u32::from(source[3]);
        let blend = |channel: u8| -> u8 {
            ((u32::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8
        };
        *destination = Rgb([blend(source[0]), blend(source[1]), blend(source[2])]);
    }
    rgb
}

/// Codifica una imagen en el formato indicado; la calidad solo aplica a JPG/WebP.
pub(crate) fn encode_image(
    image: &DynamicImage,
    format: ImgFormat,
    quality: u8,
) -> Result<Vec<u8>, ToolError> {
    let has_alpha = image.color().has_alpha();
    let outcome: Result<Vec<u8>, String> = match format {
        ImgFormat::Png => {
            let mut out = Vec::new();
            let result = {
                let encoder = PngEncoder::new_with_quality(
                    &mut out,
                    CompressionType::Best,
                    PngFilter::Adaptive,
                );
                if has_alpha {
                    let rgba = image.to_rgba8();
                    encoder.write_image(
                        rgba.as_raw(),
                        rgba.width(),
                        rgba.height(),
                        ExtendedColorType::Rgba8,
                    )
                } else {
                    let rgb = image.to_rgb8();
                    encoder.write_image(
                        rgb.as_raw(),
                        rgb.width(),
                        rgb.height(),
                        ExtendedColorType::Rgb8,
                    )
                }
            };
            result.map_err(|error| error.to_string()).map(|()| out)
        }
        ImgFormat::Jpeg => {
            let mut out = Vec::new();
            let rgb = flatten_rgb8(image);
            let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
            encoder
                .encode_image(&rgb)
                .map_err(|error| error.to_string())
                .map(|()| out)
        }
        ImgFormat::WebP => {
            let rgba = image.to_rgba8();
            let encoded = webp::Encoder::from_rgba(rgba.as_raw(), rgba.width(), rgba.height())
                .encode(f32::from(quality));
            Ok(encoded.to_vec())
        }
        ImgFormat::Bmp => {
            let mut out = Vec::new();
            let result = {
                let mut encoder = BmpEncoder::new(&mut out);
                if has_alpha {
                    let rgba = image.to_rgba8();
                    encoder.encode(
                        rgba.as_raw(),
                        rgba.width(),
                        rgba.height(),
                        ExtendedColorType::Rgba8,
                    )
                } else {
                    let rgb = image.to_rgb8();
                    encoder.encode(
                        rgb.as_raw(),
                        rgb.width(),
                        rgb.height(),
                        ExtendedColorType::Rgb8,
                    )
                }
            };
            result.map_err(|error| error.to_string()).map(|()| out)
        }
        ImgFormat::Tiff => {
            // El codificador TIFF exige un destino con Seek.
            let mut cursor = std::io::Cursor::new(Vec::new());
            let result = if has_alpha {
                let rgba = image.to_rgba8();
                TiffEncoder::new(&mut cursor)
                    .write_image(
                        rgba.as_raw(),
                        rgba.width(),
                        rgba.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(|error| error.to_string())
            } else {
                let rgb = image.to_rgb8();
                TiffEncoder::new(&mut cursor)
                    .write_image(
                        rgb.as_raw(),
                        rgb.width(),
                        rgb.height(),
                        ExtendedColorType::Rgb8,
                    )
                    .map_err(|error| error.to_string())
            };
            result.map(|()| cursor.into_inner())
        }
        ImgFormat::Gif => {
            let mut out = Vec::new();
            let result = {
                let rgba = image.to_rgba8();
                let mut encoder = GifEncoder::new(&mut out);
                encoder.encode(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
            };
            result.map_err(|error| error.to_string()).map(|()| out)
        }
    };
    outcome.map_err(|error| ToolError::failed(format!("no se pudo codificar la imagen: {error}")))
}

/// Traduce el filtro de `image` al algoritmo equivalente de `fast_image_resize`.
fn resample_alg(filter: FilterType) -> ResizeAlg {
    match filter {
        FilterType::Nearest => ResizeAlg::Nearest,
        FilterType::Triangle => ResizeAlg::Convolution(ResampleFilter::Bilinear),
        FilterType::CatmullRom => ResizeAlg::Convolution(ResampleFilter::CatmullRom),
        FilterType::Gaussian => ResizeAlg::Convolution(ResampleFilter::Gaussian),
        FilterType::Lanczos3 => ResizeAlg::Convolution(ResampleFilter::Lanczos3),
    }
}

/// Redimensiona con `fast_image_resize` (SIMD) conservando el tipo de color de la imagen.
pub(crate) fn resize_image(
    image: &DynamicImage,
    width: u32,
    height: u32,
    filter: FilterType,
) -> DynamicImage {
    let mut resized = DynamicImage::new(width, height, image.color());
    let options = ResizeOptions::new().resize_alg(resample_alg(filter));
    if Resizer::new().resize(image, &mut resized, &options).is_ok() {
        resized
    } else {
        image.resize_exact(width, height, filter)
    }
}

/// Igual que `resize_image` para imágenes RGBA (iconos, ASCII y lotes).
pub(crate) fn resize_rgba(
    image: &image::RgbaImage,
    width: u32,
    height: u32,
    filter: FilterType,
) -> image::RgbaImage {
    let mut resized = image::RgbaImage::new(width, height);
    let options = ResizeOptions::new().resize_alg(resample_alg(filter));
    if Resizer::new().resize(image, &mut resized, &options).is_ok() {
        resized
    } else {
        image::imageops::resize(image, width, height, filter)
    }
}

/// Recorte cuadrado centrado en RGBA (para iconos).
pub(crate) fn center_square(image: &DynamicImage) -> image::RgbaImage {
    let width = image.width();
    let height = image.height();
    let side = width.min(height).max(1);
    let left = (width - side) / 2;
    let top = (height - side) / 2;
    image.crop_imm(left, top, side, side).to_rgba8()
}

/// Extensiones de imagen admitidas como entrada, en minúsculas.
pub(crate) fn is_supported_extension(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif"
    )
}

/// Reúne las imágenes de entrada de `files_key` (una por línea) o de `folder_key`.
pub(crate) fn collect_image_inputs(
    input: &ToolInput,
    files_key: &str,
    folder_key: &str,
    empty_message: &str,
) -> Result<Vec<PathBuf>, ToolError> {
    let files: Vec<PathBuf> = input
        .text(files_key)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();
    let folder_raw = input.text(folder_key).trim();
    if !files.is_empty() && !folder_raw.is_empty() {
        return Err(ToolError::invalid(
            "indica los archivos o una carpeta, no ambos",
        ));
    }
    if !files.is_empty() {
        for path in &files {
            let metadata = fs::metadata(path).map_err(|error| {
                ToolError::invalid(format!("no se puede leer '{}': {error}", path.display()))
            })?;
            if !metadata.is_file() {
                return Err(ToolError::invalid(format!(
                    "'{}' no es un archivo",
                    path.display()
                )));
            }
        }
        return Ok(files);
    }
    if folder_raw.is_empty() {
        return Err(ToolError::invalid(empty_message));
    }
    let folder = PathBuf::from(folder_raw);
    let metadata = fs::metadata(&folder).map_err(|error| {
        ToolError::invalid(format!(
            "no se puede abrir la carpeta '{}': {error}",
            folder.display()
        ))
    })?;
    if !metadata.is_dir() {
        return Err(ToolError::invalid(format!(
            "'{}' no es una carpeta",
            folder.display()
        )));
    }
    let entries = fs::read_dir(&folder).map_err(|error| {
        ToolError::invalid(format!(
            "no se puede abrir la carpeta '{}': {error}",
            folder.display()
        ))
    })?;
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| ToolError::failed(format!("error al leer la carpeta: {error}")))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let supported = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(is_supported_extension);
        if supported {
            found.push(path);
        }
    }
    found.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    if found.is_empty() {
        return Err(ToolError::invalid(format!(
            "la carpeta '{}' no contiene imágenes compatibles",
            folder.display()
        )));
    }
    Ok(found)
}

/// Carpeta por defecto de una salida: la indicada o la del archivo de entrada.
pub(crate) fn resolve_output_folder(input: &Path, raw_folder: &str) -> PathBuf {
    let raw = raw_folder.trim();
    if !raw.is_empty() {
        return PathBuf::from(raw);
    }
    input
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Registros de opciones de filtro usados por varias herramientas.
pub(crate) const RESIZE_FILTERS: &[Choice] = &[
    Choice {
        value: "lanczos3",
        label_key: "tools.image.resize.opt.lanczos3",
    },
    Choice {
        value: "catmullrom",
        label_key: "tools.image.resize.opt.catmullrom",
    },
    Choice {
        value: "triangle",
        label_key: "tools.image.resize.opt.triangle",
    },
    Choice {
        value: "gaussian",
        label_key: "tools.image.resize.opt.gaussian",
    },
    Choice {
        value: "nearest",
        label_key: "tools.image.resize.opt.nearest",
    },
];

/// Traduce el valor del campo de filtro al filtro de `image`.
pub(crate) fn resize_filter(input: &ToolInput) -> Result<FilterType, ToolError> {
    match input.choice("filter").unwrap_or("lanczos3") {
        "lanczos3" => Ok(FilterType::Lanczos3),
        "catmullrom" => Ok(FilterType::CatmullRom),
        "triangle" => Ok(FilterType::Triangle),
        "gaussian" => Ok(FilterType::Gaussian),
        "nearest" => Ok(FilterType::Nearest),
        other => Err(ToolError::invalid(format!(
            "filtro de escala no válido: {other}"
        ))),
    }
}

#[cfg(test)]
pub(crate) mod test_util {
    use std::path::Path;

    use dux_contracts::tool::{ToolError, ToolInput, ToolOutput};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    use crate::SimpleContext;

    /// Carpeta temporal única por test, gestionada por `tempfile`.
    pub fn temp_dir(name: &str) -> tempfile::TempDir {
        crate::temp_dir(&format!("image-{name}"))
    }

    pub fn path_text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    /// Imagen RGB de prueba con degradado en x, y e índice.
    pub fn gradient_rgb(width: u32, height: u32) -> RgbImage {
        let mut image = RgbImage::new(width, height);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let red = (x * 255 / width.max(1)) as u8;
            let green = (y * 255 / height.max(1)) as u8;
            let blue = ((x + y) * 255 / (width + height).max(1)) as u8;
            *pixel = Rgb([red, green, blue]);
        }
        image
    }

    pub fn save_png(image: &DynamicImage, path: &Path) {
        image.save_with_format(path, ImageFormat::Png).unwrap();
    }

    pub fn save_jpeg(image: &DynamicImage, path: &Path, quality: u8) {
        crate::image::encode_image(image, crate::image::ImgFormat::Jpeg, quality)
            .map(|bytes| std::fs::write(path, bytes).unwrap())
            .unwrap();
    }

    pub fn save_webp(image: &DynamicImage, path: &Path, quality: u8) {
        crate::image::encode_image(image, crate::image::ImgFormat::WebP, quality)
            .map(|bytes| std::fs::write(path, bytes).unwrap())
            .unwrap();
    }

    pub fn gradient_png(path: &Path, width: u32, height: u32) {
        save_png(&DynamicImage::ImageRgb8(gradient_rgb(width, height)), path);
    }

    pub fn gradient_jpeg(path: &Path, width: u32, height: u32, quality: u8) {
        save_jpeg(
            &DynamicImage::ImageRgb8(gradient_rgb(width, height)),
            path,
            quality,
        );
    }

    pub fn solid_png(path: &Path, width: u32, height: u32, color: [u8; 4]) {
        let image = RgbaImage::from_pixel(width, height, Rgba(color));
        save_png(&DynamicImage::ImageRgba8(image), path);
    }

    /// Escribe una imagen a partir de píxeles RGBA en orden de filas.
    pub fn rgba_png(path: &Path, width: u32, height: u32, pixels: &[[u8; 4]]) {
        assert_eq!(pixels.len(), (width * height) as usize);
        let mut image = RgbaImage::new(width, height);
        for (index, pixel) in pixels.iter().enumerate() {
            let x = index as u32 % width;
            let y = index as u32 / width;
            image.put_pixel(x, y, Rgba(*pixel));
        }
        save_png(&DynamicImage::ImageRgba8(image), path);
    }

    pub fn run(
        tool: &dyn dux_contracts::tool::Tool,
        input: ToolInput,
    ) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        tool.run(&input, &ctx)
    }

    pub fn load_rgba(path: &Path) -> RgbaImage {
        image::open(path).unwrap().to_rgba8()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dux_contracts::tool::{Category, FieldKind};

    use super::*;

    fn md_keys() -> BTreeSet<String> {
        include_str!("../../I18N_NEW_IMAGE.md")
            .lines()
            .chain(include_str!("../../I18N_NEW_UX.md").lines())
            .filter_map(|line| line.split_once('='))
            .map(|(key, _)| key.trim().to_string())
            .filter(|key| !key.is_empty() && !key.starts_with('#'))
            .collect()
    }

    #[test]
    fn catalogo_de_imagen_respeta_la_nomenclatura_de_claves() {
        let tools = tools();
        assert_eq!(tools.len(), 20, "herramientas de imagen registradas");
        let mut ids = BTreeSet::new();
        for tool in &tools {
            let descriptor = tool.descriptor();
            assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
            assert!(descriptor.id.starts_with("image."));
            assert_eq!(descriptor.categories, &[Category::Image]);
            assert!(!descriptor.custom_view);
            assert_eq!(
                descriptor.name_key,
                format!("tools.{}.title", descriptor.id)
            );
            assert_eq!(
                descriptor.description_key,
                format!("tools.{}.description", descriptor.id)
            );
            let mut field_keys = BTreeSet::new();
            for field in descriptor.fields {
                assert!(
                    field_keys.insert(field.key),
                    "campo repetido en {}",
                    descriptor.id
                );
                assert_eq!(
                    field.label_key,
                    format!("tools.{}.field.{}", descriptor.id, field.key)
                );
                if let Some(hint) = field.hint_key {
                    assert!(
                        crate::field_aux_key_matches(hint, descriptor.id, field.key, "hint"),
                        "hint fuera de nomenclatura en {}: {hint}",
                        descriptor.id
                    );
                }
                if let Some(placeholder) = field.placeholder_key {
                    assert!(
                        crate::field_aux_key_matches(
                            placeholder,
                            descriptor.id,
                            field.key,
                            "placeholder"
                        ),
                        "placeholder fuera de nomenclatura en {}: {placeholder}",
                        descriptor.id
                    );
                }
                if let FieldKind::Choice(choices) = field.kind {
                    assert!(!choices.is_empty(), "choice vacío en {}", descriptor.id);
                    for choice in choices {
                        assert_eq!(
                            choice.label_key,
                            format!("tools.{}.opt.{}", descriptor.id, choice.value),
                            "opción de {}",
                            descriptor.id
                        );
                    }
                    if let Some(default) = field.default {
                        assert!(
                            choices.iter().any(|choice| choice.value == default),
                            "valor por defecto inválido en {}.{}",
                            descriptor.id,
                            field.key
                        );
                    }
                }
                if let FieldKind::Bool = field.kind
                    && let Some(default) = field.default
                {
                    assert!(matches!(default, "true" | "false"));
                }
            }
        }
        assert_eq!(ids.len(), 20);
    }

    #[test]
    fn claves_i18n_de_imagen_estan_documentadas() {
        let documented = md_keys();
        let mut required = BTreeSet::new();
        required.insert("tools.image.filter.images".to_string());
        required.insert("tools.image.filter.png".to_string());
        required.insert("tools.image.filter.svg".to_string());
        required.insert("tools.image.filter.pdf".to_string());
        required.insert("tools.image.filter.ico".to_string());
        for tool in tools() {
            let descriptor = tool.descriptor();
            required.insert(descriptor.name_key.to_string());
            required.insert(descriptor.description_key.to_string());
            for field in descriptor.fields {
                required.insert(field.label_key.to_string());
                if let Some(hint) = field.hint_key {
                    required.insert(hint.to_string());
                }
                if let Some(placeholder) = field.placeholder_key {
                    required.insert(placeholder.to_string());
                }
                if let FieldKind::Choice(choices) = field.kind {
                    for choice in choices {
                        required.insert(choice.label_key.to_string());
                    }
                }
            }
        }
        required.extend(RUNTIME_KEYS.iter().map(|key| (*key).to_string()));
        let missing: Vec<&String> = required.difference(&documented).collect();
        assert!(missing.is_empty(), "claves sin documentar: {missing:?}");
        for line in include_str!("../../I18N_NEW_IMAGE.md")
            .lines()
            .chain(include_str!("../../I18N_NEW_UX.md").lines())
        {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim().starts_with('#') || key.trim().is_empty() {
                continue;
            }
            let (spanish, english) = value
                .split_once(" | ")
                .unwrap_or_else(|| panic!("clave sin traducción en inglés: {}", key.trim()));
            assert!(
                !spanish.trim().is_empty() && !english.trim().is_empty(),
                "traducción vacía en {}",
                key.trim()
            );
        }
    }

    /// Claves que no cuelgan de un descriptor (salidas, progreso y errores visibles).
    const RUNTIME_KEYS: &[&str] = &[
        "tools.image.compress.out.before",
        "tools.image.compress.out.after",
        "tools.image.compress.out.saved",
        "tools.image.batch_convert.progress",
        "tools.image.batch_convert.out.converted",
        "tools.image.batch_convert.out.failed",
        "tools.image.batch_convert.out.errors",
        "tools.image.remove_background.out.background",
        "tools.image.to_pdf.progress",
        "tools.image.to_pdf.out.pages",
        "tools.image.to_pdf.out.output",
        "tools.image.pdf_extract.progress",
        "tools.image.pdf_extract.out.extracted",
        "tools.image.pdf_extract.out.omitted",
        "tools.image.pdf_extract.out.folder",
        "tools.image.pick_color.out.hex",
        "tools.image.pick_color.out.rgb",
        "tools.image.exif_view.out.format",
        "tools.image.exif_view.out.dimensions",
        "tools.image.exif_view.out.exif",
        "tools.image.exif_view.out.no_exif",
    ];

    #[test]
    fn color_hex_y_rgb() {
        assert_eq!(parse_hex_color("#FF8000").unwrap(), [255, 128, 0]);
        assert_eq!(parse_hex_color("0f8").unwrap(), [0, 255, 136]);
        assert_eq!(parse_hex_color("  #aBcDeF ").unwrap(), [171, 205, 239]);
        assert!(parse_hex_color("").is_err());
        assert!(parse_hex_color("#12").is_err());
        assert!(parse_hex_color("#GGGGGG").is_err());
        assert_eq!(rgb_hex([0, 255, 136]), "#00FF88");
    }

    #[test]
    fn decodificacion_detecta_el_formato_real() {
        let dir = test_util::temp_dir("deteccion");
        let png = dir.path().join("falsa.jpg");
        test_util::gradient_png(&png, 8, 6);
        let (bytes, image, format) = load_image_file(&png).unwrap();
        assert!(!bytes.is_empty());
        assert_eq!(format, ImgFormat::Png);
        assert_eq!((image.width(), image.height()), (8, 6));

        let texto = dir.path().join("texto.png");
        std::fs::write(&texto, b"no soy una imagen").unwrap();
        assert!(matches!(
            load_image_file(&texto),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            load_image_file(&dir.path().join("inexistente.png")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn resolucion_de_salida_con_y_sin_conflicto() {
        let dir = test_util::temp_dir("salida");
        let input = dir.path().join("foto.png");
        std::fs::write(&input, b"x").unwrap();
        // Cambio de extensión: no hay conflicto.
        let converted = resolve_output(&input, "", "jpg", "-convertido").unwrap();
        assert_eq!(converted, dir.path().join("foto.jpg"));
        // Mismo formato: se añade sufijo.
        let same = resolve_output(&input, "", "png", "-recortado").unwrap();
        assert_eq!(same, dir.path().join("foto-recortado.png"));
        // Ruta explícita sin extensión: se añade.
        let explicit = resolve_output(
            &input,
            &dir.path().join("salida").to_string_lossy(),
            "png",
            "-x",
        )
        .unwrap();
        assert_eq!(explicit, dir.path().join("salida.png"));
        // Ruta explícita igual a la entrada: error.
        assert!(matches!(
            resolve_output(&input, &input.to_string_lossy(), "png", "-x"),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn numeros_opcionales_validan_rango() {
        let input = ToolInput::new();
        assert_eq!(
            optional_number(&input, "q", 80.0, 1.0, 100.0, "fuera").unwrap(),
            80.0
        );
        assert_eq!(optional_integer(&input, "n", 3, 0, 10, "fuera").unwrap(), 3);
        let input = ToolInput::new().with("q", "120");
        assert!(matches!(
            optional_number(&input, "q", 80.0, 1.0, 100.0, "fuera"),
            Err(ToolError::Invalid(_))
        ));
        let input = ToolInput::new().with("n", "3.5");
        assert!(matches!(
            optional_integer(&input, "n", 3, 0, 10, "fuera"),
            Err(ToolError::Invalid(_))
        ));
    }
}
