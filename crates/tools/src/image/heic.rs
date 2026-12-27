//! Conversor HEIC/HEIF a JPG con el ffmpeg del proyecto y el decodificador de imágenes.
//!
//! ffmpeg (n9.x) demuxa HEIC (contenedor ISO BMFF) y decodifica HEVC; se pide un PNG en un
//! archivo temporal, se valida su cabecera y se transcodifica a JPG con la calidad elegida.
//! Se usa el sidecar propio (`vendor/bin` o `bin/` junto al ejecutable), nunca el del sistema.

use std::fs;
use std::path::Path;

use dux_contracts::tool::{
    FieldKind, FileFilter, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;
use dux_core::logging;
use dux_core::process::{self, CommandSpec, ProcessError};

use super::{
    FILTER_IMAGES, ImgFormat, descriptor, dimensions_text, encode_image, file_item_note,
    files_view, optional_number, read_input_bytes, required_path, resolve_output, write_output,
};

const FILTER_HEIC: &[FileFilter] = &[FileFilter {
    name_key: "tools.image.filter.heic",
    extensions: &["heic", "heif"],
}];

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(HeicToJpg)]
}

/// Error humano (el detalle técnico solo va al log).
fn decode_error(detail: &str) -> ToolError {
    logging::warn(&format!("image.heic_to_jpg: {detail}"));
    ToolError::failed(t("tools.image.heic_to_jpg.error.decode"))
}

fn is_heic_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("heic") || extension.eq_ignore_ascii_case("heif")
        })
}

fn last_line(stderr: &str) -> &str {
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("sin detalles")
}

/// Decodifica el HEIC a los bytes de un PNG usando el ffmpeg del proyecto.
fn decode_heic_to_png(source: &Path, ctx: &dyn ToolRunContext) -> Result<Vec<u8>, ToolError> {
    let ffmpeg = crate::media::ffmpeg::sidecar("ffmpeg").map_err(|error| {
        decode_error(&format!(
            "no se puede convertir '{}': {error}",
            source.display()
        ))
    })?;
    let temp = crate::media::ffmpeg::temp_path("heic", "png");
    let spec = CommandSpec::new(ffmpeg).args([
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
        "-i".to_string(),
        source.to_string_lossy().into_owned(),
        "-map".to_string(),
        "0:v:0".to_string(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-an".to_string(),
        "-sn".to_string(),
        "-f".to_string(),
        "image2".to_string(),
        "-vcodec".to_string(),
        "png".to_string(),
        temp.to_string_lossy().into_owned(),
    ]);
    let cancel = ctx.cancel_token();
    let outcome = match process::run(&spec, &cancel, &mut |_, _| {}) {
        Err(ProcessError::Cancelled) => {
            let _ = fs::remove_file(&temp);
            return Err(ToolError::Cancelled);
        }
        outcome => outcome,
    };
    let decoded = match outcome {
        Ok(output) if output.success => {
            fs::read(&temp).map_err(|error| format!("no se pudo leer el PNG intermedio: {error}"))
        }
        Ok(output) => Err(format!(
            "ffmpeg falló ({:?}): {}",
            output.code,
            last_line(&output.stderr)
        )),
        Err(error) => Err(format!("no se pudo ejecutar ffmpeg: {error}")),
    };
    let _ = fs::remove_file(&temp);
    let png = decoded.map_err(|detail| {
        decode_error(&format!(
            "no se pudo abrir '{}': {detail}",
            source.display()
        ))
    })?;
    if png.len() <= PNG_MAGIC.len() || !png.starts_with(PNG_MAGIC) {
        return Err(decode_error(&format!(
            "'{}' no produjo un PNG válido",
            source.display()
        )));
    }
    Ok(png)
}

/// Transcodifica un PNG a JPG con la calidad indicada; devuelve bytes, ancho y alto.
fn png_to_jpeg(png: &[u8], quality: u8) -> Result<(Vec<u8>, u32, u32), String> {
    if png.len() <= PNG_MAGIC.len() || !png.starts_with(PNG_MAGIC) {
        return Err("los datos no son un PNG válido".to_string());
    }
    let image = image::load_from_memory(png)
        .map_err(|error| format!("PNG intermedio no válido: {error}"))?;
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return Err("la imagen está vacía".to_string());
    }
    let bytes = encode_image(&image, ImgFormat::Jpeg, quality.clamp(1, 100))
        .map_err(|error| error.to_string())?;
    Ok((bytes, width, height))
}

struct HeicToJpg;

impl Tool for HeicToJpg {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("image.heic_to_jpg", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_HEIC),
                    "tools.image.heic_to_jpg.field.file",
                )
                .required(),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.image.heic_to_jpg.field.quality",
                )
                .default_value("90")
                .hint("tools.image.heic_to_jpg.field.quality.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_IMAGES),
                    "tools.image.heic_to_jpg.field.output",
                )
                .hint("tools.image.heic_to_jpg.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen HEIC")?;
        if !is_heic_extension(&source) {
            return Err(ToolError::invalid(
                "selecciona un archivo HEIC o HEIF (.heic, .heif)",
            ));
        }
        read_input_bytes(&source)?;
        let quality = optional_number(
            input,
            "quality",
            90.0,
            1.0,
            100.0,
            "la calidad debe estar entre 1 y 100",
        )?
        .round() as u8;
        let output = resolve_output(&source, input.text("output"), "jpg", "-convertido")?;
        let png = decode_heic_to_png(&source, ctx)?;
        let (bytes, width, height) = png_to_jpeg(&png, quality).map_err(|detail| {
            decode_error(&format!(
                "no se pudo convertir el PNG de '{}': {detail}",
                source.display()
            ))
        })?;
        write_output(&output, &bytes)?;
        let view = files_view(vec![file_item_note(
            &output,
            "JPG",
            &dimensions_text(width, height),
        )]);
        let text = format!(
            "{}: {}",
            t("tools.image.heic_to_jpg.out.saved"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/image_heic_tests.rs"]
mod tests;
