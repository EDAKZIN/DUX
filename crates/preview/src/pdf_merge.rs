//! Modo «Unir PDF»: lista vertical de los PDF en su orden de unión, con miniatura de la
//! primera página, arrastrar y soltar para reordenar, quitar archivos y añadir más PDF
//! soltándolos en la ventana o con el diálogo «Añadir PDF».

use std::path::{Path, PathBuf};

use dux_core::format::human_bytes;
use dux_ui::Theme;
use dux_ui::painter::{Align, Painter, Rect, TextStyle};

use crate::common::{self, draw_button, fit_text, tr, tr_args};
use crate::pdf_view::{PageThumb, draw_page_thumb, load_pdfium, render_page_thumb};
use crate::{PreviewRequest, PreviewValues};

pub const PDF_MERGE_ITEM: &str = "preview.pdf_merge.item";
pub const PDF_MERGE_REMOVE: &str = "preview.pdf_merge.remove";
pub const PDF_ADD: &str = "preview.pdf_merge.add";

const ROW_H: f32 = 88.0;
const ROW_GAP: f32 = 10.0;
const THUMB_W: f32 = 96.0;
const THUMB_H: f32 = 68.0;
const THUMB_RENDER_W: f32 = 160.0;
const THUMB_RENDER_H: f32 = 120.0;
const GUTTER: f32 = 12.0;
const DRAG_THRESHOLD: f32 = 5.0;
const AUTOSCROLL_EDGE: f32 = 26.0;
const AUTOSCROLL_MAX: f32 = 26.0;

/// Un PDF de la lista de unión.
struct MergeEntry {
    /// Identificador estable (no cambia al reordenar) para regiones y arrastre.
    id: usize,
    path: PathBuf,
    name: String,
    thumb: Option<PageThumb>,
    pages: Option<usize>,
    size: Option<u64>,
    failed: bool,
}

impl MergeEntry {
    fn load(id: usize, path: PathBuf) -> Self {
        let name = common::file_name(&path);
        let size = std::fs::metadata(&path)
            .ok()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len());
        let (thumb, pages, failed) = match load_summary(&path) {
            Ok((thumb, pages)) => (thumb, Some(pages), false),
            Err(detail) => {
                common::log_detail(&format!("unir PDF: {}", path.display()), &detail);
                (None, None, true)
            }
        };
        Self {
            id,
            path,
            name,
            thumb,
            pages,
            size,
            failed,
        }
    }
}

/// Lee un PDF una sola vez y devuelve la miniatura de su primera página y el total.
fn load_summary(path: &Path) -> Result<(Option<PageThumb>, usize), String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let pdfium = load_pdfium()?;
    let document = pdfium
        .load_pdf_from_byte_slice(&bytes, None)
        .map_err(|error| format!("documento PDF no válido ({error:?})"))?;
    let pages = document.pages().len().max(0) as usize;
    if pages == 0 {
        return Ok((None, 0));
    }
    let thumb = render_page_thumb(&document, 0, THUMB_RENDER_W, THUMB_RENDER_H)?;
    Ok((Some(thumb), pages))
}

fn is_pdf_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

#[derive(Clone, Copy, Debug)]
struct MergePress {
    id: usize,
    start: (f32, f32),
}

#[derive(Clone, Copy, Debug)]
struct MergeDrag {
    id: usize,
    origin: usize,
    pointer: (f32, f32),
    /// Hueco de inserción entre los archivos restantes (0..=restantes).
    insert: usize,
}

/// Estado de la vista de unión.
pub(crate) struct MergeState {
    items: Vec<MergeEntry>,
    next_id: usize,
    baseline: Vec<String>,
    scroll: f32,
    list_rect: Option<Rect>,
    press: Option<MergePress>,
    drag: Option<MergeDrag>,
    add_dialog_requested: bool,
}

impl MergeState {
    pub fn load(request: &PreviewRequest) -> Result<(Self, String), String> {
        let files: Vec<String> = match &request.initial {
            PreviewValues::PdfMergeFiles { files } => files
                .iter()
                .map(|file| file.trim().to_string())
                .filter(|file| !file.is_empty())
                .collect(),
            _ => vec![request.path.to_string_lossy().into_owned()],
        };
        if files.len() < 2 {
            return Err(tr(
                "preview.pdf_merge.need_two",
                "Para unir PDF abre al menos dos archivos.",
            ));
        }
        let mut items = Vec::with_capacity(files.len());
        for (index, file) in files.iter().enumerate() {
            items.push(MergeEntry::load(index, PathBuf::from(file)));
        }
        let total_pages: usize = items.iter().filter_map(|entry| entry.pages).sum();
        let subtitle = tr_args(
            "preview.pdf_merge.subtitle",
            "{count} PDF · {pages} páginas en total",
            &[
                ("count", &files.len().to_string()),
                ("pages", &total_pages.to_string()),
            ],
        );
        let state = Self {
            items,
            next_id: files.len(),
            baseline: files,
            scroll: 0.0,
            list_rect: None,
            press: None,
            drag: None,
            add_dialog_requested: false,
        };
        Ok((state, subtitle))
    }

    #[cfg(test)]
    pub(crate) fn files(&self) -> Vec<String> {
        self.current_files()
    }

    #[cfg(test)]
    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    #[cfg(test)]
    pub(crate) fn insert_slot(&self) -> Option<usize> {
        self.drag.map(|drag| drag.insert)
    }

    #[cfg(test)]
    pub(crate) fn item_pages(&self, index: usize) -> Option<usize> {
        self.items.get(index).and_then(|entry| entry.pages)
    }

    pub(crate) fn take_add_dialog_request(&mut self) -> bool {
        std::mem::take(&mut self.add_dialog_requested)
    }

    pub(crate) fn current_files(&self) -> Vec<String> {
        self.items
            .iter()
            .map(|entry| entry.path.to_string_lossy().into_owned())
            .collect()
    }

    pub fn apply_state(&self) -> Option<bool> {
        Some(!self.items.is_empty() && self.current_files() != self.baseline)
    }

    pub fn apply(&self) -> Option<PreviewValues> {
        if self.apply_state() == Some(true) {
            Some(PreviewValues::PdfMergeFiles {
                files: self.current_files(),
            })
        } else {
            None
        }
    }

    pub fn status(&self) -> (String, bool) {
        if self.items.len() < 2 {
            return (
                tr(
                    "preview.pdf_merge.need_two_status",
                    "Añade al menos dos PDF para poder unirlos.",
                ),
                true,
            );
        }
        (String::new(), false)
    }

    fn pitch() -> f32 {
        ROW_H + ROW_GAP
    }

    fn max_scroll(&self) -> f32 {
        let Some(list) = self.list_rect else {
            return 0.0;
        };
        let rows = self.items.len();
        if rows == 0 {
            return 0.0;
        }
        let content_h = rows as f32 * ROW_H + rows.saturating_sub(1) as f32 * ROW_GAP;
        (content_h - list.h).max(0.0)
    }

    /// Indexa la lista a partir del puntero para insertar archivos o soltar un arrastre.
    fn row_slot_at(&self, y: f32) -> Option<usize> {
        let list = self.list_rect?;
        if y < list.y - 4.0 || y > list.y + list.h + 4.0 {
            return None;
        }
        let slot = ((y - list.y + self.scroll) / Self::pitch()).floor();
        let slot = if slot.is_finite() {
            slot.max(0.0) as usize
        } else {
            0
        };
        Some(slot.min(self.items.len()))
    }

    fn insertion_at(&self, y: f32) -> usize {
        let Some(drag) = self.drag else {
            return 0;
        };
        let remaining = self.items.len().saturating_sub(1);
        let Some(slot) = self.row_slot_at(y) else {
            return drag.insert;
        };
        let insert = if slot > drag.origin { slot - 1 } else { slot };
        insert.min(remaining)
    }

    fn move_item_to_slot(&mut self, id: usize, insert: usize) {
        let Some(position) = self.items.iter().position(|entry| entry.id == id) else {
            return;
        };
        let entry = self.items.remove(position);
        let at = insert.min(self.items.len());
        self.items.insert(at, entry);
    }

    /// Añade PDFs soltados o elegidos en el diálogo: los que no son `.pdf` se ignoran y
    /// nunca reemplazan la lista. Si `at` cae sobre la lista se insertan en ese hueco;
    /// si no, van al final.
    pub fn add_paths_at(&mut self, paths: &[String], at: Option<(f32, f32)>) -> bool {
        let pdfs: Vec<String> = paths
            .iter()
            .map(|path| path.trim().to_string())
            .filter(|path| !path.is_empty() && is_pdf_path(path))
            .collect();
        if pdfs.is_empty() {
            return false;
        }
        let in_list = at.and_then(|(x, y)| {
            let list = self.list_rect?;
            (x >= list.x - 12.0 && x <= list.x + list.w + 12.0).then(|| self.row_slot_at(y))?
        });
        let mut insert = in_list.unwrap_or(self.items.len());
        for path in pdfs {
            let id = self.next_id;
            self.next_id += 1;
            let entry = MergeEntry::load(id, PathBuf::from(path));
            let position = insert.min(self.items.len());
            self.items.insert(position, entry);
            insert = position + 1;
        }
        true
    }

    pub fn click(&mut self, id: &'static str, extra: u64, x: f32, y: f32) -> bool {
        match id {
            PDF_ADD => {
                self.add_dialog_requested = true;
                false
            }
            PDF_MERGE_REMOVE => {
                let before = self.items.len();
                self.items.retain(|entry| entry.id != extra as usize);
                self.press = None;
                self.drag = None;
                self.items.len() != before
            }
            PDF_MERGE_ITEM => {
                if self.items.iter().any(|entry| entry.id == extra as usize) {
                    self.press = Some(MergePress {
                        id: extra as usize,
                        start: (x, y),
                    });
                }
                false
            }
            _ => false,
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, held: bool) -> bool {
        let mut changed = false;
        if held {
            if let Some(press) = self.press
                && self.drag.is_none()
                && (x - press.start.0).hypot(y - press.start.1) >= DRAG_THRESHOLD
                && let Some(origin) = self.items.iter().position(|entry| entry.id == press.id)
            {
                self.drag = Some(MergeDrag {
                    id: press.id,
                    origin,
                    pointer: (x, y),
                    insert: origin,
                });
                changed = true;
            }
            if self.drag.is_some() {
                if let Some(drag) = self.drag.as_mut() {
                    drag.pointer = (x, y);
                }
                changed = true;
                if let Some(list) = self.list_rect {
                    let max_scroll = self.max_scroll();
                    let mut scroll = self.scroll;
                    if y < list.y + AUTOSCROLL_EDGE {
                        let t = ((list.y + AUTOSCROLL_EDGE - y) / AUTOSCROLL_EDGE).clamp(0.25, 1.5);
                        scroll -= AUTOSCROLL_MAX * t;
                    } else if y > list.y + list.h - AUTOSCROLL_EDGE {
                        let t = ((y - (list.y + list.h - AUTOSCROLL_EDGE)) / AUTOSCROLL_EDGE)
                            .clamp(0.25, 1.5);
                        scroll += AUTOSCROLL_MAX * t;
                    }
                    let scroll = scroll.clamp(0.0, max_scroll);
                    if (scroll - self.scroll).abs() > 0.01 {
                        self.scroll = scroll;
                        changed = true;
                    }
                }
                let insert = self.insertion_at(y);
                if let Some(drag) = self.drag.as_mut()
                    && drag.insert != insert
                {
                    drag.insert = insert;
                    changed = true;
                }
            }
            return changed;
        }
        if let Some(drag) = self.drag.take() {
            self.press = None;
            self.move_item_to_slot(drag.id, drag.insert);
            let pitch = Self::pitch();
            let max_scroll = self.max_scroll();
            self.scroll = ((self.scroll / pitch).round() * pitch).clamp(0.0, max_scroll);
            return true;
        }
        self.press.take();
        false
    }

    pub fn end_drag(&mut self) -> bool {
        let was_dragging = self.drag.take().is_some();
        self.press = None;
        if was_dragging {
            let pitch = Self::pitch();
            let max_scroll = self.max_scroll();
            self.scroll = ((self.scroll / pitch).round() * pitch).clamp(0.0, max_scroll);
        }
        was_dragging
    }

    pub fn wheel(&mut self, delta: i32) -> bool {
        if delta == 0 || self.drag.is_some() || self.list_rect.is_none() {
            return false;
        }
        let max_scroll = self.max_scroll();
        if max_scroll <= 0.0 {
            return false;
        }
        let pitch = Self::pitch();
        let notches = (delta as f32 / 120.0).abs().max(1.0).round();
        let next = if delta > 0 {
            self.scroll - notches * pitch
        } else {
            self.scroll + notches * pitch
        };
        let next = next.clamp(0.0, max_scroll);
        let changed = (next - self.scroll).abs() > 0.01;
        self.scroll = next;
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
            self.list_rect = None;
            return Ok(());
        }
        let mut y = body.y + 14.0;
        let toolbar_h = 34.0;
        let add_label = tr("preview.pdf_merge.add", "Añadir PDF");
        let add_w = (painter.measure_text(&add_label, 12.5, 600) + 32.0).max(110.0);
        let add_rect = Rect::new(x + w - add_w, y, add_w, toolbar_h);
        draw_button(
            painter,
            theme,
            PDF_ADD,
            0,
            add_rect,
            &add_label,
            false,
            true,
            hover == Some((PDF_ADD, 0)),
        )?;
        let hint_w = (add_rect.x - 12.0 - x).max(0.0);
        if hint_w > 40.0 {
            let hint = fit_text(
                painter,
                &tr(
                    "preview.pdf_merge.hint",
                    "Arrastra para ordenar · Suelta más PDF aquí",
                ),
                hint_w,
                12.0,
                500,
            );
            if !hint.is_empty() {
                painter.text(
                    &hint,
                    Rect::new(x, y, hint_w, toolbar_h),
                    TextStyle::new(12.0, 500, theme.muted, Align::Left),
                )?;
            }
        }
        y += toolbar_h + 10.0;
        let avail_h = (body.y + body.h - 12.0 - y).max(0.0);
        if avail_h < 40.0 {
            self.list_rect = None;
            return Ok(());
        }
        let list = Rect::new(x, y, w, avail_h);
        self.list_rect = Some(list);
        let rows = self.items.len();
        let pitch = Self::pitch();
        let content_h = if rows == 0 {
            0.0
        } else {
            rows as f32 * ROW_H + rows.saturating_sub(1) as f32 * ROW_GAP
        };
        let max_scroll = (content_h - list.h).max(0.0);
        let dragging = self.drag.is_some();
        if dragging {
            self.scroll = if self.scroll.is_finite() {
                self.scroll.clamp(0.0, max_scroll)
            } else {
                0.0
            };
        } else {
            let first = if self.scroll.is_finite() {
                (self.scroll / pitch).round().max(0.0) as usize
            } else {
                0
            };
            self.scroll = (first as f32 * pitch).min(max_scroll);
        }
        let scroll = self.scroll;
        let card_w = (list.w - if max_scroll > 0.0 { GUTTER } else { 0.0 }).max(40.0);
        let drag_id = self.drag.map(|drag| drag.id);

        if rows == 0 {
            let empty = tr(
                "preview.pdf_merge.empty",
                "No hay PDF en la lista. Suelta archivos PDF aquí o pulsa «Añadir PDF».",
            );
            let empty = fit_text(painter, &empty, list.w - 24.0, 12.5, 500);
            painter.text(
                &empty,
                Rect::new(list.x, list.y + 30.0, list.w, 24.0),
                TextStyle::new(12.5, 500, theme.muted, Align::Center),
            )?;
        }

        painter.push_clip(list);
        for (index, entry) in self.items.iter().enumerate() {
            let row_y = list.y + index as f32 * pitch - scroll;
            if row_y + ROW_H < list.y - 1.0 || row_y > list.y + list.h + 1.0 {
                continue;
            }
            let rect = Rect::new(list.x, row_y, card_w, ROW_H);
            if drag_id == Some(entry.id) {
                painter.rounded_rect(rect, 12.0, theme.load.with_alpha(24))?;
                painter.round_rect_stroke(rect, 12.0, 1.5, theme.load.with_alpha(165))?;
                continue;
            }
            let item_hover =
                hover.is_some_and(|(id, extra)| id == PDF_MERGE_ITEM && extra == entry.id as u64);
            let remove_hover =
                hover.is_some_and(|(id, extra)| id == PDF_MERGE_REMOVE && extra == entry.id as u64);
            self.draw_row(painter, theme, rect, entry, item_hover, remove_hover, true)?;
        }
        painter.pop_clip();
        common::draw_scrollbar(
            painter,
            theme,
            Rect::new(list.x + list.w - 8.0, list.y, 8.0, list.h),
            scroll,
            max_scroll,
            content_h,
        )?;

        // Indicador de inserción entre filas (la fila arrastrada deja un hueco en su sitio).
        if let Some(insert) = self.drag.map(|drag| drag.insert)
            && let Some(bar) = self.insertion_bar(insert, card_w)
        {
            painter.push_clip(Rect::new(
                body.x + 1.0,
                body.y + 1.0,
                (body.w - 2.0).max(0.0),
                (body.h - 2.0).max(0.0),
            ));
            let halo = Rect::new(bar.x, bar.y - 3.0, bar.w, bar.h + 6.0);
            painter.rounded_rect(halo, 5.0, theme.load.with_alpha(64))?;
            painter.rounded_rect(bar, 2.0, theme.load)?;
            painter.rounded_rect(
                Rect::new(bar.x - 1.0, bar.y - 4.0, 8.0, 8.0),
                4.0,
                theme.load,
            )?;
            painter.rounded_rect(
                Rect::new(bar.x + bar.w - 7.0, bar.y - 4.0, 8.0, 8.0),
                4.0,
                theme.load,
            )?;
            painter.pop_clip();
        }
        Ok(())
    }

    /// Barra horizontal del hueco de inserción entre filas.
    fn insertion_bar(&self, insert: usize, card_w: f32) -> Option<Rect> {
        let drag = self.drag?;
        let list = self.list_rect?;
        let rows = self.items.len();
        let remaining = rows.saturating_sub(1);
        let insert = insert.min(remaining);
        let pitch = Self::pitch();
        let y = if remaining == 0 {
            list.y + 6.0 - self.scroll
        } else if insert < remaining {
            let full = if insert < drag.origin {
                insert
            } else {
                insert + 1
            };
            list.y + full as f32 * pitch - self.scroll - ROW_GAP / 2.0 - 2.0
        } else {
            let last_full = if drag.origin == rows.saturating_sub(1) {
                rows.saturating_sub(2)
            } else {
                rows.saturating_sub(1)
            };
            list.y + last_full as f32 * pitch - self.scroll + ROW_H + ROW_GAP / 2.0 - 2.0
        };
        let bar = Rect::new(list.x + 2.0, y, (card_w - 4.0).max(10.0), 4.0);
        if bar.y + bar.h < list.y || bar.y > list.y + list.h {
            return None;
        }
        Some(bar)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        rect: Rect,
        entry: &MergeEntry,
        item_hover: bool,
        remove_hover: bool,
        interactive: bool,
    ) -> dux_ui::Result<()> {
        let fill = if item_hover {
            theme.load.with_alpha(14)
        } else {
            theme.track
        };
        painter.rounded_rect(rect, 12.0, fill)?;
        painter.round_rect_stroke(
            rect,
            12.0,
            if item_hover { 1.5 } else { 1.0 },
            if item_hover {
                theme.load.with_alpha(205)
            } else {
                theme.line
            },
        )?;
        if interactive {
            // La región de la fila se registra antes que sus botones para que estos ganen.
            painter.region_with(PDF_MERGE_ITEM, rect, entry.id as u64);
        }

        // Agarre de arrastre: tres trazos horizontales.
        let grip_x = rect.x + 12.0;
        let center_y = rect.y + ROW_H / 2.0;
        for offset in [-6.0_f32, 0.0, 6.0] {
            painter.rounded_rect(
                Rect::new(grip_x, center_y + offset - 1.0, 9.0, 2.0),
                1.0,
                theme.muted_faint,
            )?;
        }

        let box_rect = Rect::new(
            rect.x + 30.0,
            rect.y + (ROW_H - THUMB_H) / 2.0,
            THUMB_W,
            THUMB_H,
        );
        if let Some(thumb) = &entry.thumb {
            draw_page_thumb(painter, theme, thumb, box_rect)?;
        } else {
            painter.rounded_rect(box_rect, 7.0, theme.glass)?;
            painter.round_rect_stroke(box_rect, 7.0, 1.0, theme.line)?;
            painter.icon("\u{E8A5}", box_rect, 22.0, theme.muted_faint, Align::Center)?;
        }

        let text_x = box_rect.x + THUMB_W + 14.0;
        let remove_rect = Rect::new(rect.x + rect.w - 42.0, center_y - 15.0, 30.0, 30.0);
        let right = if interactive {
            remove_rect.x - 8.0
        } else {
            rect.x + rect.w - 12.0
        };
        let text_w = (right - text_x).max(0.0);
        if text_w > 12.0 {
            let name = fit_text(painter, &entry.name, text_w, 13.5, 600);
            painter.text(
                &name,
                Rect::new(text_x, rect.y + 17.0, text_w, 22.0),
                TextStyle::new(13.5, 600, theme.text, Align::Left),
            )?;
            let detail = if entry.failed {
                tr("preview.pdf_merge.unreadable", "No se pudo leer este PDF")
            } else {
                let mut parts: Vec<String> = Vec::new();
                if let Some(pages) = entry.pages {
                    parts.push(if pages == 1 {
                        tr("preview.pdf.page_one", "1 página")
                    } else {
                        tr_args(
                            "preview.pdf.page_count",
                            "{total} páginas",
                            &[("total", &pages.to_string())],
                        )
                    });
                }
                if let Some(size) = entry.size {
                    parts.push(human_bytes(size));
                }
                parts.join(" · ")
            };
            let color = if entry.failed {
                theme.warning()
            } else {
                theme.muted
            };
            let detail = fit_text(painter, &detail, text_w, 11.5, 400);
            painter.text(
                &detail,
                Rect::new(text_x, rect.y + 42.0, text_w, 18.0),
                TextStyle::new(11.5, 400, color, Align::Left),
            )?;
        }

        if interactive {
            let fill = if remove_hover {
                theme.glass_hover
            } else {
                theme.glass_strong
            };
            painter.rounded_rect(remove_rect, 8.0, fill)?;
            painter.round_rect_stroke(remove_rect, 8.0, 1.0, theme.border)?;
            painter.icon(
                "\u{E74D}",
                remove_rect,
                13.0,
                if remove_hover {
                    theme.danger
                } else {
                    theme.text
                },
                Align::Center,
            )?;
            painter.region_with(PDF_MERGE_REMOVE, remove_rect, entry.id as u64);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/pdf_merge_tests.rs"]
mod tests;
