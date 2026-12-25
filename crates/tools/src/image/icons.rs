//! Generadores de favicon e iconos de aplicación.

use std::fs;
use std::path::Path;

use dux_contracts::tool::{
    FieldKind, Tool, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::format::human_bytes;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};

use super::docs::build_ico;
use super::{
    FILTER_IMAGES, ImgFormat, center_square, descriptor, encode_image, load_image_file,
    required_path, resolve_output_folder, write_output,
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

fn listing(files: &[std::path::PathBuf]) -> String {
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
        Ok(ToolOutput::mixed(
            Some(listing(&files)),
            files,
            Some(folder),
        ))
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
        Ok(ToolOutput::mixed(
            Some(listing(&files)),
            files,
            Some(folder),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::test_util::{gradient_png, path_text, run, save_png, temp_dir};
    use std::io::BufReader;

    fn names(files: &[std::path::PathBuf]) -> Vec<String> {
        files
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn favicon_genera_ico_y_png() {
        let dir = temp_dir("favicon");
        let source = dir.path().join("origen.png");
        gradient_png(&source, 64, 32);
        let out = dir.path().join("web");
        let result = run(
            &Favicon,
            ToolInput::new()
                .with("file", path_text(&source))
                .with("output_folder", path_text(&out)),
        )
        .unwrap();
        assert_eq!(result.folder, Some(out.clone()));
        assert_eq!(
            names(&result.files),
            vec![
                "favicon.ico",
                "favicon-16x16.png",
                "favicon-32x32.png",
                "favicon-48x48.png"
            ]
        );
        for (path, size) in result.files[1..].iter().zip([16u32, 32, 48]) {
            let image = image::open(path).unwrap();
            assert_eq!((image.width(), image.height()), (size, size));
        }
        let icon =
            ico::IconDir::read(BufReader::new(fs::File::open(&result.files[0]).unwrap())).unwrap();
        let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
        assert_eq!(sizes, vec![16, 32, 48]);
        let first = icon.entries()[0].decode().unwrap();
        assert_eq!((first.width(), first.height()), (16, 16));
        let text = result.text.unwrap();
        assert!(text.contains("favicon.ico"));
        assert!(text.contains("favicon-48x48.png"));

        // Sin carpeta de salida: junto a la imagen de origen.
        let sub = dir.path().join("sub");
        fs::create_dir_all(&sub).unwrap();
        let local = sub.join("local.png");
        gradient_png(&local, 20, 20);
        let result = run(&Favicon, ToolInput::new().with("file", path_text(&local))).unwrap();
        assert_eq!(result.folder, Some(sub.clone()));
        assert!(sub.join("favicon.ico").exists());

        assert!(matches!(
            run(
                &Favicon,
                ToolInput::new().with("file", path_text(&dir.path().join("no.png")))
            ),
            Err(ToolError::Invalid(_))
        ));
        let falso = dir.path().join("falso.png");
        fs::write(&falso, b"no imagen").unwrap();
        assert!(matches!(
            run(&Favicon, ToolInput::new().with("file", path_text(&falso))),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn iconos_de_aplicacion_generan_png_y_app_ico() {
        let dir = temp_dir("app-icons");
        let source = dir.path().join("marca.png");
        gradient_png(&source, 300, 200);
        let out = dir.path().join("iconos");
        let result = run(
            &AppIcons,
            ToolInput::new()
                .with("file", path_text(&source))
                .with("output_folder", path_text(&out)),
        )
        .unwrap();
        assert_eq!(result.folder, Some(out.clone()));
        let expected_png = [
            "icon-16x16.png",
            "icon-24x24.png",
            "icon-32x32.png",
            "icon-48x48.png",
            "icon-64x64.png",
            "icon-128x128.png",
            "icon-256x256.png",
        ];
        let mut expected = expected_png.to_vec();
        expected.push("app.ico");
        assert_eq!(names(&result.files), expected);
        for (path, size) in result.files[..7].iter().zip(APP_ICON_SIZES) {
            let image = image::open(path).unwrap();
            assert_eq!((image.width(), image.height()), (size, size));
        }
        let ico = &result.files[7];
        assert_eq!(ico.file_name().unwrap(), "app.ico");
        let icon = ico::IconDir::read(BufReader::new(fs::File::open(ico).unwrap())).unwrap();
        let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
        assert_eq!(sizes, vec![16, 24, 32, 48, 64, 128, 256]);
        let largest = icon
            .entries()
            .iter()
            .find(|entry| entry.width() == 256)
            .unwrap()
            .decode()
            .unwrap();
        assert_eq!((largest.width(), largest.height()), (256, 256));
        assert!(result.text.unwrap().contains("app.ico"));

        // Una imagen cuadrada pequeña no debe fallar.
        let small = dir.path().join("pequena.png");
        save_png(&DynamicImage::ImageRgb8(image::RgbImage::new(8, 8)), &small);
        let result = run(
            &AppIcons,
            ToolInput::new()
                .with("file", path_text(&small))
                .with("output_folder", path_text(&dir.path().join("mini"))),
        )
        .unwrap();
        assert_eq!(result.files.len(), 8);

        assert!(matches!(
            run(
                &AppIcons,
                ToolInput::new().with("file", path_text(&dir.path().join("no.png")))
            ),
            Err(ToolError::Invalid(_))
        ));
    }
}
