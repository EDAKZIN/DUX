//! Conversión, compresión, redimensionado, recorte y conversión por lotes.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::{ResultView, StatItem, StatsView};
use dux_contracts::tool::{
    FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;
use image::DynamicImage;

use super::{
    BATCH_FORMAT_CHOICES, FILTER_IMAGES, FORMAT_CHOICES, ImgFormat, REENCODE_QUALITY,
    RESIZE_FILTERS, decode_image, descriptor, detect_format, dimensions_from_bytes,
    dimensions_from_path, dimensions_text, encode_image, file_item_note, files_view,
    load_image_file, optional_integer, optional_number, output_format, read_input_bytes,
    required_integer, required_path, resize_filter, resolve_output, same_existing_file,
    write_output,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Convert),
        Box::new(Compress),
        Box::new(Resize),
        Box::new(Crop),
        Box::new(BatchConvert),
    ]
}

/// Calidad 1..100 redondeada a entero.
fn quality_value(input: &ToolInput, key: &str, default: u8) -> Result<u8, ToolError> {
    let value = optional_number(
        input,
        key,
        f64::from(default),
        1.0,
        100.0,
        "la calidad debe estar entre 1 y 100",
    )?;
    Ok(value.round() as u8)
}

fn load_single(input: &ToolInput) -> Result<(PathBuf, DynamicImage, ImgFormat), ToolError> {
    let path = required_path(input, "file", "selecciona una imagen")?;
    let (_, image, format) = load_image_file(&path)?;
    Ok((path, image, format))
}

// ---------------------------------------------------------------------------
// Convertir
// ---------------------------------------------------------------------------

struct Convert;

impl Tool for Convert {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.convert", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.convert.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(FORMAT_CHOICES),
                    "tools.image.convert.field.format",
                )
                .default_value("png"),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.image.convert.field.quality",
                )
                .default_value("85")
                .hint("tools.image.convert.field.quality.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.convert.field.output",
                )
                .hint("tools.image.convert.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let original = read_input_bytes(&source)?;
        let source_format = detect_format(&original, &source)?;
        let image = decode_image(&original, &source)?;
        let format = ImgFormat::parse(input.choice("format").unwrap_or("png"))?;
        let quality = quality_value(input, "quality", 85)?;
        let bytes = encode_image(&image, format, quality)?;
        let output = resolve_output(
            &source,
            input.text("output"),
            format.extension(),
            "-convertido",
        )?;
        write_output(&output, &bytes)?;
        let final_size = fs::metadata(&output)
            .map(|meta| meta.len())
            .unwrap_or(bytes.len() as u64);
        let original_size = original.len() as u64;
        let dimensions = dimensions_text(image.width(), image.height());
        let mut format_item = StatItem::new(t("tools.image.exif_view.out.format"), format.name());
        if matches!(format, ImgFormat::Jpeg | ImgFormat::WebP) {
            format_item = format_item.detail(format!(
                "{}: {quality}",
                t("tools.image.convert.field.quality")
            ));
        }
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.image.compress.out.after"), human_bytes(final_size))
                    .detail(format!(
                        "{} → {} · {dimensions}",
                        source_format.name(),
                        format.name()
                    ))
                    .hero(),
                StatItem::new(
                    t("tools.image.compress.out.before"),
                    human_bytes(original_size),
                )
                .detail(format!("{} · {dimensions}", source_format.name())),
                format_item,
            ],
        });
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Comprimir
// ---------------------------------------------------------------------------

struct Compress;

impl Tool for Compress {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.compress", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.compress.field.file",
                )
                .required(),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.image.compress.field.quality",
                )
                .hint("tools.image.compress.field.quality.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.compress.field.output",
                )
                .hint("tools.image.compress.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen")?;
        let original = read_input_bytes(&source)?;
        let format = detect_format(&original, &source)?;
        let compressed = match format {
            ImgFormat::Png => {
                let level = optional_integer(
                    input,
                    "quality",
                    2,
                    0,
                    6,
                    "para PNG el nivel de optimización debe estar entre 0 y 6",
                )? as u8;
                let options = oxipng::Options::from_preset(level);
                let optimized =
                    oxipng::optimize_from_memory(&original, &options).map_err(|error| {
                        ToolError::invalid(format!(
                            "'{}' no es un PNG válido: {error}",
                            source.display()
                        ))
                    })?;
                // Si la recompresión no gana, se conserva el original.
                if optimized.len() < original.len() {
                    optimized
                } else {
                    original.clone()
                }
            }
            ImgFormat::Jpeg | ImgFormat::WebP => {
                let quality = quality_value(input, "quality", 80)?;
                let image = decode_image(&original, &source)?;
                encode_image(&image, format, quality)?
            }
            _ => {
                let image = decode_image(&original, &source)?;
                encode_image(&image, format, REENCODE_QUALITY)?
            }
        };
        let output = resolve_output(
            &source,
            input.text("output"),
            format.extension(),
            "-comprimido",
        )?;
        write_output(&output, &compressed)?;
        let before = original.len() as u64;
        let after = compressed.len() as u64;
        let saved = before as i64 - after as i64;
        let percent = if before == 0 {
            0.0
        } else {
            saved as f64 * 100.0 / before as f64
        };
        let saved_text = if saved >= 0 {
            human_bytes(saved as u64)
        } else {
            format!("-{}", human_bytes(saved.unsigned_abs()))
        };
        let detail = |source_bytes: &[u8]| match dimensions_from_bytes(source_bytes) {
            Some((width, height)) => {
                format!("{} · {}", format.name(), dimensions_text(width, height))
            }
            None => format.name().to_string(),
        };
        let before_detail = detail(&original);
        let after_detail = detail(&compressed);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {saved_text} ({percent:.1}%)",
            t("tools.image.compress.out.before"),
            human_bytes(before),
            t("tools.image.compress.out.after"),
            human_bytes(after),
            t("tools.image.compress.out.saved"),
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.image.compress.out.saved"), format!("{percent:.1}"))
                    .unit("%")
                    .detail(saved_text)
                    .hero(),
                StatItem::new(t("tools.image.compress.out.before"), human_bytes(before))
                    .detail(before_detail),
                StatItem::new(t("tools.image.compress.out.after"), human_bytes(after))
                    .detail(after_detail),
            ],
        });
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Redimensionar
// ---------------------------------------------------------------------------

/// Dimensión positiva leída de un campo entero (1..=30000).
fn dimension_value(input: &ToolInput, key: &str, message: &str) -> Result<u32, ToolError> {
    let value = required_integer(input, key, message)?;
    if !(1..=30000).contains(&value) {
        return Err(ToolError::invalid(message));
    }
    Ok(value as u32)
}

/// Dimensión proporcional redondeada, siempre al menos 1 px.
fn proportional(target: u32, other: u32, base: u32) -> u32 {
    let numerator = u64::from(target) * u64::from(other) + u64::from(base) / 2;
    (numerator / u64::from(base)).max(1) as u32
}

struct Resize;

impl Tool for Resize {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.resize", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.resize.field.file",
                )
                .required(),
                ToolField::new(
                    "width",
                    FieldKind::Integer,
                    "tools.image.resize.field.width",
                )
                .placeholder("tools.image.resize.field.width.placeholder")
                .hint("tools.image.resize.field.width.hint"),
                ToolField::new(
                    "height",
                    FieldKind::Integer,
                    "tools.image.resize.field.height",
                )
                .placeholder("tools.image.resize.field.height.placeholder")
                .hint("tools.image.resize.field.height.hint"),
                ToolField::new(
                    "filter",
                    FieldKind::Choice(RESIZE_FILTERS),
                    "tools.image.resize.field.filter",
                )
                .default_value("lanczos3"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.resize.field.output",
                )
                .hint("tools.image.resize.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let (source, image, format) = load_single(input)?;
        let width_raw = input.text("width").trim();
        let height_raw = input.text("height").trim();
        if width_raw.is_empty() && height_raw.is_empty() {
            return Err(ToolError::invalid("indica el ancho, el alto o ambos"));
        }
        let width = if width_raw.is_empty() {
            None
        } else {
            Some(dimension_value(
                input,
                "width",
                "el ancho debe ser un entero entre 1 y 30000 píxeles",
            )?)
        };
        let height = if height_raw.is_empty() {
            None
        } else {
            Some(dimension_value(
                input,
                "height",
                "el alto debe ser un entero entre 1 y 30000 píxeles",
            )?)
        };
        let (new_width, new_height) = match (width, height) {
            (Some(width), Some(height)) => (width, height),
            (Some(width), None) => (width, proportional(width, image.height(), image.width())),
            (None, Some(height)) => (proportional(height, image.width(), image.height()), height),
            (None, None) => unreachable!("ya se comprobó que falta al menos una dimensión"),
        };
        let filter_value = input.choice("filter").unwrap_or("lanczos3");
        let filter = resize_filter(input)?;
        let filter_label = RESIZE_FILTERS
            .iter()
            .find(|choice| choice.value == filter_value)
            .map(|choice| t(choice.label_key))
            .unwrap_or_else(|| filter_value.to_string());
        let resized = super::resize_image(&image, new_width, new_height, filter);
        let target_format = output_format(format, input.text("output"));
        let bytes = encode_image(&resized, target_format, REENCODE_QUALITY)?;
        let output = resolve_output(
            &source,
            input.text("output"),
            target_format.extension(),
            "-redimensionado",
        )?;
        write_output(&output, &bytes)?;
        let before = format!("{}×{}", image.width(), image.height());
        let after = format!("{new_width}×{new_height}");
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.image.exif_view.out.dimensions"), after)
                    .unit("px")
                    .detail(format!(
                        "{} → {}",
                        dimensions_text(image.width(), image.height()),
                        dimensions_text(new_width, new_height)
                    ))
                    .hero(),
                StatItem::new(t("tools.image.compress.out.before"), before)
                    .unit("px")
                    .detail(if target_format == format {
                        format.name().to_string()
                    } else {
                        format!("{} → {}", format.name(), target_format.name())
                    }),
                StatItem::new(t("tools.image.resize.field.filter"), filter_label),
            ],
        });
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Recortar
// ---------------------------------------------------------------------------

struct Crop;

impl Tool for Crop {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.crop", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.crop.field.file",
                )
                .required(),
                ToolField::new("x", FieldKind::Integer, "tools.image.crop.field.x")
                    .required()
                    .placeholder("tools.image.crop.field.x.placeholder")
                    .hint("tools.image.crop.field.x.hint"),
                ToolField::new("y", FieldKind::Integer, "tools.image.crop.field.y")
                    .required()
                    .placeholder("tools.image.crop.field.y.placeholder")
                    .hint("tools.image.crop.field.y.hint"),
                ToolField::new("width", FieldKind::Integer, "tools.image.crop.field.width")
                    .required()
                    .placeholder("tools.image.crop.field.width.placeholder"),
                ToolField::new(
                    "height",
                    FieldKind::Integer,
                    "tools.image.crop.field.height",
                )
                .required()
                .placeholder("tools.image.crop.field.height.placeholder"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.crop.field.output",
                )
                .hint("tools.image.crop.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let (source, image, format) = load_single(input)?;
        let x = required_integer(input, "x", "indica la coordenada X del recorte")?;
        let y = required_integer(input, "y", "indica la coordenada Y del recorte")?;
        let width = required_integer(input, "width", "indica el ancho del recorte")?;
        let height = required_integer(input, "height", "indica el alto del recorte")?;
        if x < 0 || y < 0 {
            return Err(ToolError::invalid(
                "las coordenadas del recorte no pueden ser negativas",
            ));
        }
        if width <= 0 || height <= 0 {
            return Err(ToolError::invalid(
                "el ancho y el alto del recorte deben ser mayores que 0",
            ));
        }
        let image_width = i64::from(image.width());
        let image_height = i64::from(image.height());
        if x + width > image_width || y + height > image_height {
            return Err(ToolError::invalid(format!(
                "el recorte (x={x}, y={y}, {width}x{height}) se sale de la imagen de {image_width}x{image_height} píxeles"
            )));
        }
        let cropped = image.crop_imm(x as u32, y as u32, width as u32, height as u32);
        let target_format = output_format(format, input.text("output"));
        let bytes = encode_image(&cropped, target_format, REENCODE_QUALITY)?;
        let output = resolve_output(
            &source,
            input.text("output"),
            target_format.extension(),
            "-recortado",
        )?;
        write_output(&output, &bytes)?;
        let view = files_view(vec![file_item_note(
            &output,
            target_format.name(),
            &format!("{width}×{height}"),
        )]);
        Ok(ToolOutput::files(vec![output]).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Conversión por lotes
// ---------------------------------------------------------------------------

struct BatchConvert;

impl Tool for BatchConvert {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.batch_convert", || {
            vec![
                ToolField::new(
                    "files",
                    FieldKind::Files(FILTER_IMAGES),
                    "tools.image.batch_convert.field.files",
                )
                .hint("tools.image.batch_convert.hint.files"),
                ToolField::new(
                    "folder",
                    FieldKind::Folder,
                    "tools.image.batch_convert.field.folder",
                )
                .hint("tools.image.batch_convert.field.folder.hint"),
                ToolField::new(
                    "format",
                    FieldKind::Choice(BATCH_FORMAT_CHOICES),
                    "tools.image.batch_convert.field.format",
                )
                .default_value("jpg"),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.image.batch_convert.field.quality",
                )
                .default_value("85")
                .hint("tools.image.batch_convert.field.quality.hint"),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.image.batch_convert.field.output_folder",
                )
                .hint("tools.image.batch_convert.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let inputs = super::collect_image_inputs(
            input,
            "files",
            "folder",
            "indica los archivos o una carpeta con imágenes",
        )?;
        let format = ImgFormat::parse(input.choice("format").unwrap_or("jpg"))?;
        let quality = quality_value(input, "quality", 85)?;
        let folder_text = input.text("output_folder");
        let explicit_folder = folder_text.trim();
        let total = inputs.len();
        let message = t("tools.image.batch_convert.progress");
        let mut created: Vec<PathBuf> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut used: BTreeSet<String> = BTreeSet::new();
        for (index, source) in inputs.iter().enumerate() {
            if ctx.is_cancelled() {
                remove_created(&created);
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / total as f32, &message);
            match convert_one(source, format, quality, explicit_folder, &mut used) {
                Ok(path) => created.push(path),
                Err(error) => {
                    let name = source
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| source.display().to_string());
                    errors.push(format!("{name}: {error}"));
                }
            }
            ctx.progress((index + 1) as f32 / total as f32, &message);
        }
        if ctx.is_cancelled() {
            remove_created(&created);
            return Err(ToolError::Cancelled);
        }
        ctx.progress(1.0, &message);
        let mut text = format!(
            "{}: {}\n{}: {}",
            t("tools.image.batch_convert.out.converted"),
            created.len(),
            t("tools.image.batch_convert.out.failed"),
            errors.len()
        );
        if !errors.is_empty() {
            text.push_str(&format!(
                "\n{}:\n{}",
                t("tools.image.batch_convert.out.errors"),
                errors.join("\n")
            ));
        }
        let folder = if explicit_folder.is_empty() {
            created
                .first()
                .and_then(|path| path.parent().map(Path::to_path_buf))
        } else {
            Some(PathBuf::from(explicit_folder))
        };
        let view = files_view(
            created
                .iter()
                .map(|path| {
                    let note = dimensions_from_path(path)
                        .map(|(width, height)| dimensions_text(width, height))
                        .unwrap_or_default();
                    file_item_note(path, format.name(), &note)
                })
                .collect(),
        );
        Ok(ToolOutput::mixed(Some(text), created, folder).with_view(view))
    }
}

fn remove_created(created: &[PathBuf]) {
    for path in created {
        let _ = fs::remove_file(path);
    }
}

fn convert_one(
    source: &Path,
    format: ImgFormat,
    quality: u8,
    explicit_folder: &str,
    used: &mut BTreeSet<String>,
) -> Result<PathBuf, ToolError> {
    let (_, image, _) = load_image_file(source)?;
    let bytes = encode_image(&image, format, quality)?;
    let folder = if explicit_folder.is_empty() {
        let parent = source
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        parent.join("convertidos")
    } else {
        PathBuf::from(explicit_folder)
    };
    let stem = source
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| ToolError::invalid("el nombre del archivo de entrada no es válido"))?;
    let extension = format.extension();
    let mut target = folder.join(format!("{stem}.{extension}"));
    if same_existing_file(source, &target) || used.contains(&path_key(&target)) {
        target = folder.join(format!("{stem}-convertido.{extension}"));
    }
    let mut counter = 2;
    while used.contains(&path_key(&target)) {
        target = folder.join(format!("{stem}-convertido-{counter}.{extension}"));
        counter += 1;
    }
    used.insert(path_key(&target));
    write_output(&target, &bytes)?;
    Ok(target)
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

#[cfg(test)]
#[path = "../../tests/unit/image_convert_tests.rs"]
mod tests;
