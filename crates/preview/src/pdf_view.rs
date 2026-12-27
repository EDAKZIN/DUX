//! Modo PDF: vista única de organización de páginas con miniaturas, arrastrar y soltar
//! para reordenar, clic para excluir/incluir, giro por página y contador de selección.

use std::collections::HashSet;
use std::io::Cursor;

use dux_ui::kit::{self, BannerKind};
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::{Rgba, Theme};
use image::{DynamicImage, ImageFormat, RgbaImage};
use pdfium_render::prelude::{PdfRenderConfig, Pdfium, PdfiumError};

use crate::common::{self, draw_button, fit_text, tr, tr_args};
use crate::{PreviewRequest, PreviewValues};

/// Máximo de páginas que se renderizan al abrir (las demás no se muestran).
pub const MAX_PDF_PAGES: usize = 60;
const THUMB_MAX_W: f32 = 160.0;
const THUMB_MAX_H: f32 = 220.0;
const CELL_W: f32 = 172.0;
/// Alto de la tarjeta de página: con dos filas a 1000×640 no se corta ninguna fila.
const CELL_H: f32 = 208.0;
const GRID_GAP: f32 = 10.0;
const THUMB_BOX_W: f32 = 146.0;
const THUMB_BOX_H: f32 = 144.0;
const SCROLL_GUTTER: f32 = 14.0;
/// Distancia mínima del puntero para empezar a arrastrar una página.
const DRAG_THRESHOLD: f32 = 5.0;
/// Franja junto a los bordes de la rejilla donde el arrastre hace autoscroll.
const AUTOSCROLL_EDGE: f32 = 26.0;
const AUTOSCROLL_MAX: f32 = 28.0;

pub const PDF_PAGE: &str = "preview.pdf.page";
pub const PDF_ROTATE: &str = "preview.pdf.rotate";
/// Botón para excluir una página incluida o volver a incluir una excluida.
pub const PDF_EXCLUDE: &str = "preview.pdf.exclude";
pub const PDF_ALL: &str = "preview.pdf.all";
pub const PDF_NONE: &str = "preview.pdf.none";

/// Miniatura de una página: RGBA original para rotar sin perder calidad y su PNG ya rotado.
#[derive(Clone, Debug)]
pub struct PageThumb {
    rgba: RgbaImage,
    png: Vec<u8>,
    w: u32,
    h: u32,
    /// Cuartos de vuelta en sentido horario (0..=3).
    rot: u8,
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(cursor.into_inner())
}

/// Rota la imagen `quarter` cuartos de vuelta en sentido horario y la codifica como PNG.
pub fn rotate_png(rgba: &RgbaImage, quarter: u8) -> Result<Vec<u8>, String> {
    let rotated = match quarter % 4 {
        0 => rgba.clone(),
        1 => image::imageops::rotate90(rgba),
        2 => image::imageops::rotate180(rgba),
        _ => image::imageops::rotate270(rgba),
    };
    encode_png(&rotated)
}

/// Aplana el alfa sobre blanco (PDFium puede devolver fondo transparente).
pub fn flatten_on_white(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(w, h);
    for (dst, px) in out.pixels_mut().zip(src.pixels()) {
        let alpha = px[3] as u32;
        let blend = |c: u8| -> u8 { ((c as u32 * alpha + 255 * (255 - alpha) + 127) / 255) as u8 };
        *dst = image::Rgba([blend(px[0]), blend(px[1]), blend(px[2]), 255]);
    }
    out
}

impl PageThumb {
    pub fn new(rgba: RgbaImage) -> Result<Self, String> {
        let (w, h) = rgba.dimensions();
        let png = encode_png(&rgba)?;
        Ok(Self {
            rgba,
            png,
            w,
            h,
            rot: 0,
        })
    }

    pub fn width(&self) -> u32 {
        self.w
    }

    pub fn height(&self) -> u32 {
        self.h
    }

    pub fn rotation(&self) -> u8 {
        self.rot
    }

    pub fn png(&self) -> &[u8] {
        &self.png
    }

    /// Gira la página 90° en sentido horario y regenera el PNG rotado.
    pub fn rotate(&mut self) {
        let next = (self.rot + 1) % 4;
        if let Ok(png) = rotate_png(&self.rgba, next) {
            self.rot = next;
            self.png = png;
        }
    }
}

/// Limpia una lista de páginas: índices 0-based válidos, sin duplicados y en su orden.
pub fn sanitize_pages(pages: &[usize], total: usize) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for &page in pages {
        if page < total && seen.insert(page) {
            out.push(page);
        }
    }
    out
}

/// Carga PDFium desde el sidecar del proyecto o reutiliza los bindings globales si otra
/// parte del proceso (por ejemplo las herramientas PDF) ya lo inicializó.
pub(crate) fn load_pdfium() -> Result<Pdfium, String> {
    let library = dux_core::sidecars::resolve("pdfium.dll").ok_or_else(|| {
        tr(
            "preview.error.pdfium_missing",
            "No se pudo abrir el PDF: falta el componente PDFium del proyecto (pdfium.dll).",
        )
    })?;
    match Pdfium::bind_to_library(&library) {
        Ok(bindings) => Ok(Pdfium::new(bindings)),
        // `pdfium-render` guarda los bindings en un estático del proceso. En ese caso
        // `Pdfium::default()` detecta que ya existen y los reutiliza sin tocar el disco.
        Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Ok(Pdfium::default()),
        Err(error) => Err(tr_args(
            "preview.error.pdfium_load",
            "No se pudo abrir el PDF: fallo al cargar PDFium ({detail}).",
            &[("detail", &error.to_string())],
        )),
    }
}

/// Número de páginas de un PDF (solo lee el documento; no renderiza miniaturas).
/// Si falla deja el detalle en el log y devuelve un aviso corto para el usuario.
pub fn page_count(path: &std::path::Path) -> Result<usize, String> {
    let result: Result<usize, String> = (|| -> Result<usize, String> {
        let bytes = std::fs::read(path).map_err(|error| {
            tr_args(
                "preview.error.pdf_read",
                "No se pudo leer el archivo PDF «{name}»: {detail}",
                &[
                    ("name", &common::file_name(path)),
                    ("detail", &error.to_string()),
                ],
            )
        })?;
        let pdfium = load_pdfium()?;
        let document = pdfium.load_pdf_from_byte_slice(&bytes, None).map_err(|_| {
            tr(
                "preview.error.pdf_open",
                "No se pudo abrir el PDF (puede estar dañado o protegido con contraseña).",
            )
        })?;
        Ok(document.pages().len().max(0) as usize)
    })();
    result.map_err(|detail| {
        common::log_detail(&format!("contar páginas de {}", path.display()), &detail);
        tr("preview.error.open_pdf", "No se pudo abrir el PDF.")
    })
}

/// Renderiza una página de `document` ajustada a `max_w`×`max_h` píxeles y la aplana
/// sobre blanco.
pub(crate) fn render_page_thumb(
    document: &pdfium_render::prelude::PdfDocument<'_>,
    index: usize,
    max_w: f32,
    max_h: f32,
) -> Result<PageThumb, String> {
    let number = index + 1;
    let page = document.pages().get(index as i32).map_err(|_| {
        tr_args(
            "preview.error.pdf_page",
            "No se pudo cargar la página {page} del PDF.",
            &[("page", &number.to_string())],
        )
    })?;
    let width_pt = f64::from(page.width().value);
    let height_pt = f64::from(page.height().value);
    if !(width_pt > 0.0 && height_pt > 0.0 && width_pt.is_finite() && height_pt.is_finite()) {
        return Err(tr_args(
            "preview.error.pdf_page",
            "No se pudo cargar la página {page} del PDF.",
            &[("page", &number.to_string())],
        ));
    }
    let scale = (f64::from(max_w) / width_pt).min(f64::from(max_h) / height_pt);
    let width = (width_pt * scale).round().max(1.0) as i32;
    let height = (height_pt * scale).round().max(1.0) as i32;
    let config = PdfRenderConfig::new().set_fixed_size(width, height);
    let bitmap = page.render_with_config(&config).map_err(|_| {
        tr_args(
            "preview.error.pdf_render",
            "No se pudo renderizar la página {page} del PDF.",
            &[("page", &number.to_string())],
        )
    })?;
    let rendered = bitmap
        .as_image()
        .map_err(|_| {
            tr_args(
                "preview.error.pdf_render",
                "No se pudo renderizar la página {page} del PDF.",
                &[("page", &number.to_string())],
            )
        })?
        .to_rgba8();
    let rgba = flatten_on_white(&rendered);
    PageThumb::new(rgba).map_err(|_| {
        tr_args(
            "preview.error.pdf_render",
            "No se pudo renderizar la página {page} del PDF.",
            &[("page", &number.to_string())],
        )
    })
}

fn load_thumbnails(path: &std::path::Path) -> Result<(Vec<PageThumb>, usize), String> {
    let bytes = std::fs::read(path).map_err(|error| {
        tr_args(
            "preview.error.pdf_read",
            "No se pudo leer el archivo PDF «{name}»: {detail}",
            &[
                ("name", &common::file_name(path)),
                ("detail", &error.to_string()),
            ],
        )
    })?;
    // PDFium se crea, usa y libera dentro de esta misma función síncrona.
    let pdfium = load_pdfium()?;
    let document = pdfium.load_pdf_from_byte_slice(&bytes, None).map_err(|_| {
        tr(
            "preview.error.pdf_open",
            "No se pudo abrir el PDF (puede estar dañado o protegido con contraseña).",
        )
    })?;
    let total = document.pages().len().max(0) as usize;
    if total == 0 {
        return Err(tr("preview.error.pdf_empty", "El PDF no tiene páginas."));
    }
    let count = total.min(MAX_PDF_PAGES);
    let mut thumbs = Vec::with_capacity(count);
    for index in 0..count {
        thumbs.push(render_page_thumb(
            &document,
            index,
            THUMB_MAX_W,
            THUMB_MAX_H,
        )?);
    }
    Ok((thumbs, total))
}

/// Pulsación sobre una tarjeta: el clic ya se aplicó al pulsar y, si el puntero se mueve
/// lo suficiente con el botón pulsado, se deshace para arrastrar la página.
#[derive(Clone, Copy, Debug)]
struct PagePress {
    page: usize,
    was_included: bool,
    origin_pos: usize,
    start: (f32, f32),
}

/// Arrastre de una página incluida en curso.
#[derive(Clone, Copy, Debug)]
struct PageDrag {
    page: usize,
    /// Posición de la página dentro de las incluidas visibles al empezar.
    origin: usize,
    pointer: (f32, f32),
    /// Hueco de inserción entre las páginas incluidas restantes (0..=restantes).
    insert: usize,
}

/// Estado del modo PDF (organizar páginas).
pub(crate) struct PdfState {
    thumbs: Vec<PageThumb>,
    total_pages: usize,
    /// Páginas incluidas (índices 0-based) en el orden final deseado.
    included: Vec<usize>,
    /// Páginas excluidas, agrupadas al final de la rejilla atenuadas y tachadas.
    excluded: Vec<usize>,
    baseline: Option<Vec<usize>>,
    scroll: f32,
    grid_rect: Option<Rect>,
    cols: usize,
    visible_rows: usize,
    press: Option<PagePress>,
    drag: Option<PageDrag>,
}

impl PdfState {
    pub fn load(request: &PreviewRequest) -> Result<(Self, String), String> {
        let (thumbs, total_pages) = load_thumbnails(&request.path)?;
        let baseline = match &request.initial {
            PreviewValues::PdfPages { pages } => Some(sanitize_pages(pages, total_pages)),
            _ => None,
        };
        let included = baseline
            .clone()
            .unwrap_or_else(|| (0..total_pages).collect());
        let excluded: Vec<usize> = (0..total_pages)
            .filter(|page| !included.contains(page))
            .collect();
        let pages_text = if total_pages == 1 {
            tr("preview.pdf.page_one", "1 página")
        } else {
            tr_args(
                "preview.pdf.page_count",
                "{total} páginas",
                &[("total", &total_pages.to_string())],
            )
        };
        let subtitle = format!(
            "{} · PDF · {}",
            common::file_name(&request.path),
            pages_text
        );
        let state = Self {
            thumbs,
            total_pages,
            included,
            excluded,
            baseline,
            scroll: 0.0,
            grid_rect: None,
            cols: 1,
            visible_rows: 1,
            press: None,
            drag: None,
        };
        Ok((state, subtitle))
    }

    #[cfg(test)]
    pub(crate) fn included(&self) -> &[usize] {
        &self.included
    }

    #[cfg(test)]
    pub(crate) fn excluded(&self) -> &[usize] {
        &self.excluded
    }

    #[cfg(test)]
    pub(crate) fn rotation(&self, page: usize) -> Option<u8> {
        self.thumbs.get(page).map(|thumb| thumb.rotation())
    }

    #[cfg(test)]
    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    #[cfg(test)]
    pub(crate) fn drag_page(&self) -> Option<usize> {
        self.drag.map(|drag| drag.page)
    }

    #[cfg(test)]
    pub(crate) fn insert_slot(&self) -> Option<usize> {
        self.drag.map(|drag| drag.insert)
    }

    /// Dimensiones de la miniatura tal como se ve (intercambiadas si está girada 90°/270°).
    #[cfg(test)]
    pub(crate) fn thumb_dims(&self, page: usize) -> Option<(u32, u32)> {
        self.thumbs.get(page).map(|thumb| {
            if thumb.rotation() % 2 == 0 {
                (thumb.width(), thumb.height())
            } else {
                (thumb.height(), thumb.width())
            }
        })
    }

    pub fn apply_state(&self) -> Option<bool> {
        let baseline = self.baseline.as_ref()?;
        Some(!self.included.is_empty() && baseline != &self.included)
    }

    pub fn apply(&self) -> Option<PreviewValues> {
        if self.apply_state() == Some(true) {
            Some(PreviewValues::PdfPages {
                pages: self.included.clone(),
            })
        } else {
            None
        }
    }

    pub fn status(&self) -> (String, bool) {
        if self.baseline.is_some() && self.included.is_empty() {
            return (
                tr(
                    "preview.pdf.empty_selection",
                    "Selecciona al menos una página para aplicar.",
                ),
                true,
            );
        }
        (String::new(), false)
    }

    /// Contador único de la cabecera de la tarjeta.
    pub(crate) fn counter_text(&self) -> String {
        let selected = self.included.len().to_string();
        let total = self.total_pages.to_string();
        let refs: [(&str, &str); 2] = [("selected", selected.as_str()), ("total", total.as_str())];
        tr_args(
            "preview.pdf.selected_count",
            "{selected} de {total} seleccionadas",
            &refs,
        )
    }

    /// Páginas con miniatura dibujable dentro de `included`, en orden final.
    fn included_visible(&self) -> impl Iterator<Item = usize> + '_ {
        self.included
            .iter()
            .copied()
            .filter(|page| self.thumbs.get(*page).is_some())
    }

    fn included_visible_len(&self) -> usize {
        self.included_visible().count()
    }

    /// Lista de páginas a dibujar: incluidas en su orden final y luego las excluidas.
    fn display_pages(&self) -> Vec<usize> {
        let mut display: Vec<usize> = self.included_visible().collect();
        display.extend(
            self.excluded
                .iter()
                .copied()
                .filter(|page| self.thumbs.get(*page).is_some()),
        );
        display
    }

    fn toggle_page(&mut self, page: usize) -> bool {
        if page >= self.total_pages {
            return false;
        }
        if let Some(position) = self.included.iter().position(|&p| p == page) {
            self.included.remove(position);
            self.excluded.retain(|&p| p != page);
            self.excluded.push(page);
        } else {
            self.excluded.retain(|&p| p != page);
            self.included.push(page);
        }
        true
    }

    /// Clic en una tarjeta: alterna excluir/incluir y recuerda la pulsación para poder
    /// iniciar un arrastre si el ratón se mueve con el botón pulsado.
    fn click_card(&mut self, page: usize, x: f32, y: f32) -> bool {
        if page >= self.total_pages {
            return false;
        }
        let origin_pos = self
            .included
            .iter()
            .position(|&p| p == page)
            .unwrap_or(self.included.len());
        let was_included = self.included.contains(&page);
        if !self.toggle_page(page) {
            return false;
        }
        self.drag = None;
        self.press = Some(PagePress {
            page,
            was_included,
            origin_pos: origin_pos.min(self.included.len()),
            start: (x, y),
        });
        true
    }

    /// Deshace el giro de estado que hizo el clic para convertirlo en arrastre.
    fn begin_drag(&mut self, press: PagePress, x: f32, y: f32) {
        // La página se había excluido al pulsar: se devuelve a su posición original.
        self.excluded.retain(|&p| p != press.page);
        if !self.included.contains(&press.page) {
            let at = press.origin_pos.min(self.included.len());
            self.included.insert(at, press.page);
        }
        let origin = self
            .included_visible()
            .position(|p| p == press.page)
            .unwrap_or(0);
        self.drag = Some(PageDrag {
            page: press.page,
            origin,
            pointer: (x, y),
            insert: origin,
        });
    }

    /// Límite superior de desplazamiento para la geometría dibujada actualmente.
    fn max_scroll(&self) -> f32 {
        let Some(grid) = self.grid_rect else {
            return 0.0;
        };
        let cols = self.cols.max(1);
        let rows = self.thumbs.len().div_ceil(cols).max(1);
        let content_h = rows as f32 * CELL_H + rows.saturating_sub(1) as f32 * GRID_GAP;
        (content_h - grid.h).max(0.0)
    }

    /// Hueco de inserción (entre las incluidas restantes) para el puntero actual.
    fn insertion_at(&self, x: f32, y: f32) -> usize {
        let Some(drag) = self.drag else {
            return 0;
        };
        let Some(grid) = self.grid_rect else {
            return drag.insert;
        };
        let cols = self.cols.max(1);
        let pitch_x = CELL_W + GRID_GAP;
        let pitch_y = CELL_H + GRID_GAP;
        let inc_len = self.included_visible_len();
        let remaining = inc_len.saturating_sub(1);
        let rel_x = x - grid.x;
        let rel_y = y - grid.y + self.scroll;
        if !rel_x.is_finite() || !rel_y.is_finite() {
            return drag.insert;
        }
        let col = (rel_x / pitch_x).floor().max(0.0) as usize;
        let row = (rel_y / pitch_y).floor().max(0.0) as usize;
        let mut slot = row.saturating_mul(cols) + col;
        // Mitad derecha de la celda: el hueco queda después de esa tarjeta.
        if rel_x - col as f32 * pitch_x > CELL_W * 0.5 {
            slot += 1;
        }
        let slot = slot.min(inc_len);
        let insert = if slot > drag.origin { slot - 1 } else { slot };
        insert.min(remaining)
    }

    /// Rectángulo de la barra de inserción para el hueco `insert`.
    fn insertion_indicator(&self, insert: usize) -> Option<Rect> {
        let drag = self.drag?;
        let grid = self.grid_rect?;
        let cols = self.cols.max(1);
        let pitch_x = CELL_W + GRID_GAP;
        let pitch_y = CELL_H + GRID_GAP;
        let inc_len = self.included_visible_len();
        let remaining = inc_len.saturating_sub(1);
        let insert = insert.min(remaining);
        let cell_rect = |full: usize| -> Rect {
            let row = full / cols;
            let col = full % cols;
            Rect::new(
                grid.x + col as f32 * pitch_x,
                grid.y + row as f32 * pitch_y - self.scroll,
                CELL_W,
                CELL_H,
            )
        };
        let (x, row_y) = if remaining == 0 {
            (grid.x - GRID_GAP / 2.0, grid.y + 10.0 - self.scroll)
        } else if insert < remaining {
            let full = if insert < drag.origin {
                insert
            } else {
                insert + 1
            };
            let cell = cell_rect(full);
            (cell.x - GRID_GAP / 2.0, cell.y + 10.0)
        } else {
            let last_full = if drag.origin == inc_len.saturating_sub(1) {
                inc_len.saturating_sub(2)
            } else {
                inc_len.saturating_sub(1)
            };
            let cell = cell_rect(last_full);
            (cell.x + CELL_W + GRID_GAP / 2.0, cell.y + 10.0)
        };
        let bar = Rect::new(x - 2.5, row_y, 5.0, CELL_H - 20.0);
        if bar.y + bar.h < grid.y || bar.y > grid.y + grid.h {
            return None;
        }
        Some(bar)
    }

    /// Mueve la página `page` al hueco `insert` entre las incluidas restantes.
    fn move_page_to_slot(&mut self, page: usize, insert: usize) {
        let Some(position) = self.included.iter().position(|&p| p == page) else {
            return;
        };
        self.included.remove(position);
        let visible: Vec<usize> = self.included_visible().collect();
        let target_page = visible.get(insert).copied();
        let index = match target_page {
            Some(target) => self
                .included
                .iter()
                .position(|&p| p == target)
                .unwrap_or(self.included.len()),
            None => self.included.len(),
        };
        self.included.insert(index, page);
    }

    pub fn click(&mut self, id: &'static str, extra: u64, x: f32, y: f32) -> bool {
        if self.baseline.is_none() {
            return false;
        }
        let page = extra as usize;
        match id {
            PDF_PAGE => self.click_card(page, x, y),
            PDF_EXCLUDE => {
                self.drag = None;
                self.press = None;
                self.toggle_page(page)
            }
            PDF_ROTATE => {
                if let Some(thumb) = self.thumbs.get_mut(page) {
                    thumb.rotate();
                    true
                } else {
                    false
                }
            }
            PDF_ALL => {
                self.drag = None;
                self.press = None;
                let all: Vec<usize> = (0..self.total_pages).collect();
                if self.included == all && self.excluded.is_empty() {
                    false
                } else {
                    self.included = all;
                    self.excluded.clear();
                    true
                }
            }
            PDF_NONE => {
                self.drag = None;
                self.press = None;
                if self.included.is_empty() && self.excluded.len() == self.total_pages {
                    false
                } else {
                    self.included.clear();
                    self.excluded = (0..self.total_pages).collect();
                    true
                }
            }
            _ => false,
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, held: bool) -> bool {
        let mut changed = false;
        if held {
            if let Some(press) = self.press {
                if self.drag.is_none()
                    && press.was_included
                    && (x - press.start.0).hypot(y - press.start.1) >= DRAG_THRESHOLD
                {
                    self.begin_drag(press, x, y);
                    changed = true;
                }
                if let Some(drag) = self.drag.as_mut() {
                    drag.pointer = (x, y);
                    changed = true;
                }
            }
            if self.drag.is_some() {
                // Autoscroll proporcional a la cercanía del borde superior o inferior.
                if let Some(grid) = self.grid_rect {
                    let max_scroll = self.max_scroll();
                    let mut scroll = self.scroll;
                    if y < grid.y + AUTOSCROLL_EDGE {
                        let t = ((grid.y + AUTOSCROLL_EDGE - y) / AUTOSCROLL_EDGE).clamp(0.25, 1.5);
                        scroll -= AUTOSCROLL_MAX * t;
                    } else if y > grid.y + grid.h - AUTOSCROLL_EDGE {
                        let t = ((y - (grid.y + grid.h - AUTOSCROLL_EDGE)) / AUTOSCROLL_EDGE)
                            .clamp(0.25, 1.5);
                        scroll += AUTOSCROLL_MAX * t;
                    }
                    let scroll = scroll.clamp(0.0, max_scroll);
                    if (scroll - self.scroll).abs() > 0.01 {
                        self.scroll = scroll;
                        changed = true;
                    }
                }
                let insert = self.insertion_at(x, y);
                if let Some(drag) = self.drag.as_mut()
                    && drag.insert != insert
                {
                    drag.insert = insert;
                    changed = true;
                }
            }
            return changed;
        }
        // Botón soltado: completar el arrastre o confirmar el clic ya aplicado.
        if let Some(drag) = self.drag.take() {
            self.press = None;
            self.move_page_to_slot(drag.page, drag.insert);
            let pitch = CELL_H + GRID_GAP;
            let max_scroll = self.max_scroll();
            self.scroll = ((self.scroll / pitch).round() * pitch).clamp(0.0, max_scroll);
            return true;
        }
        self.press.take().is_some()
    }

    pub fn end_drag(&mut self) -> bool {
        let was_dragging = self.drag.take().is_some();
        let had_press = self.press.take().is_some();
        if was_dragging || had_press {
            let pitch = CELL_H + GRID_GAP;
            let max_scroll = self.max_scroll();
            self.scroll = ((self.scroll / pitch).round() * pitch).clamp(0.0, max_scroll);
        }
        was_dragging || had_press
    }

    pub fn wheel(&mut self, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        if self.grid_rect.is_none() || self.drag.is_some() {
            return false;
        }
        let cols = self.cols.max(1);
        let rows = self.thumbs.len().div_ceil(cols).max(1);
        let max_row = rows.saturating_sub(self.visible_rows.max(1));
        if max_row == 0 {
            return false;
        }
        let pitch = CELL_H + GRID_GAP;
        let current = (self.scroll / pitch).round().max(0.0) as usize;
        let notches = (delta as f32 / 120.0).abs().max(1.0).round() as usize;
        let next = if delta > 0 {
            current.saturating_sub(notches)
        } else {
            current.saturating_add(notches).min(max_row)
        };
        let next_scroll = next as f32 * pitch;
        // El desplazamiento salta de fila completa en fila completa: nunca se ve media fila.
        let changed = (next_scroll - self.scroll).abs() > f32::EPSILON;
        self.scroll = next_scroll;
        changed
    }

    pub fn key(&mut self, _vk: u32, _shift: bool) -> bool {
        false
    }

    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        body: Rect,
        hover: Option<(&'static str, u64)>,
    ) -> dux_ui::Result<()> {
        let x = body.x + 16.0;
        let w = (body.w - 32.0).max(0.0);
        if w < 80.0 || body.h < 80.0 {
            self.grid_rect = None;
            return Ok(());
        }
        let viewer = self.baseline.is_none();
        let mut y = body.y + 14.0;

        // Cabecera: contador, pista corta y acciones Todas / Ninguna.
        if !viewer {
            let toolbar_h = 34.0;
            let none_label = tr("preview.pdf.select_none", "Ninguna");
            let none_w = painter.measure_text(&none_label, 12.5, 600) + 28.0;
            let none_rect = Rect::new(x + w - none_w, y, none_w, toolbar_h);
            draw_button(
                painter,
                theme,
                PDF_NONE,
                0,
                none_rect,
                &none_label,
                false,
                true,
                hover == Some((PDF_NONE, 0)),
            )?;
            let all_label = tr("preview.pdf.select_all", "Todas");
            let all_w = painter.measure_text(&all_label, 12.5, 600) + 28.0;
            let all_rect = Rect::new(none_rect.x - 8.0 - all_w, y, all_w, toolbar_h);
            draw_button(
                painter,
                theme,
                PDF_ALL,
                0,
                all_rect,
                &all_label,
                false,
                true,
                hover == Some((PDF_ALL, 0)),
            )?;
            let count_x = x;
            let count_w = (all_rect.x - 12.0 - count_x).max(0.0);
            if count_w > 24.0 {
                let empty_warning = self.included.is_empty();
                let color = if empty_warning {
                    theme.warning()
                } else {
                    theme.text
                };
                let counter = self.counter_text();
                let counter_w = painter.measure_text(&counter, 12.5, 600);
                let counter_text = fit_text(painter, &counter, count_w, 12.5, 600);
                painter.text(
                    &counter_text,
                    Rect::new(count_x, y, count_w, toolbar_h),
                    TextStyle::new(12.5, 600, color, Align::Left),
                )?;
                // Pista corta a la derecha del contador si sobra espacio.
                let hint_x = count_x + counter_w + 14.0;
                let hint_w = all_rect.x - 12.0 - hint_x;
                if hint_w > 80.0 {
                    let hint = fit_text(
                        painter,
                        &tr(
                            "preview.pdf.organize_hint",
                            "Arrastra para ordenar · clic para excluir o incluir",
                        ),
                        hint_w,
                        11.0,
                        400,
                    );
                    if !hint.is_empty() {
                        painter.text(
                            &hint,
                            Rect::new(hint_x, y, hint_w, toolbar_h),
                            TextStyle::new(11.0, 400, theme.muted, Align::Left),
                        )?;
                    }
                }
            }
            y += toolbar_h + 8.0;
        }
        if self.total_pages > self.thumbs.len() {
            let warning = tr_args(
                "preview.pdf.truncated",
                "Se muestran las primeras {shown} de {total} páginas.",
                &[
                    ("shown", &self.thumbs.len().to_string()),
                    ("total", &self.total_pages.to_string()),
                ],
            );
            let height = kit::draw_banner(
                painter,
                theme,
                Rect::new(x, y, w, 0.0),
                BannerKind::Warning,
                &warning,
            )?;
            y += height + 8.0;
        }

        let avail_h = (body.y + body.h - 12.0 - y).max(0.0);
        if avail_h < 40.0 || w < 40.0 {
            self.grid_rect = None;
            return Ok(());
        }
        let display = self.display_pages();
        let inc_len = self.included_visible_len();
        let usable_w = (w - SCROLL_GUTTER).max(1.0);
        let cols = (((usable_w + GRID_GAP) / (CELL_W + GRID_GAP)).floor() as usize).max(1);
        self.cols = cols;
        let items_len = display.len();
        let rows = items_len.div_ceil(cols).max(1);
        let pitch = CELL_H + GRID_GAP;
        let fit_rows = (((avail_h + GRID_GAP) / pitch).floor() as usize).max(1);
        let vis_rows = rows.min(fit_rows).max(1);
        let content_h = rows as f32 * CELL_H + rows.saturating_sub(1) as f32 * GRID_GAP;
        let visible_h = (vis_rows as f32 * CELL_H + vis_rows.saturating_sub(1) as f32 * GRID_GAP)
            .min(avail_h.max(1.0));
        let grid = Rect::new(x, y, w, visible_h);
        let dragging = self.drag.is_some();
        let max_scroll = (content_h - visible_h).max(0.0);
        if dragging {
            self.scroll = if self.scroll.is_finite() {
                self.scroll.clamp(0.0, max_scroll)
            } else {
                0.0
            };
        } else {
            let max_row = rows.saturating_sub(vis_rows);
            let first_row = if self.scroll.is_finite() {
                ((self.scroll / pitch).round().max(0.0) as usize).min(max_row)
            } else {
                0
            };
            self.scroll = first_row as f32 * pitch;
        }
        self.grid_rect = Some(grid);
        self.visible_rows = vis_rows;
        let scroll = self.scroll;

        let first_row = ((scroll / pitch).floor().max(0.0) as usize).min(rows.saturating_sub(1));
        let last_row = (((scroll + visible_h) / pitch).ceil().max(1.0) as usize).min(rows);
        let drag_page = self.drag.map(|drag| drag.page);
        let insert = self.drag.map(|drag| drag.insert);
        let pointer = self.drag.map(|drag| drag.pointer);
        let press_page = self.press.map(|press| press.page);

        painter.push_clip(grid);
        for row in first_row..last_row.max(first_row + 1).min(rows) {
            for col in 0..cols {
                let position = row * cols + col;
                let Some(&page) = display.get(position) else {
                    break;
                };
                let cell = Rect::new(
                    grid.x + col as f32 * (CELL_W + GRID_GAP),
                    grid.y + row as f32 * pitch - scroll,
                    CELL_W,
                    CELL_H,
                );
                if cell.y + cell.h < grid.y - 1.0 || cell.y > grid.y + grid.h + 1.0 {
                    continue;
                }
                if viewer {
                    self.draw_viewer_cell(painter, theme, cell, page, position)?;
                    continue;
                }
                let included = position < inc_len;
                if included && drag_page == Some(page) {
                    // Hueco de origen mientras la tarjeta sigue al puntero.
                    painter.rounded_rect(cell, 12.0, theme.load.with_alpha(32))?;
                    painter.round_rect_stroke(cell, 12.0, 1.5, theme.load.with_alpha(200))?;
                    continue;
                }
                let final_pos = if included {
                    self.included.iter().position(|&p| p == page)
                } else {
                    None
                };
                self.draw_editable_cell(
                    painter,
                    theme,
                    cell,
                    page,
                    final_pos,
                    press_page == Some(page),
                    hover,
                )?;
            }
        }
        painter.pop_clip();
        common::draw_scrollbar(
            painter,
            theme,
            Rect::new(grid.x + grid.w - 8.0, grid.y, 8.0, grid.h),
            scroll,
            max_scroll,
            content_h,
        )?;

        // Tarjeta flotante que sigue al puntero durante el arrastre (desplazada a la
        // derecha del cursor para dejar libre el hueco de inserción).
        if let (Some(page), Some(pointer)) = (drag_page, pointer)
            && let Some(thumb) = self.thumbs.get(page)
        {
            let max_x = (body.x + body.w - CELL_W - 20.0).max(body.x + 20.0);
            let card = Rect::new(
                (pointer.0 + 16.0).clamp(body.x + 20.0, max_x),
                (pointer.1 - 24.0).clamp(body.y + 14.0, body.y + body.h - CELL_H - 8.0),
                CELL_W,
                CELL_H,
            );
            self.draw_floating_card(painter, theme, card, page, thumb)?;
        }
        // Indicador de inserción entre tarjetas, siempre por encima de la tarjeta flotante.
        if let Some(insert) = insert
            && let Some(bar) = self.insertion_indicator(insert)
        {
            painter.push_clip(Rect::new(
                body.x + 1.0,
                body.y + 1.0,
                (body.w - 2.0).max(0.0),
                (body.h - 2.0).max(0.0),
            ));
            let halo = Rect::new(bar.x - 3.0, bar.y, bar.w + 6.0, bar.h);
            painter.rounded_rect(halo, 5.5, theme.load.with_alpha(64))?;
            painter.rounded_rect(bar, 2.5, theme.load)?;
            // Pequeñas puntas redondeadas en los extremos para leerlo como hueco de inserción.
            painter.rounded_rect(
                Rect::new(bar.x - 1.5, bar.y - 5.0, 8.0, 8.0),
                4.0,
                theme.load,
            )?;
            painter.rounded_rect(
                Rect::new(bar.x - 1.5, bar.y + bar.h - 3.0, 8.0, 8.0),
                4.0,
                theme.load,
            )?;
            painter.pop_clip();
        }
        Ok(())
    }

    fn draw_viewer_cell(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        cell: Rect,
        page: usize,
        position: usize,
    ) -> dux_ui::Result<()> {
        let Some(thumb) = self.thumbs.get(page) else {
            return Ok(());
        };
        painter.rounded_rect(cell, 12.0, theme.track)?;
        painter.round_rect_stroke(cell, 12.0, 1.0, theme.line)?;
        let box_rect = Rect::new(
            cell.x + (CELL_W - THUMB_BOX_W) / 2.0,
            cell.y + 24.0,
            THUMB_BOX_W,
            THUMB_BOX_H,
        );
        draw_page_thumb(painter, theme, thumb, box_rect)?;
        let badge = Rect::new(cell.x + 9.0, cell.y + 9.0, 24.0, 24.0);
        painter.rounded_rect(badge, 12.0, theme.load)?;
        painter.text(
            &(position + 1).to_string(),
            badge,
            TextStyle::new(11.0, 700, theme.load.readable_ink(), Align::Center),
        )?;
        draw_rotation_badge(painter, theme, cell, thumb)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_editable_cell(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        cell: Rect,
        page: usize,
        final_pos: Option<usize>,
        pressed: bool,
        hover: Option<(&'static str, u64)>,
    ) -> dux_ui::Result<()> {
        let Some(thumb) = self.thumbs.get(page) else {
            return Ok(());
        };
        let included = final_pos.is_some();
        let cell_hover = hover.is_some_and(|(id, extra)| {
            extra == page as u64 && matches!(id, PDF_PAGE | PDF_ROTATE | PDF_EXCLUDE)
        });
        let fill = if included {
            if pressed || cell_hover {
                theme.load.with_alpha(16)
            } else {
                theme.track
            }
        } else if cell_hover {
            theme.glass_hover
        } else {
            theme.glass
        };
        painter.rounded_rect(cell, 12.0, fill)?;
        let (border, border_w) = if included {
            (
                theme
                    .load
                    .with_alpha(if pressed || cell_hover { 255 } else { 205 }),
                if pressed { 2.0 } else { 1.5 },
            )
        } else if cell_hover {
            (theme.danger.with_alpha(165), 1.25)
        } else {
            (theme.line, 1.0)
        };
        painter.round_rect_stroke(cell, 12.0, border_w, border)?;
        // Toda la tarjeta alterna incluir/excluir; los botones del pie tienen prioridad.
        painter.region_with(PDF_PAGE, cell, page as u64);

        let box_rect = Rect::new(
            cell.x + (CELL_W - THUMB_BOX_W) / 2.0,
            cell.y + 10.0,
            THUMB_BOX_W,
            THUMB_BOX_H,
        );
        let image_rect = draw_page_thumb(painter, theme, thumb, box_rect)?;
        if !included {
            painter.rounded_rect(image_rect, 4.0, theme.card.with_alpha(165))?;
            let inset = 5.0;
            let strike = theme.danger.with_alpha(210);
            painter.polyline(
                &[
                    (image_rect.x + inset, image_rect.y + inset),
                    (
                        image_rect.x + image_rect.w - inset,
                        image_rect.y + image_rect.h - inset,
                    ),
                ],
                2.0,
                strike,
            )?;
            painter.polyline(
                &[
                    (image_rect.x + image_rect.w - inset, image_rect.y + inset),
                    (image_rect.x + inset, image_rect.y + image_rect.h - inset),
                ],
                2.0,
                strike,
            )?;
        }

        // Insignia: posición final si está incluida; aspa si está excluida.
        let badge = Rect::new(cell.x + 9.0, cell.y + 9.0, 24.0, 24.0);
        if let Some(pos) = final_pos {
            painter.rounded_rect(badge, 12.0, theme.load)?;
            painter.text(
                &(pos + 1).to_string(),
                badge,
                TextStyle::new(11.0, 700, theme.load.readable_ink(), Align::Center),
            )?;
        } else {
            painter.rounded_rect(badge, 12.0, theme.danger.with_alpha(26))?;
            painter.round_rect_stroke(badge, 12.0, 1.0, theme.danger.with_alpha(170))?;
            painter.icon("\u{E711}", badge, 10.0, theme.danger, Align::Center)?;
        }
        draw_rotation_badge(painter, theme, cell, thumb)?;

        // Pie: número original + girar + excluir/volver a incluir.
        let foot = Rect::new(
            cell.x + 9.0,
            cell.y + CELL_H - 38.0,
            (CELL_W - 18.0).max(0.0),
            28.0,
        );
        let btn = 24.0;
        let gap = 3.0;
        let toggle_btn = Rect::new(foot.x + foot.w - btn, foot.y + 2.0, btn, btn);
        let rot_btn = Rect::new(toggle_btn.x - gap - btn, foot.y + 2.0, btn, btn);
        let label_w = (rot_btn.x - 4.0 - foot.x).max(0.0);
        if label_w > 8.0 {
            let page_label = fit_text(
                painter,
                &tr_args(
                    "preview.pdf.orig_label",
                    "orig. {n}",
                    &[("n", &(page + 1).to_string())],
                ),
                label_w,
                10.5,
                500,
            );
            painter.text(
                &page_label,
                Rect::new(foot.x, foot.y, label_w, foot.h),
                TextStyle::new(10.5, 500, theme.muted, Align::Left),
            )?;
        }
        draw_mini_button(
            painter,
            theme,
            PDF_ROTATE,
            page as u64,
            rot_btn,
            "\u{E7AD}",
            theme.text,
            hover == Some((PDF_ROTATE, page as u64)),
        )?;
        let (glyph, color) = if included {
            ("\u{E711}", theme.danger)
        } else {
            ("\u{E710}", theme.load)
        };
        draw_mini_button(
            painter,
            theme,
            PDF_EXCLUDE,
            page as u64,
            toggle_btn,
            glyph,
            color,
            hover == Some((PDF_EXCLUDE, page as u64)),
        )?;
        Ok(())
    }

    fn draw_floating_card(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        card: Rect,
        page: usize,
        thumb: &PageThumb,
    ) -> dux_ui::Result<()> {
        // Sombra proyectada para separar la tarjeta arrastrada de la rejilla.
        let shadow = Rgba(0, 0, 0, if theme.is_light { 46 } else { 110 });
        painter.rounded_rect(
            Rect::new(card.x + 2.0, card.y + 8.0, card.w, card.h),
            14.0,
            shadow,
        )?;
        painter.rounded_rect(card, 12.0, theme.card)?;
        painter.round_rect_stroke(card, 12.0, 2.0, theme.load)?;
        let box_rect = Rect::new(
            card.x + (CELL_W - THUMB_BOX_W) / 2.0,
            card.y + 10.0,
            THUMB_BOX_W,
            THUMB_BOX_H,
        );
        draw_page_thumb(painter, theme, thumb, box_rect)?;
        let badge = Rect::new(card.x + 9.0, card.y + 9.0, 24.0, 24.0);
        painter.rounded_rect(badge, 12.0, theme.load)?;
        if let Some(pos) = self.included.iter().position(|&p| p == page) {
            painter.text(
                &(pos + 1).to_string(),
                badge,
                TextStyle::new(11.0, 700, theme.load.readable_ink(), Align::Center),
            )?;
        }
        draw_rotation_badge(painter, theme, card, thumb)?;
        let label = fit_text(
            painter,
            &tr_args(
                "preview.pdf.orig_label",
                "orig. {n}",
                &[("n", &(page + 1).to_string())],
            ),
            CELL_W - 18.0,
            10.5,
            500,
        );
        painter.text(
            &label,
            Rect::new(card.x + 9.0, card.y + CELL_H - 34.0, CELL_W - 18.0, 24.0),
            TextStyle::new(10.5, 500, theme.muted, Align::Left),
        )?;
        Ok(())
    }
}

/// Dibuja la miniatura (ya rotada) ajustada al recuadro y devuelve el rectángulo de la imagen.
pub(crate) fn draw_page_thumb(
    painter: &mut Painter<'_>,
    theme: &Theme,
    thumb: &PageThumb,
    box_rect: Rect,
) -> dux_ui::Result<Rect> {
    let pw = if thumb.rotation().is_multiple_of(2) {
        thumb.width().max(1) as f32
    } else {
        thumb.height().max(1) as f32
    };
    let ph = if thumb.rotation().is_multiple_of(2) {
        thumb.height().max(1) as f32
    } else {
        thumb.width().max(1) as f32
    };
    let scale = (box_rect.w / pw).min(box_rect.h / ph);
    let iw = (pw * scale).max(1.0);
    let ih = (ph * scale).max(1.0);
    let image_rect = Rect::new(
        box_rect.x + (box_rect.w - iw) / 2.0,
        box_rect.y + (box_rect.h - ih) / 2.0,
        iw,
        ih,
    );
    let shadow = Rgba(0, 0, 0, if theme.is_light { 26 } else { 70 });
    painter.rounded_rect(
        Rect::new(
            image_rect.x + 1.0,
            image_rect.y + 2.0,
            image_rect.w,
            image_rect.h,
        ),
        4.0,
        shadow,
    )?;
    painter.image(image_rect, 4.0, thumb.png())?;
    painter.round_rect_stroke(image_rect, 4.0, 1.0, theme.border)?;
    Ok(image_rect)
}

fn draw_rotation_badge(
    painter: &mut Painter<'_>,
    theme: &Theme,
    cell: Rect,
    thumb: &PageThumb,
) -> dux_ui::Result<()> {
    if thumb.rotation() == 0 {
        return Ok(());
    }
    let degrees = u32::from(thumb.rotation()) * 90;
    let label = format!("{degrees}°");
    let tw = painter.measure_text(&label, 10.0, 700) + 12.0;
    let rot_badge = Rect::new(cell.x + CELL_W - 9.0 - tw, cell.y + 11.0, tw, 18.0);
    painter.rounded_rect(rot_badge, 9.0, theme.accent)?;
    painter.text(
        &label,
        rot_badge,
        TextStyle::new(10.0, 700, theme.on_accent, Align::Center),
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_mini_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    id: &'static str,
    extra: u64,
    rect: Rect,
    glyph: &str,
    glyph_color: Rgba,
    hovered: bool,
) -> dux_ui::Result<()> {
    let fill = if hovered {
        theme.glass_hover
    } else {
        theme.glass_strong
    };
    painter.rounded_rect(rect, 7.0, fill)?;
    painter.round_rect_stroke(rect, 7.0, 1.0, theme.border)?;
    painter.icon(glyph, rect, 11.0, glyph_color, Align::Center)?;
    painter.region_with(id, rect, extra);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/pdf_tests.rs"]
mod tests;
