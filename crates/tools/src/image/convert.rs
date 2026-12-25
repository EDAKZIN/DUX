//! Conversión, compresión, redimensionado, recorte y conversión por lotes.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::tool::{
    FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;
use image::DynamicImage;

use super::{
    BATCH_FORMAT_CHOICES, FILTER_IMAGES, FORMAT_CHOICES, ImgFormat, REENCODE_QUALITY,
    RESIZE_FILTERS, decode_image, descriptor, detect_format, encode_image, load_image_file,
    optional_integer, optional_number, output_format, read_input_bytes, required_integer,
    required_path, resize_filter, resolve_output, same_existing_file, write_output,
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
        let (source, image, _) = load_single(input)?;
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
        Ok(ToolOutput::files(vec![output]))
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
        let text = format!(
            "{}: {}\n{}: {}\n{}: {saved_text} ({percent:.1}%)",
            t("tools.image.compress.out.before"),
            human_bytes(before),
            t("tools.image.compress.out.after"),
            human_bytes(after),
            t("tools.image.compress.out.saved"),
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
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
        let filter = resize_filter(input)?;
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
        Ok(ToolOutput::files(vec![output]))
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
        Ok(ToolOutput::files(vec![output]))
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
        Ok(ToolOutput::mixed(Some(text), created, folder))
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
mod tests {
    use super::*;
    use crate::SimpleContext;
    use crate::image::test_util::{
        gradient_jpeg, gradient_png, load_rgba, path_text, rgba_png, run, temp_dir,
    };
    use dux_contracts::tool::Tool;
    use image::GenericImageView;

    fn tool_input(path: &Path) -> ToolInput {
        ToolInput::new().with("file", path_text(path))
    }

    #[test]
    fn convertir_a_jpg_webp_gif_y_png() {
        let dir = temp_dir("convert");
        let png = dir.path().join("foto.png");
        gradient_png(&png, 40, 30);

        let result = run(
            &Convert,
            tool_input(&png).with("format", "jpg").with("quality", "80"),
        )
        .unwrap();
        let jpg = dir.path().join("foto.jpg");
        assert_eq!(result.files, vec![jpg.clone()]);
        let decoded = image::open(&jpg).unwrap();
        assert_eq!(decoded.dimensions(), (40, 30));

        let result = run(
            &Convert,
            tool_input(&png)
                .with("format", "webp")
                .with("quality", "70"),
        )
        .unwrap();
        let webp = dir.path().join("foto.webp");
        assert_eq!(result.files, vec![webp.clone()]);
        let bytes = fs::read(&webp).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WEBP");
        assert_eq!(image::open(&webp).unwrap().dimensions(), (40, 30));

        let gif = run(&Convert, tool_input(&png).with("format", "gif")).unwrap();
        assert_eq!(gif.files, vec![dir.path().join("foto.gif")]);

        // Mismo formato por defecto: se añade sufijo para no pisar la entrada.
        let same = run(&Convert, tool_input(&png).with("format", "png")).unwrap();
        assert_eq!(same.files, vec![dir.path().join("foto-convertido.png")]);

        // Salida explícita sin extensión: se añade la del formato.
        let custom = run(
            &Convert,
            tool_input(&png)
                .with("format", "bmp")
                .with("output", path_text(&dir.path().join("copia"))),
        )
        .unwrap();
        assert_eq!(custom.files, vec![dir.path().join("copia.bmp")]);
    }

    #[test]
    fn convertir_errores_de_entrada() {
        let dir = temp_dir("convert-errores");
        let png = dir.path().join("foto.png");
        gradient_png(&png, 8, 8);
        assert!(matches!(
            run(&Convert, tool_input(&png).with("format", "avif")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &Convert,
                tool_input(&png).with("format", "jpg").with("quality", "0")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &Convert,
                tool_input(&png)
                    .with("format", "jpg")
                    .with("quality", "101")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Convert, ToolInput::new().with("format", "png")),
            Err(ToolError::Invalid(_))
        ));
        let missing = dir.path().join("no-existe.png");
        assert!(matches!(
            run(&Convert, tool_input(&missing)),
            Err(ToolError::Invalid(_))
        ));
        let fake = dir.path().join("falso.png");
        fs::write(&fake, b"esto no es una imagen").unwrap();
        assert!(matches!(
            run(&Convert, tool_input(&fake)),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn comprimir_jpg_png_y_errores() {
        let dir = temp_dir("compress");
        let jpg = dir.path().join("grande.jpg");
        gradient_jpeg(&jpg, 160, 120, 96);
        let before = fs::metadata(&jpg).unwrap().len();
        let result = run(&Compress, tool_input(&jpg).with("quality", "30")).unwrap();
        let compressed = dir.path().join("grande-comprimido.jpg");
        assert_eq!(result.files, vec![compressed.clone()]);
        let after = fs::metadata(&compressed).unwrap().len();
        assert!(after < before, "jpg comprimido: {after} < {before}");
        let text = result.text.unwrap();
        assert!(text.contains(&t("tools.image.compress.out.before")));
        assert!(text.contains(&t("tools.image.compress.out.after")));
        assert!(text.contains(&t("tools.image.compress.out.saved")));
        assert_eq!(image::open(&compressed).unwrap().dimensions(), (160, 120));

        // PNG sin pérdida: nivel por defecto y salida junto al original.
        let png = dir.path().join("grafico.png");
        gradient_png(&png, 64, 48);
        let result = run(&Compress, tool_input(&png)).unwrap();
        let optimized = dir.path().join("grafico-comprimido.png");
        assert_eq!(result.files, vec![optimized.clone()]);
        assert_eq!(image::open(&optimized).unwrap().dimensions(), (64, 48));
        let level_ok = run(&Compress, tool_input(&png).with("quality", "0")).unwrap();
        assert!(dir.path().join("grafico-comprimido.png").exists());
        assert_eq!(level_ok.files.len(), 1);
        assert!(matches!(
            run(&Compress, tool_input(&png).with("quality", "7")),
            Err(ToolError::Invalid(_))
        ));

        // WebP con pérdida.
        let webp = dir.path().join("foto.webp");
        gradient_png(&png, 40, 40);
        run(
            &Convert,
            tool_input(&png)
                .with("format", "webp")
                .with("output", path_text(&webp)),
        )
        .unwrap();
        let compressed_webp = run(&Compress, tool_input(&webp).with("quality", "40")).unwrap();
        assert_eq!(
            compressed_webp.files,
            vec![dir.path().join("foto-comprimido.webp")]
        );
        assert_eq!(
            image::open(dir.path().join("foto-comprimido.webp"))
                .unwrap()
                .dimensions(),
            (40, 40)
        );

        assert!(matches!(
            run(&Compress, tool_input(&jpg).with("quality", "0")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Compress, tool_input(&jpg).with("quality", "101")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Compress, tool_input(&dir.path().join("falta.jpg"))),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn redimensionar_con_y_sin_proporcion() {
        let dir = temp_dir("resize");
        let png = dir.path().join("foto.png");
        gradient_png(&png, 80, 40);

        let only_width = run(&Resize, tool_input(&png).with("width", "40")).unwrap();
        let out = dir.path().join("foto-redimensionado.png");
        assert_eq!(only_width.files, vec![out.clone()]);
        assert_eq!(image::open(&out).unwrap().dimensions(), (40, 20));

        let only_height = run(
            &Resize,
            tool_input(&png)
                .with("height", "10")
                .with("output", path_text(&dir.path().join("alto.png"))),
        )
        .unwrap();
        assert_eq!(only_height.files, vec![dir.path().join("alto.png")]);
        assert_eq!(
            image::open(dir.path().join("alto.png"))
                .unwrap()
                .dimensions(),
            (20, 10)
        );

        let both = run(
            &Resize,
            tool_input(&png)
                .with("width", "30")
                .with("height", "50")
                .with("filter", "nearest")
                .with("output", path_text(&dir.path().join("exacto.png"))),
        )
        .unwrap();
        assert_eq!(both.files, vec![dir.path().join("exacto.png")]);
        assert_eq!(
            image::open(dir.path().join("exacto.png"))
                .unwrap()
                .dimensions(),
            (30, 50)
        );

        for input in [
            tool_input(&png),
            tool_input(&png).with("width", "0"),
            tool_input(&png).with("height", "-3"),
            tool_input(&png)
                .with("width", "40")
                .with("filter", "bicubic"),
            tool_input(&png).with("width", "abc"),
        ] {
            assert!(
                matches!(run(&Resize, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
        assert!(matches!(
            run(
                &Resize,
                tool_input(&dir.path().join("no.png")).with("width", "10")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn redimensionar_conserva_el_color_de_una_imagen_solida() {
        let dir = temp_dir("resize-solida");
        let png = dir.path().join("rojo.png");
        rgba_png(&png, 12, 12, &[[220, 30, 40, 255]; 144]);
        for filter in ["nearest", "lanczos3", "triangle"] {
            let out = dir.path().join(format!("rojo-{filter}.png"));
            run(
                &Resize,
                tool_input(&png)
                    .with("width", "6")
                    .with("height", "6")
                    .with("filter", filter)
                    .with("output", path_text(&out)),
            )
            .unwrap();
            let resized = load_rgba(&out);
            assert_eq!((resized.width(), resized.height()), (6, 6));
            for pixel in resized.pixels() {
                assert_eq!(pixel.0, [220, 30, 40, 255], "filtro {filter}");
            }
        }
    }

    #[test]
    fn recortar_y_validar_limites() {
        let dir = temp_dir("crop");
        let png = dir.path().join("foto.png");
        let mut pixels = Vec::new();
        for y in 0..4u8 {
            for x in 0..4u8 {
                pixels.push([x * 10, y * 10, 0, 255]);
            }
        }
        rgba_png(&png, 4, 4, &pixels);
        let result = run(
            &Crop,
            tool_input(&png)
                .with("x", "1")
                .with("y", "1")
                .with("width", "2")
                .with("height", "2"),
        )
        .unwrap();
        let out = dir.path().join("foto-recortado.png");
        assert_eq!(result.files, vec![out.clone()]);
        let cropped = load_rgba(&out);
        assert_eq!((cropped.width(), cropped.height()), (2, 2));
        assert_eq!(cropped.get_pixel(0, 0).0, [10, 10, 0, 255]);
        assert_eq!(cropped.get_pixel(1, 1).0, [20, 20, 0, 255]);

        let base = || {
            tool_input(&png)
                .with("x", "0")
                .with("y", "0")
                .with("width", "4")
                .with("height", "4")
        };
        // Justo en el borde superior izquierdo cabe entero.
        assert!(run(&Crop, base()).is_ok());
        let cases = [
            base().with("x", "3").with("width", "2"),
            base().with("y", "3").with("height", "2"),
            base().with("height", "5"),
            base().with("x", "-1"),
            base().with("width", "0"),
            base().with("height", "-2"),
            base().with("x", "abc"),
            tool_input(&png).with("x", "0"),
        ];
        for input in cases {
            assert!(
                matches!(run(&Crop, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
        let error = run(&Crop, base().with("width", "9")).unwrap_err();
        assert!(
            matches!(error, ToolError::Invalid(message) if message.contains("se sale de la imagen"))
        );
        assert!(matches!(
            run(
                &Crop,
                tool_input(&dir.path().join("no.png"))
                    .with("x", "0")
                    .with("y", "0")
                    .with("width", "1")
                    .with("height", "1")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn lote_por_carpeta_y_por_lista() {
        let dir = temp_dir("batch");
        let folder = dir.path().join("lote");
        fs::create_dir_all(&folder).unwrap();
        gradient_png(&folder.join("b.png"), 20, 10);
        gradient_png(&folder.join("a.png"), 16, 12);
        fs::write(folder.join("nota.txt"), b"no es imagen").unwrap();

        let result = run(
            &BatchConvert,
            ToolInput::new()
                .with("folder", path_text(&folder))
                .with("format", "jpg"),
        )
        .unwrap();
        let converted = folder.join("convertidos");
        assert_eq!(
            result.files,
            vec![converted.join("a.jpg"), converted.join("b.jpg")]
        );
        assert_eq!(result.folder, Some(converted.clone()));
        assert_eq!(
            image::open(converted.join("a.jpg")).unwrap().dimensions(),
            (16, 12)
        );
        let text = result.text.unwrap();
        assert!(text.contains(&format!(
            "{}: 2",
            t("tools.image.batch_convert.out.converted")
        )));
        assert!(text.contains(&format!("{}: 0", t("tools.image.batch_convert.out.failed"))));

        // Lista explícita (un archivo por línea) con carpeta de salida propia.
        let salida = dir.path().join("salida");
        let list = format!(
            "{}\n{}\n",
            path_text(&folder.join("a.png")),
            path_text(&folder.join("b.png"))
        );
        let result = run(
            &BatchConvert,
            ToolInput::new()
                .with("files", list)
                .with("format", "webp")
                .with("quality", "60")
                .with("output_folder", path_text(&salida)),
        )
        .unwrap();
        assert_eq!(result.files.len(), 2);
        assert!(salida.join("a.webp").exists() && salida.join("b.webp").exists());
        assert_eq!(result.folder, Some(salida.clone()));
    }

    #[test]
    fn lote_progreso_errores_y_cancelacion() {
        let dir = temp_dir("batch-extra");
        let good = dir.path().join("buena.png");
        gradient_png(&good, 12, 12);
        let bad = dir.path().join("mala.png");
        fs::write(&bad, "contenido inválido").unwrap();
        let out = dir.path().join("out");
        let list = format!("{}\n{}", path_text(&good), path_text(&bad));
        let input = ToolInput::new()
            .with("files", list)
            .with("format", "jpg")
            .with("output_folder", path_text(&out));
        let ctx = SimpleContext::new(dir.path());
        let output = BatchConvert.run(&input, &ctx).unwrap();
        assert_eq!(output.files, vec![out.join("buena.jpg")]);
        assert!(!out.join("mala.jpg").exists());
        let text = output.text.unwrap();
        assert!(text.contains(&format!(
            "{}: 1",
            t("tools.image.batch_convert.out.converted")
        )));
        assert!(text.contains(&format!("{}: 1", t("tools.image.batch_convert.out.failed"))));
        assert!(text.contains("mala.png"));
        let events = ctx.events();
        assert!(events.len() >= 2);
        assert_eq!(events.last().unwrap().fraction, Some(1.0));

        // Pre-cancelado: no se crea nada.
        let out_cancel = dir.path().join("cancelado");
        let input_cancel = ToolInput::new()
            .with("files", path_text(&good))
            .with("format", "jpg")
            .with("output_folder", path_text(&out_cancel));
        let ctx = SimpleContext::new(dir.path());
        ctx.cancel_token().cancel();
        assert!(matches!(
            BatchConvert.run(&input_cancel, &ctx),
            Err(ToolError::Cancelled)
        ));
        assert!(!out_cancel.join("buena.jpg").exists());

        // Entradas inválidas.
        let empty = dir.path().join("vacia");
        fs::create_dir_all(&empty).unwrap();
        fs::write(empty.join("uno.txt"), b"x").unwrap();
        for input in [
            ToolInput::new().with("format", "jpg"),
            ToolInput::new()
                .with("files", path_text(&good))
                .with("folder", path_text(dir.path()))
                .with("format", "jpg"),
            ToolInput::new()
                .with("folder", path_text(&empty))
                .with("format", "jpg"),
            ToolInput::new()
                .with("files", path_text(&good))
                .with("format", "heic"),
            ToolInput::new()
                .with("files", path_text(&good))
                .with("format", "jpg")
                .with("quality", "150"),
            ToolInput::new()
                .with("folder", path_text(&dir.path().join("no-existe")))
                .with("format", "jpg"),
        ] {
            assert!(
                matches!(run(&BatchConvert, input), Err(ToolError::Invalid(_))),
                "debía fallar"
            );
        }
    }
}
