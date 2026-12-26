//! Extracción geométrica y rasterizado de PDF con PDFium (sidecar propio `pdfium.dll`).

use std::sync::{Mutex, OnceLock};

use dux_contracts::tool::ToolError;
use image::RgbImage;
use pdfium_render::prelude::{PdfFontWeight, PdfRenderConfig, Pdfium};

const MAX_RASTER_SIDE: i32 = 20_000;

fn load_pdfium() -> Result<Mutex<Pdfium>, String> {
    let path = dux_core::sidecars::resolve("pdfium.dll").ok_or_else(|| {
        "no se encontró el sidecar 'pdfium.dll' (ejecuta scripts/fetch-deps.ps1 en desarrollo o comprueba la instalación)".to_string()
    })?;
    let bindings = Pdfium::bind_to_library(&path)
        .map_err(|error| format!("no se pudo cargar '{}': {error}", path.display()))?;
    Ok(Mutex::new(Pdfium::new(bindings)))
}

fn pdfium() -> Result<&'static Mutex<Pdfium>, String> {
    static INSTANCE: OnceLock<Result<Mutex<Pdfium>, String>> = OnceLock::new();
    match INSTANCE.get_or_init(load_pdfium) {
        Ok(mutex) => Ok(mutex),
        Err(message) => Err(message.clone()),
    }
}

/// Rasteriza las páginas indicadas (1-based) a `dpi`; devuelve (nº página, RGB).
pub fn render_pages<F>(
    bytes: &[u8],
    pages: &[u32],
    dpi: u32,
    mut on_page: F,
) -> Result<Vec<(u32, RgbImage)>, ToolError>
where
    F: FnMut(usize, usize) -> Result<(), ToolError>,
{
    let pdfium = pdfium()
        .map_err(|message| ToolError::failed(format!("PDFium no está disponible: {message}")))?;
    let mutex = pdfium
        .lock()
        .map_err(|_| ToolError::failed("PDFium no está disponible (bloqueo interno)"))?;
    let pdfium = &*mutex;
    let document = pdfium.load_pdf_from_byte_slice(bytes, None).map_err(|_| {
        ToolError::failed(
            "PDFium no pudo abrir el PDF (puede estar dañado o protegido con contraseña)",
        )
    })?;
    let page_count = document.pages().len();
    if page_count <= 0 {
        return Err(ToolError::invalid("el PDF no tiene páginas"));
    }
    let scale = f64::from(dpi) / 72.0;
    let total = pages.len();
    let mut rendered = Vec::with_capacity(total);
    for (index, &number) in pages.iter().enumerate() {
        on_page(index, total)?;
        if number == 0 || number > page_count as u32 {
            return Err(ToolError::invalid(format!(
                "la página {number} no existe; el PDF tiene {page_count} páginas"
            )));
        }
        let page = document
            .pages()
            .get(number as i32 - 1)
            .map_err(|_| ToolError::failed(format!("PDFium no pudo cargar la página {number}")))?;
        let width_pt = f64::from(page.width().value);
        let height_pt = f64::from(page.height().value);
        if !(width_pt > 0.0 && height_pt > 0.0) {
            return Err(ToolError::failed(format!(
                "la página {number} tiene un tamaño no válido"
            )));
        }
        let width = (width_pt * scale).round().max(1.0) as i32;
        let height = (height_pt * scale).round().max(1.0) as i32;
        if width > MAX_RASTER_SIDE || height > MAX_RASTER_SIDE {
            return Err(ToolError::invalid(format!(
                "la página {number} a {dpi} ppp supera el tamaño máximo de {MAX_RASTER_SIDE} píxeles por lado"
            )));
        }
        let config = PdfRenderConfig::new().set_fixed_size(width, height);
        let bitmap = page
            .render_with_config(&config)
            .map_err(|_| ToolError::failed(format!("no se pudo renderizar la página {number}")))?;
        let image = bitmap
            .as_image()
            .map_err(|_| {
                ToolError::failed(format!(
                    "PDFium devolvió un búfer no válido para la página {number}"
                ))
            })?
            .to_rgb8();
        rendered.push((number, image));
    }
    Ok(rendered)
}

/// Glifo con geometría en puntos, con el eje y hacia abajo (origen arriba-izquierda).
#[derive(Clone, Debug)]
pub(crate) struct PdfGlyph {
    pub ch: char,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Línea base del texto (`origin_y` de PDFium).
    pub baseline: f32,
    /// Tamaño de fuente efectivo (`scaled_font_size`).
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

/// Página con sus glifos y su tamaño; los espacios se deducen por geometría.
#[derive(Clone, Debug)]
pub(crate) struct PdfRawPage {
    pub number: u32,
    pub width: f32,
    pub height: f32,
    pub glyphs: Vec<PdfGlyph>,
}

fn font_looks_bold(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["bold", "black", "heavy", "demi", "semibold", "extrabold"]
        .iter()
        .any(|token| lower.contains(token))
}

fn font_looks_italic(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["italic", "oblique", "inclined"]
        .iter()
        .any(|token| lower.contains(token))
}

fn weight_is_bold(weight: PdfFontWeight) -> bool {
    match weight {
        PdfFontWeight::Weight600
        | PdfFontWeight::Weight700Bold
        | PdfFontWeight::Weight800
        | PdfFontWeight::Weight900 => true,
        PdfFontWeight::Custom(value) => value >= 600,
        _ => false,
    }
}

/// Extrae los glifos visibles (sin espacios) de las páginas indicadas (1-based).
pub(crate) fn extract_pages<F>(
    bytes: &[u8],
    pages: &[u32],
    on_page: &mut F,
) -> Result<Vec<PdfRawPage>, ToolError>
where
    F: FnMut(usize, usize) -> Result<(), ToolError>,
{
    let pdfium = pdfium()
        .map_err(|message| ToolError::failed(format!("PDFium no está disponible: {message}")))?;
    let mutex = pdfium
        .lock()
        .map_err(|_| ToolError::failed("PDFium no está disponible (bloqueo interno)"))?;
    let pdfium = &*mutex;
    let document = pdfium.load_pdf_from_byte_slice(bytes, None).map_err(|_| {
        ToolError::failed(
            "PDFium no pudo abrir el PDF (puede estar dañado o protegido con contraseña)",
        )
    })?;
    let page_count = document.pages().len();
    if page_count <= 0 {
        return Err(ToolError::invalid("el PDF no tiene páginas"));
    }
    let total = pages.len();
    let mut extracted = Vec::with_capacity(total);
    for (index, &number) in pages.iter().enumerate() {
        on_page(index, total)?;
        if number == 0 || number > page_count as u32 {
            return Err(ToolError::invalid(format!(
                "la página {number} no existe; el PDF tiene {page_count} páginas"
            )));
        }
        let page = document
            .pages()
            .get(number as i32 - 1)
            .map_err(|_| ToolError::failed(format!("PDFium no pudo cargar la página {number}")))?;
        let width = page.width().value;
        let height = page.height().value;
        let mut glyphs = Vec::new();
        if let Ok(text) = page.text() {
            for character in text.chars().iter() {
                let Some(ch) = character.unicode_char() else {
                    continue;
                };
                if ch.is_whitespace() || matches!(ch, '\u{00A0}' | '\u{FEFF}' | '\u{200B}') {
                    continue;
                }
                let Ok(rect) = character.loose_bounds() else {
                    continue;
                };
                let left = rect.left().value;
                let right = rect.right().value;
                if right <= left || !right.is_finite() || !left.is_finite() {
                    continue;
                }
                let top = height - rect.top().value;
                let bottom = height - rect.bottom().value;
                let baseline = character
                    .origin()
                    .map(|(_, y)| height - y.value)
                    .unwrap_or(bottom);
                let scaled = character.scaled_font_size().value;
                let size = if scaled.is_finite() && scaled > 0.5 {
                    scaled
                } else {
                    (bottom - top).abs().max(1.0)
                };
                let font_name = character.font_name();
                let bold = font_looks_bold(&font_name)
                    || character.font_weight().is_some_and(weight_is_bold)
                    || character.font_is_bold_reenforced();
                let italic = font_looks_italic(&font_name) || character.font_is_italic();
                glyphs.push(PdfGlyph {
                    ch,
                    left,
                    right,
                    top,
                    bottom,
                    baseline,
                    size,
                    bold,
                    italic,
                });
            }
        }
        extracted.push(PdfRawPage {
            number,
            width,
            height,
            glyphs,
        });
    }
    Ok(extracted)
}
