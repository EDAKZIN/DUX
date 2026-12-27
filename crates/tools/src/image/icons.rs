//! Generadores de favicon e iconos de aplicación.

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::FileItemView;
use dux_contracts::tool::{
    FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::format::human_bytes;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

use super::docs::build_ico;
use super::{
    FILTER_IMAGES, ImgFormat, center_square, descriptor, dimensions_from_path, dimensions_text,
    encode_image, file_item_note, file_kind, files_view, load_image_file, required_path,
    resolve_output_folder, write_output,
};

const FAVICON_SIZES: [u32; 3] = [16, 32, 48];
const APP_ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(Favicon), Box::new(AppIcons)]
}

fn write_folder(folder: &Path) -> Result<(), ToolError> {
    fs::create_dir_all(folder).map_err(|error| {
        ToolError::failed(format!(
            "no se pudo crear la carpeta '{}': {error}",
            folder.display()
        ))
    })
}

/// PNG cuadrado redimensionado con alta calidad.
fn square_png(square: &RgbaImage, size: u32) -> Result<Vec<u8>, ToolError> {
    let resized = super::resize_rgba(square, size, size, FilterType::Lanczos3);
    encode_image(&DynamicImage::ImageRgba8(resized), ImgFormat::Png, 85)
}

fn listing(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|path| {
            let size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            format!("{name} ({})", human_bytes(size))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Filas de salida de iconos: el ICO muestra sus tamaños y cada PNG sus dimensiones.
fn icon_items(files: &[PathBuf], ico_sizes: &[u32]) -> Vec<FileItemView> {
    let ico_note = format!(
        "{} px",
        ico_sizes
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    files
        .iter()
        .map(|path| {
            let kind = file_kind(path);
            let note = if kind == "ICO" {
                ico_note.clone()
            } else {
                dimensions_from_path(path)
                    .map(|(width, height)| dimensions_text(width, height))
                    .unwrap_or_default()
            };
            file_item_note(path, &kind, &note)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Favicon
// ---------------------------------------------------------------------------

struct Favicon;

impl Tool for Favicon {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.favicon", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.favicon.field.file",
                )
                .required(),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.image.favicon.field.output_folder",
                )
                .hint("tools.image.favicon.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen de origen")?;
        let (_, image, _) = load_image_file(&source)?;
        let folder = resolve_output_folder(&source, input.text("output_folder"));
        write_folder(&folder)?;
        let square = center_square(&image);
        let mut files = Vec::with_capacity(4);

        let ico_bytes = build_ico(&square, &FAVICON_SIZES)?;
        let ico_path = folder.join("favicon.ico");
        write_output(&ico_path, &ico_bytes)?;
        files.push(ico_path);
        for size in FAVICON_SIZES {
            let path = folder.join(format!("favicon-{size}x{size}.png"));
            write_output(&path, &square_png(&square, size)?)?;
            files.push(path);
        }
        let view = files_view(icon_items(&files, &FAVICON_SIZES));
        Ok(ToolOutput::mixed(Some(listing(&files)), files, Some(folder)).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Iconos de aplicación
// ---------------------------------------------------------------------------

struct AppIcons;

impl Tool for AppIcons {
    fn descriptor(&self) -> super::ToolDescriptor {
        descriptor!("image.app_icons", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_IMAGES),
                    "tools.image.app_icons.field.file",
                )
                .required(),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.image.app_icons.field.output_folder",
                )
                .hint("tools.image.app_icons.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona una imagen de origen")?;
        let (_, image, _) = load_image_file(&source)?;
        let folder = resolve_output_folder(&source, input.text("output_folder"));
        write_folder(&folder)?;
        let square = center_square(&image);
        let mut files = Vec::with_capacity(8);
        for size in APP_ICON_SIZES {
            let path = folder.join(format!("icon-{size}x{size}.png"));
            write_output(&path, &square_png(&square, size)?)?;
            files.push(path);
        }
        let ico_bytes = build_ico(&square, &APP_ICON_SIZES)?;
        let ico_path = folder.join("app.ico");
        write_output(&ico_path, &ico_bytes)?;
        files.push(ico_path);
        let view = files_view(icon_items(&files, &APP_ICON_SIZES));
        Ok(ToolOutput::mixed(Some(listing(&files)), files, Some(folder)).with_view(view))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/image_icons_tests.rs"]
mod tests;
