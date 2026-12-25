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
