//! Modo PDF: miniaturas con PDFium, selección, orden y rotación por página, y vista
//! «Resultado» con las páginas incluidas en su orden final y con el giro aplicado.

use std::collections::HashSet;
use std::io::Cursor;

use dux_ui::kit::{self, BannerKind};
use dux_ui::painter::{Align, Painter, Rect, TextStyle};
use dux_ui::{Rgba, Theme, widgets};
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

pub const PDF_PAGE: &str = "preview.pdf.page";
pub const PDF_ROTATE: &str = "preview.pdf.rotate";
pub const PDF_LEFT: &str = "preview.pdf.left";
pub const PDF_RIGHT: &str = "preview.pdf.right";
pub const PDF_ALL: &str = "preview.pdf.all";
pub const PDF_NONE: &str = "preview.pdf.none";
/// Pestaña «Original» del segmentado de la cabecera de la tarjeta.
pub const PDF_MODE_ORIGINAL: &str = "preview.pdf.mode.original";
/// Pestaña «Resultado» del segmentado de la cabecera de la tarjeta.
pub const PDF_MODE_RESULT: &str = "preview.pdf.mode.result";
/// Botón para quitar una página directamente desde la vista «Resultado».
pub const PDF_EXCLUDE: &str = "preview.pdf.exclude";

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
fn load_pdfium() -> Result<Pdfium, String> {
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
        let scale = (f64::from(THUMB_MAX_W) / width_pt).min(f64::from(THUMB_MAX_H) / height_pt);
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
        let thumb = PageThumb::new(rgba).map_err(|_| {
            tr_args(
                "preview.error.pdf_render",
                "No se pudo renderizar la página {page} del PDF.",
                &[("page", &number.to_string())],
            )
        })?;
        thumbs.push(thumb);
    }
    Ok((thumbs, total))
}

/// Estado del modo PDF.
pub(crate) struct PdfState {
    thumbs: Vec<PageThumb>,
    total_pages: usize,
    /// Páginas incluidas (índices 0-based) en el orden final deseado.
    included: Vec<usize>,
    baseline: Option<Vec<usize>>,
    scroll: f32,
    grid_rect: Option<Rect>,
    cols: usize,
    visible_rows: usize,
    /// `false` = Original, `true` = Resultado.
    view_result: bool,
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
            baseline,
            scroll: 0.0,
            grid_rect: None,
            cols: 1,
            visible_rows: 1,
            view_result: false,
        };
        Ok((state, subtitle))
    }

    #[cfg(test)]
    pub(crate) fn included(&self) -> &[usize] {
        &self.included
    }

    #[cfg(test)]
    pub(crate) fn rotation(&self, page: usize) -> Option<u8> {
        self.thumbs.get(page).map(|thumb| thumb.rotation())
    }

    #[cfg(test)]
    pub(crate) fn view_result(&self) -> bool {
        self.view_result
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
        // El contador vive solo en la cabecera de la tarjeta; aquí únicamente el aviso.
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

    /// Contador único según la pestaña activa.
    pub(crate) fn counter_text(&self) -> String {
        let selected = self.included.len().to_string();
        let total = self.total_pages.to_string();
        let refs: [(&str, &str); 2] = [("selected", selected.as_str()), ("total", total.as_str())];
        if self.view_result {
            tr_args(
                "preview.pdf.left_count",
                "Quedan {selected} de {total} páginas",
                &refs,
            )
        } else {
            tr_args(
                "preview.pdf.selected_count",
                "{selected} de {total} seleccionadas",
                &refs,
            )
        }
    }

    fn item_count(&self) -> usize {
        if self.view_result {
            self.included.len()
        } else {
            self.thumbs.len()
        }
    }

    fn row_count(&self, cols: usize) -> usize {
        self.item_count().div_ceil(cols.max(1)).max(1)
    }

    fn toggle_page(&mut self, page: usize) -> bool {
        if page >= self.total_pages {
            return false;
        }
        if let Some(position) = self.included.iter().position(|&p| p == page) {
            self.included.remove(position);
        } else {
            self.included.push(page);
        }
        true
    }

    fn move_page(&mut self, page: usize, delta: i32) -> bool {
        let Some(position) = self.included.iter().position(|&p| p == page) else {
            return false;
        };
        let target = position as i32 + delta;
        if target < 0 || target as usize >= self.included.len() {
            return false;
        }
        self.included.swap(position, target as usize);
        true
    }

    pub fn click(&mut self, id: &'static str, extra: u64, _x: f32, _y: f32) -> bool {
        let page = extra as usize;
        match id {
            PDF_MODE_ORIGINAL => {
                if self.baseline.is_none() || !self.view_result {
                    false
                } else {
                    self.view_result = false;
                    true
                }
            }
            PDF_MODE_RESULT => {
                if self.baseline.is_none() || self.view_result {
                    false
                } else {
                    self.view_result = true;
                    true
                }
            }
            _ => {
                if self.baseline.is_none() {
                    return false;
                }
                match id {
                    PDF_PAGE => self.toggle_page(page),
                    PDF_ROTATE => {
                        if let Some(thumb) = self.thumbs.get_mut(page) {
                            thumb.rotate();
                            true
                        } else {
                            false
                        }
                    }
                    PDF_LEFT => self.move_page(page, -1),
                    PDF_RIGHT => self.move_page(page, 1),
                    PDF_EXCLUDE => {
                        if self.included.contains(&page) {
                            self.included.retain(|&p| p != page);
                            true
                        } else {
                            false
                        }
                    }
                    PDF_ALL => {
                        let all: Vec<usize> = (0..self.total_pages).collect();
                        if self.included == all {
                            false
                        } else {
                            self.included = all;
                            true
                        }
                    }
                    PDF_NONE => {
                        if self.included.is_empty() {
                            false
                        } else {
                            self.included.clear();
                            true
                        }
                    }
                    _ => false,
                }
            }
        }
    }

    pub fn pointer_move(&mut self, _x: f32, _y: f32, _held: bool) -> bool {
        false
    }

    pub fn end_drag(&mut self) -> bool {
        false
    }

    pub fn wheel(&mut self, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        if self.grid_rect.is_none() {
            return false;
        }
        let cols = self.cols.max(1);
        let rows = self.row_count(cols);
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

        // Cabecera de la tarjeta: segmentado Original | Resultado, contador único y acciones.
        if !viewer {
            let toolbar_h = 34.0;
            let original_label = tr("preview.pdf.mode.original", "Original");
            let result_label = tr("preview.pdf.mode.result", "Resultado");
            let seg_w = 220.0_f32.min((w * 0.34).max(168.0));
            let seg_rect = Rect::new(x, y, seg_w, toolbar_h);
            widgets::segmented(
                painter,
                theme,
                PDF_MODE_ORIGINAL,
                &[PDF_MODE_ORIGINAL, PDF_MODE_RESULT],
                seg_rect,
                &[original_label.as_str(), result_label.as_str()],
                usize::from(self.view_result),
            )?;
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
            let count_x = seg_rect.x + seg_rect.w + 12.0;
            let count_w = (all_rect.x - 12.0 - count_x).max(0.0);
            if count_w > 24.0 {
                let empty_warning = self.baseline.is_some() && self.included.is_empty();
                let color = if empty_warning {
                    theme.warning()
                } else {
                    theme.text
                };
                let counter = fit_text(painter, &self.counter_text(), count_w, 12.5, 600);
                painter.text(
                    &counter,
                    Rect::new(count_x, y, count_w, toolbar_h),
                    TextStyle::new(12.5, 600, color, Align::Left),
                )?;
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
        if self.view_result && self.included.is_empty() {
            self.grid_rect = None;
            self.scroll = 0.0;
            return self.draw_empty_result(painter, theme, Rect::new(x, y, w, avail_h));
        }

        let usable_w = (w - SCROLL_GUTTER).max(1.0);
        let cols = (((usable_w + GRID_GAP) / (CELL_W + GRID_GAP)).floor() as usize).max(1);
        self.cols = cols;
        let items_len = self.item_count();
        let rows = self.row_count(cols);
        let pitch = CELL_H + GRID_GAP;
        // Solo se muestran filas completas: la altura visible es un múltiplo entero de filas.
        let fit_rows = (((avail_h + GRID_GAP) / pitch).floor() as usize).max(1);
        let vis_rows = rows.min(fit_rows).max(1);
        let content_h = rows as f32 * CELL_H + rows.saturating_sub(1) as f32 * GRID_GAP;
        let visible_h = (vis_rows as f32 * CELL_H + vis_rows.saturating_sub(1) as f32 * GRID_GAP)
            .min(avail_h.max(1.0));
        let max_row = rows.saturating_sub(vis_rows);
        let first_row = if self.scroll.is_finite() {
            ((self.scroll / pitch).round().max(0.0) as usize).min(max_row)
        } else {
            0
        };
        self.scroll = first_row as f32 * pitch;
        self.visible_rows = vis_rows;
        let grid = Rect::new(x, y, w, visible_h);
        self.grid_rect = Some(grid);
        let scroll = self.scroll;
        let max_scroll = max_row as f32 * pitch;

        painter.push_clip(grid);
        for row in first_row..(first_row + vis_rows).min(rows) {
            for col in 0..cols {
                let position = row * cols + col;
                if position >= items_len {
                    break;
                }
                let cell = Rect::new(
                    grid.x + col as f32 * (CELL_W + GRID_GAP),
                    grid.y + row as f32 * pitch - scroll,
                    CELL_W,
                    CELL_H,
                );
                self.draw_cell(painter, theme, cell, position, hover, viewer)?;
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
        Ok(())
    }

    fn draw_empty_result(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        area: Rect,
    ) -> dux_ui::Result<()> {
        let cx = area.x + area.w / 2.0;
        let cy = area.y + area.h / 2.0;
        let icon_rect = Rect::new(cx - 20.0, cy - 52.0, 40.0, 40.0);
        painter.icon(
            "\u{E7C3}",
            icon_rect,
            28.0,
            theme.muted_faint,
            Align::Center,
        )?;
        let title = tr("preview.pdf.result_empty", "Ninguna página incluida");
        painter.text(
            &title,
            Rect::new(area.x, cy - 4.0, area.w, 24.0),
            TextStyle::new(14.0, 600, theme.text, Align::Center),
        )?;
        let hint = tr(
            "preview.pdf.result_empty_hint",
            "Activa páginas en «Original».",
        );
        painter.text(
            &hint,
            Rect::new(area.x, cy + 22.0, area.w, 20.0),
            TextStyle::new(11.5, 400, theme.muted, Align::Center),
        )?;
        Ok(())
    }

    fn draw_cell(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        cell: Rect,
        position: usize,
        hover: Option<(&'static str, u64)>,
        viewer: bool,
    ) -> dux_ui::Result<()> {
        if viewer {
            let Some(thumb) = self.thumbs.get(position) else {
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
            return Ok(());
        }

        if self.view_result {
            let Some(&orig) = self.included.get(position) else {
                return Ok(());
            };
            let Some(thumb) = self.thumbs.get(orig) else {
                return Ok(());
            };
            let cell_hover = hover.is_some_and(|(id, extra)| {
                extra == orig as u64
                    && matches!(id, PDF_ROTATE | PDF_EXCLUDE | PDF_LEFT | PDF_RIGHT)
            });
            let fill = if cell_hover {
                theme.load.with_alpha(20)
            } else {
                theme.track
            };
            painter.rounded_rect(cell, 12.0, fill)?;
            painter.round_rect_stroke(
                cell,
                12.0,
                if cell_hover { 2.0 } else { 1.5 },
                theme.load.with_alpha(if cell_hover { 255 } else { 205 }),
            )?;
            // Toda la tarjeta excluye la página (el botón de la papelera gana en el pie).
            painter.region_with(PDF_EXCLUDE, cell, orig as u64);
            let box_rect = Rect::new(
                cell.x + (CELL_W - THUMB_BOX_W) / 2.0,
                cell.y + 10.0,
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

            let foot = Rect::new(
                cell.x + 9.0,
                cell.y + CELL_H - 38.0,
                (CELL_W - 18.0).max(0.0),
                28.0,
            );
            let btn = 24.0;
            let gap = 2.0;
            let exclude_btn = Rect::new(foot.x + foot.w - btn, foot.y + 2.0, btn, btn);
            let right_btn = Rect::new(exclude_btn.x - gap - btn, foot.y + 2.0, btn, btn);
            let left_btn = Rect::new(right_btn.x - gap - btn, foot.y + 2.0, btn, btn);
            let rot_btn = Rect::new(left_btn.x - gap - btn, foot.y + 2.0, btn, btn);
            // Pie: etiqueta de página original + girar, mover y excluir.
            let label_w = (rot_btn.x - 4.0 - foot.x).max(0.0);
            if label_w > 8.0 {
                let page_label = fit_text(
                    painter,
                    &tr_args(
                        "preview.pdf.orig_label",
                        "orig. {n}",
                        &[("n", &(orig + 1).to_string())],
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
                orig as u64,
                rot_btn,
                "\u{E7AD}",
                theme.text,
                hover == Some((PDF_ROTATE, orig as u64)),
            )?;
            for (slot, (glyph, id, enabled)) in [
                ("\u{E76B}", PDF_LEFT, position > 0),
                ("\u{E76C}", PDF_RIGHT, position + 1 < self.included.len()),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = if slot == 0 { left_btn } else { right_btn };
                if enabled {
                    draw_mini_button(
                        painter,
                        theme,
                        id,
                        orig as u64,
                        rect,
                        glyph,
                        theme.text,
                        hover == Some((id, orig as u64)),
                    )?;
                } else {
                    painter.icon(glyph, rect, 11.0, theme.muted_faint, Align::Center)?;
                }
            }
            draw_mini_button(
                painter,
                theme,
                PDF_EXCLUDE,
                orig as u64,
                exclude_btn,
                "\u{E711}",
                theme.danger,
                hover == Some((PDF_EXCLUDE, orig as u64)),
            )?;
            return Ok(());
        }

        // Vista «Original»: incluidas con su posición final, excluidas tachadas y atenuadas.
        let orig = position;
        let Some(thumb) = self.thumbs.get(orig) else {
            return Ok(());
        };
        let final_position = self.included.iter().position(|&p| p == orig);
        let included = final_position.is_some();
        let radius = 12.0;
        let cell_hover = hover.is_some_and(|(id, extra)| {
            extra == orig as u64
                && matches!(
                    id,
                    PDF_PAGE | PDF_ROTATE | PDF_LEFT | PDF_RIGHT | PDF_EXCLUDE
                )
        });
        let fill = if included {
            if cell_hover {
                theme.load.with_alpha(16)
            } else {
                theme.track
            }
        } else {
            theme.glass
        };
        painter.rounded_rect(cell, radius, fill)?;
        let (border, border_w) = if included {
            (
                theme.load.with_alpha(if cell_hover { 255 } else { 205 }),
                1.5,
            )
        } else if cell_hover {
            (theme.danger.with_alpha(165), 1.25)
        } else {
            (theme.line, 1.0)
        };
        painter.round_rect_stroke(cell, radius, border_w, border)?;
        // Región de toda la tarjeta: se registra antes que los botones para que estos ganen.
        painter.region_with(PDF_PAGE, cell, orig as u64);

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

        // Insignia principal: posición final si está incluida; aspa si está excluida.
        let badge = Rect::new(cell.x + 9.0, cell.y + 9.0, 24.0, 24.0);
        if let Some(pos) = final_position {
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

        // Pie: número original pequeño + girar / mover.
        let foot = Rect::new(
            cell.x + 9.0,
            cell.y + CELL_H - 38.0,
            (CELL_W - 18.0).max(0.0),
            28.0,
        );
        let btn = 24.0;
        let gap = 3.0;
        let right_btn = Rect::new(foot.x + foot.w - btn, foot.y + 2.0, btn, btn);
        let left_btn = Rect::new(right_btn.x - gap - btn, foot.y + 2.0, btn, btn);
        let rot_btn = Rect::new(left_btn.x - gap - btn, foot.y + 2.0, btn, btn);
        let label_w = (rot_btn.x - 4.0 - foot.x).max(0.0);
        if label_w > 8.0 {
            let page_label = fit_text(
                painter,
                &tr_args(
                    "preview.pdf.orig_label",
                    "orig. {n}",
                    &[("n", &(orig + 1).to_string())],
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
            orig as u64,
            rot_btn,
            "\u{E7AD}",
            theme.text,
            hover == Some((PDF_ROTATE, orig as u64)),
        )?;
        let mut arrow_states = [false, false];
        if let Some(pos) = final_position {
            arrow_states[0] = pos > 0;
            arrow_states[1] = pos + 1 < self.included.len();
        }
        for (slot, (glyph, id)) in [("\u{E76B}", PDF_LEFT), ("\u{E76C}", PDF_RIGHT)]
            .into_iter()
            .enumerate()
        {
            let rect = if slot == 0 { left_btn } else { right_btn };
            if arrow_states[slot] {
                draw_mini_button(
                    painter,
                    theme,
                    id,
                    orig as u64,
                    rect,
                    glyph,
                    theme.text,
                    hover == Some((id, orig as u64)),
                )?;
            } else {
                painter.icon(glyph, rect, 11.0, theme.muted_faint, Align::Center)?;
            }
        }
        Ok(())
    }
}

/// Dibuja la miniatura (ya rotada) ajustada al recuadro y devuelve el rectángulo de la imagen.
fn draw_page_thumb(
    painter: &mut Painter<'_>,
    theme: &Theme,
    thumb: &PageThumb,
    box_rect: Rect,
) -> dux_ui::Result<Rect> {
    let pw = thumb.width().max(1) as f32;
    let ph = thumb.height().max(1) as f32;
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
