//! Panel de Tareas: alta rapida, filtros, lista con casillas y detalle editable.
//!
//! Regiones de hit-test registradas:
//! - `todo.new`: campo de nueva tarea; `todo.add`: boton "+ Anadir".
//! - `todo.filter.all`, `todo.filter.pending`, `todo.filter.done`: filtros.
//! - `todo.item`: fila de la lista (`extra` = indice en la lista visible).
//! - `todo.toggle` y `todo.delete`: casilla y eliminar de cada fila (`extra` = indice).
//! - `todo.title`, `todo.notes`, `todo.due`: campos del detalle.
//! - `todo.priority.low`, `todo.priority.normal`, `todo.priority.high`: prioridad.
//! - `todo.due.apply`: boton "Aplicar"; `todo.clear_completed`: pie.
//!
//! Layout: dos columnas (lista izquierda, detalle derecha) si `size.0 >= 720`;
//! si no, una sola columna con la lista arriba y el detalle debajo.
//! El vencimiento se interpreta al pulsar Enter, al pulsar "Aplicar" o al salir del
//! campo (Tab, clic en otro control o cambio de seleccion); el resto de campos se
//! guardan en cada edicion. El cursor queda fijo (`blink_on = true`).

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Datelike, Local, TimeZone, Timelike};
use dux_core::i18n;
use dux_core::natural;
use dux_ui::form::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
};
use dux_ui::input::{Key, TextArea, TextEdit, TextField};
use dux_ui::list::{ListState, draw_list};
use dux_ui::painter::{Align, Painter, Rect, Region, TextStyle};
use dux_ui::widgets;
use dux_ui::{Result, Rgba, Theme};

use crate::{Priority, TodoItem, TodoStore};

/// Campo de nueva tarea.
pub const NEW_TASK: &str = "todo.new";
/// Boton "+ Anadir".
pub const ADD: &str = "todo.add";
/// Filtro Todas.
pub const FILTER_ALL: &str = "todo.filter.all";
/// Filtro Pendientes.
pub const FILTER_PENDING: &str = "todo.filter.pending";
/// Filtro Completadas.
pub const FILTER_DONE: &str = "todo.filter.done";
/// Fila de la lista (`extra` = indice en la lista visible).
pub const ITEM: &str = "todo.item";
/// Casilla de una fila (`extra` = indice en la lista visible).
pub const TOGGLE: &str = "todo.toggle";
/// Boton eliminar de una fila (`extra` = indice en la lista visible).
pub const DELETE: &str = "todo.delete";
/// Campo de titulo del detalle.
pub const TITLE: &str = "todo.title";
/// Campo de notas del detalle.
pub const NOTES: &str = "todo.notes";
/// Prioridad baja.
pub const PRIORITY_LOW: &str = "todo.priority.low";
/// Prioridad normal.
pub const PRIORITY_NORMAL: &str = "todo.priority.normal";
/// Prioridad alta.
pub const PRIORITY_HIGH: &str = "todo.priority.high";
/// Campo de vencimiento del detalle.
pub const DUE: &str = "todo.due";
/// Boton "Aplicar" del vencimiento.
pub const DUE_APPLY: &str = "todo.due.apply";
/// Boton "Limpiar completadas" del pie.
pub const CLEAR_COMPLETED: &str = "todo.clear_completed";

const VK_A: u32 = 0x41;
const VK_Y: u32 = 0x59;
const VK_Z: u32 = 0x5A;

const PAD: f32 = 24.0;
const CONTENT_TOP: f32 = 82.0;
const ROW_H: f32 = 56.0;
const EMBED_PAD: f32 = 14.0;
const EMBED_TOP: f32 = 6.0;
const EMBED_ROW_H: f32 = 46.0;
/// Ancho util embebido a partir del cual lista y detalle van en dos columnas.
const EMBED_TWO_COL_MIN: f32 = 432.0;
const ICON_TASKS: &str = "\u{E8FD}";
const ICON_CHECK: &str = "\u{E73E}";

fn embed_two_columns(content_w: f32) -> bool {
    content_w >= EMBED_TWO_COL_MIN
}

/// Color opaco que aproxima `glass_strong` sobre el fondo de la isla. Los campos dibujan
/// su borde bajo el relleno, asi que el relleno debe taparlo (no puede ser translucido).
fn glass_fill(theme: &Theme) -> Rgba {
    let base = theme.window;
    let top = theme.glass_strong;
    let a = u32::from(top.3);
    let inv = 255 - a;
    Rgba(
        ((u32::from(top.0) * a + u32::from(base.0) * inv) / 255) as u8,
        ((u32::from(top.1) * a + u32::from(base.1) * inv) / 255) as u8,
        ((u32::from(top.2) * a + u32::from(base.2) * inv) / 255) as u8,
        255,
    )
}

/// Tarjeta: opaca en ventana y de vidrio con borde interior en modo embebido.
fn draw_card(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, embedded: bool) -> Result<()> {
    if embedded {
        painter.rounded_rect(rect, 14.0, theme.line)?;
        let inner = Rect::new(
            rect.x + 1.0,
            rect.y + 1.0,
            (rect.w - 2.0).max(0.0),
            (rect.h - 2.0).max(0.0),
        );
        painter.rounded_rect(inner, 13.0, theme.glass)
    } else {
        painter.rounded_rect(rect, 16.0, theme.card)
    }
}

/// Accion que la app debe ejecutar tras un clic del panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelAction {
    /// Copiar el texto indicado al portapapeles; reservado, hoy este panel no lo emite.
    Copy(String),
    /// Abrir una ruta o URL; reservado, este panel hoy no lo emite.
    Open(String),
}

/// Filtro de la lista de tareas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoFilter {
    All,
    Pending,
    Done,
}

/// Campo enfocado del panel de tareas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoFocus {
    NewTask,
    Title,
    Notes,
    Due,
}

/// Estado de interpretacion del texto de vencimiento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DuePreview {
    Empty,
    Valid(i64),
    Invalid,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn map_key(vk: u32) -> Option<Key> {
    Some(match vk {
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_RETURN => Key::Enter,
        _ => return None,
    })
}

/// Formatea una marca en ms como `dd/mm HH:MM` en hora local.
fn format_due(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => format!(
            "{:02}/{:02} {:02}:{:02}",
            dt.day(),
            dt.month(),
            dt.hour(),
            dt.minute()
        ),
        None => String::new(),
    }
}

fn parse_due(text: &str) -> DuePreview {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return DuePreview::Empty;
    }
    let Some(naive) = natural::parse(trimmed, Local::now().naive_local()) else {
        return DuePreview::Invalid;
    };
    match Local.from_local_datetime(&naive).earliest() {
        Some(dt) => DuePreview::Valid(dt.timestamp_millis()),
        None => DuePreview::Invalid,
    }
}

fn priority_index(priority: Priority) -> usize {
    match priority {
        Priority::Low => 0,
        Priority::Normal => 1,
        Priority::High => 2,
    }
}

struct RowInfo {
    title: String,
    done: bool,
    priority: Priority,
    due_at: Option<i64>,
}

/// Texto de la linea secundaria de una fila y si esta vencida.
fn row_subline(info: &RowInfo, now_ms: i64) -> Option<(String, bool)> {
    let mut parts: Vec<String> = Vec::new();
    match info.priority {
        Priority::Low => parts.push(i18n::t("todo.priority.low")),
        Priority::High => parts.push(i18n::t("todo.priority.high")),
        Priority::Normal => {}
    }
    let mut overdue = false;
    if let Some(due) = info.due_at {
        let formatted = format_due(due);
        if !formatted.is_empty() {
            parts.push(formatted);
            overdue = !info.done && due < now_ms;
        }
    }
    (!parts.is_empty()).then(|| (parts.join(" \u{00B7} "), overdue))
}

/// Cajas calculadas del detalle. `compact` corresponde al layout en una columna.
struct DetailRects {
    title: Rect,
    notes: Option<Rect>,
    priority_label: Option<Rect>,
    priority: Rect,
    due: Rect,
    apply: Rect,
    hint: Option<Rect>,
}

fn detail_layout(card: Rect, compact: bool) -> Option<DetailRects> {
    let pad = if compact { 10.0 } else { 14.0 };
    let inner_x = card.x + pad;
    let inner_y = card.y + pad;
    let inner_w = (card.w - pad * 2.0).max(0.0);
    let inner_h = (card.h - pad * 2.0).max(0.0);
    if inner_w < 140.0 || inner_h < 24.0 {
        return None;
    }
    let apply_w = if compact { 64.0 } else { 72.0 };
    if compact {
        let title_h = 28.0;
        let row_h = 26.0;
        let gap = 6.0;
        let small_gap = 4.0;
        let hint_h = 14.0;
        if inner_h < title_h + gap + row_h {
            return None;
        }
        let has_hint = inner_h >= title_h + gap + row_h + small_gap + hint_h;
        let row_y = if has_hint {
            inner_y + inner_h - hint_h - small_gap - row_h
        } else {
            inner_y + inner_h - row_h
        };
        let hint =
            has_hint.then(|| Rect::new(inner_x, inner_y + inner_h - hint_h, inner_w, hint_h));
        let title = Rect::new(inner_x, inner_y, inner_w, title_h);
        let notes_top = inner_y + title_h + gap;
        let notes_bottom = row_y - gap;
        let notes = (notes_bottom - notes_top >= 22.0)
            .then(|| Rect::new(inner_x, notes_top, inner_w, notes_bottom - notes_top));

        let show_label = inner_w >= 470.0;
        let label_w = if show_label { 68.0 } else { 0.0 };
        let label_gap = if show_label { 8.0 } else { 0.0 };
        let seg_w = (inner_w - label_w - label_gap - apply_w - 16.0 - 100.0).clamp(84.0, 156.0);
        let due_w = inner_w - label_w - label_gap - seg_w - 8.0 - 6.0 - apply_w;
        if due_w < 40.0 {
            return None;
        }
        let priority_label = show_label.then(|| Rect::new(inner_x, row_y, label_w, row_h));
        let priority_x = inner_x + label_w + label_gap;
        let priority = Rect::new(priority_x, row_y, seg_w, row_h);
        let due = Rect::new(priority_x + seg_w + 8.0, row_y, due_w, row_h);
        let apply = Rect::new(inner_x + inner_w - apply_w, row_y, apply_w, row_h);
        Some(DetailRects {
            title,
            notes,
            priority_label,
            priority,
            due,
            apply,
            hint,
        })
    } else {
        let title_h = 36.0;
        let row_h = 32.0;
        let gap = 10.0;
        let small_gap = 4.0;
        let hint_h = 16.0;
        let fixed = title_h + gap + row_h + 8.0 + row_h + small_gap + hint_h;
        if inner_h < fixed {
            return None;
        }
        let title = Rect::new(inner_x, inner_y, inner_w, title_h);
        let hint_y = inner_y + inner_h - hint_h;
        let due_y = hint_y - small_gap - row_h;
        let priority_y = due_y - 8.0 - row_h;
        let notes_top = inner_y + title_h + gap;
        let notes_bottom = priority_y - gap;
        let notes = (notes_bottom - notes_top >= 24.0)
            .then(|| Rect::new(inner_x, notes_top, inner_w, notes_bottom - notes_top));
        let label_w = 76.0;
        let priority_label = Some(Rect::new(inner_x, priority_y, label_w, row_h));
        let seg_w = (inner_w - label_w - 10.0).clamp(120.0, 210.0);
        let priority = Rect::new(inner_x + label_w + 10.0, priority_y, seg_w, row_h);
        let due_w = (inner_w - apply_w - 6.0).max(40.0);
        let due = Rect::new(inner_x, due_y, due_w, row_h);
        let apply = Rect::new(inner_x + inner_w - apply_w, due_y, apply_w, row_h);
        let hint = Some(Rect::new(inner_x, hint_y, inner_w, hint_h));
        Some(DetailRects {
            title,
            notes,
            priority_label,
            priority,
            due,
            apply,
            hint,
        })
    }
}

/// Detalle embebido en dos columnas: titulo, notas (si caben), prioridad y vencimiento
/// apilados para que los controles no se aprieten en un ancho menor.
fn detail_layout_embedded(card: Rect) -> Option<DetailRects> {
    let pad = 10.0;
    let inner_x = card.x + pad;
    let inner_y = card.y + pad;
    let inner_w = (card.w - pad * 2.0).max(0.0);
    let inner_h = (card.h - pad * 2.0).max(0.0);
    if inner_w < 140.0 || inner_h < 80.0 {
        return None;
    }
    let title_h = 28.0;
    let row_h = 26.0;
    let gap = 6.0;
    let row_gap = 6.0;
    let small_gap = 4.0;
    let hint_h = 14.0;
    let apply_w = 64.0;
    let min_without_notes = title_h + gap + row_h + row_gap + row_h;
    if inner_h < min_without_notes {
        return None;
    }
    // Aviso de vencimiento solo si ademas cabe al menos una linea de notas.
    let min_notes = 34.0;
    let has_hint = inner_h >= min_without_notes + min_notes + gap + small_gap + hint_h;
    let bottom = inner_y + inner_h;
    let (hint, rows_bottom) = if has_hint {
        (
            Some(Rect::new(inner_x, bottom - hint_h, inner_w, hint_h)),
            bottom - hint_h - small_gap,
        )
    } else {
        (None, bottom)
    };
    let due_y = rows_bottom - row_h;
    let priority_y = due_y - row_gap - row_h;
    let notes_top = inner_y + title_h + gap;
    let notes_bottom = priority_y - gap;
    let notes = (notes_bottom - notes_top >= min_notes)
        .then(|| Rect::new(inner_x, notes_top, inner_w, notes_bottom - notes_top));
    let label_w = 68.0;
    let priority_label = Some(Rect::new(inner_x, priority_y, label_w, row_h));
    let priority_x = inner_x + label_w + 8.0;
    let seg_w = (inner_w - label_w - 8.0).clamp(120.0, 210.0);
    let priority = Rect::new(priority_x, priority_y, seg_w, row_h);
    let due_w = (inner_w - apply_w - 6.0).max(40.0);
    let due = Rect::new(inner_x, due_y, due_w, row_h);
    let apply = Rect::new(inner_x + inner_w - apply_w, due_y, apply_w, row_h);
    Some(DetailRects {
        title: Rect::new(inner_x, inner_y, inner_w, title_h),
        notes,
        priority_label,
        priority,
        due,
        apply,
        hint,
    })
}

/// Panel de Tareas con su almacen abierto.
pub struct TodoPanel {
    store: TodoStore,
    new_task: TextField,
    detail_title: TextField,
    detail_notes: TextArea,
    detail_due: TextField,
    filter: TodoFilter,
    focus: Option<TodoFocus>,
    selected_id: Option<String>,
    visible_ids: Vec<String>,
    list_state: ListState,
    due_preview: DuePreview,
    error: Option<String>,
    regions: Vec<Region>,
    list_rect: Rect,
    list_row_h: f32,
}

impl TodoPanel {
    /// Crea el panel con el almacen abierto, filtro Todas y la primera tarea seleccionada.
    pub fn new(store: TodoStore) -> Self {
        let mut panel = Self {
            store,
            new_task: TextField::new(true),
            detail_title: TextField::new(true),
            detail_notes: TextArea::new(),
            detail_due: TextField::new(true),
            filter: TodoFilter::All,
            focus: None,
            selected_id: None,
            visible_ids: Vec::new(),
            list_state: ListState::new(),
            due_preview: DuePreview::Empty,
            error: None,
            regions: Vec::new(),
            list_rect: Rect::default(),
            list_row_h: ROW_H,
        };
        // Cursor fijo para no depender de un temporizador de parpadeo.
        panel.new_task.blink_on = true;
        panel.detail_title.blink_on = true;
        panel.detail_notes.blink_on = true;
        panel.detail_due.blink_on = true;
        panel.refresh_visible();
        panel.focus = Some(TodoFocus::NewTask);
        panel
    }

    /// Devuelve el almacen para guardar o cerrar la vista.
    pub fn into_store(self) -> TodoStore {
        self.store
    }

    pub fn store(&self) -> &TodoStore {
        &self.store
    }

    pub fn focus(&self) -> Option<TodoFocus> {
        self.focus
    }

    pub fn filter(&self) -> TodoFilter {
        self.filter
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected_id.as_deref()
    }

    /// Ids visibles segun el filtro activo, en orden del almacen.
    pub fn visible_ids(&self) -> &[String] {
        &self.visible_ids
    }

    /// Vencimiento interpretado del texto actual del campo (si es valido).
    pub fn due_preview_ms(&self) -> Option<i64> {
        match self.due_preview {
            DuePreview::Valid(ms) => Some(ms),
            _ => None,
        }
    }

    /// Verdadero si el texto de vencimiento actual no se entiende.
    pub fn due_invalid(&self) -> bool {
        matches!(self.due_preview, DuePreview::Invalid)
    }

    /// Crea una tarea con el texto del campo de nueva tarea y lo limpia.
    /// Si el filtro era Completadas vuelve a Todas para que la nueva tarea se vea.
    pub fn add_from_input(&mut self) -> bool {
        let title = self.new_task.edit.text().trim().to_string();
        if title.is_empty() {
            return false;
        }
        self.commit_due_if_focused();
        match self.store.add(title, now_ms()) {
            Ok(item) => {
                self.error = None;
                self.new_task.edit.clear();
                self.new_task.scroll = 0.0;
                if self.filter == TodoFilter::Done {
                    self.filter = TodoFilter::All;
                }
                self.selected_id = Some(item.id);
                self.refresh_visible();
                self.list_state.scroll_to(
                    self.selected_index().unwrap_or(0),
                    ROW_H,
                    self.visible_ids.len(),
                    self.list_rect.h,
                );
                self.load_detail();
                self.focus = Some(TodoFocus::NewTask);
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("todo.save_error"), error));
                false
            }
        }
    }

    /// Cambia el filtro activo. Devuelve si cambio.
    pub fn set_filter(&mut self, filter: TodoFilter) -> bool {
        if self.filter == filter {
            return false;
        }
        self.commit_due_if_focused();
        self.filter = filter;
        self.refresh_visible();
        true
    }

    /// Rota el filtro Todas -> Pendientes -> Completadas -> Todas.
    pub fn cycle_filter(&mut self) -> bool {
        let next = match self.filter {
            TodoFilter::All => TodoFilter::Pending,
            TodoFilter::Pending => TodoFilter::Done,
            TodoFilter::Done => TodoFilter::All,
        };
        self.set_filter(next)
    }

    /// Selecciona la tarea en la posicion `index` de la lista visible.
    pub fn select(&mut self, index: usize) -> bool {
        let Some(id) = self.visible_ids.get(index).cloned() else {
            return false;
        };
        if self.selected_id.as_deref() == Some(id.as_str()) {
            self.list_state.selected = Some(index);
            return false;
        }
        self.commit_due_if_focused();
        self.selected_id = Some(id);
        self.list_state.selected = Some(index);
        self.load_detail();
        true
    }

    /// Alterna completada/pendiente la tarea en `index` de la lista visible.
    pub fn toggle_index(&mut self, index: usize) -> bool {
        let Some(id) = self.visible_ids.get(index).cloned() else {
            return false;
        };
        self.commit_due_if_focused();
        match self.store.toggle(&id, now_ms()) {
            Ok(_) => {
                self.error = None;
                self.refresh_visible();
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("todo.save_error"), error));
                false
            }
        }
    }

    /// Elimina la tarea en `index` de la lista visible; si era la seleccionada pasa
    /// a la siguiente visible (o a la anterior si era la ultima).
    pub fn delete_index(&mut self, index: usize) -> bool {
        let Some(id) = self.visible_ids.get(index).cloned() else {
            return false;
        };
        self.commit_due_if_focused();
        match self.store.delete(&id) {
            Ok(true) => {
                self.error = None;
                if self.selected_id.as_deref() == Some(id.as_str()) {
                    self.visible_ids = self.compute_visible_ids();
                    self.selected_id = if self.visible_ids.is_empty() {
                        None
                    } else {
                        Some(self.visible_ids[index.min(self.visible_ids.len() - 1)].clone())
                    };
                    self.list_state.selected = self.selected_index();
                    self.load_detail();
                    if self.selected_id.is_none() {
                        self.focus = Some(TodoFocus::NewTask);
                    }
                } else {
                    self.refresh_visible();
                }
                true
            }
            Ok(false) => false,
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("todo.save_error"), error));
                false
            }
        }
    }

    /// Elimina todas las completadas y devuelve cuantas se borraron.
    pub fn clear_completed(&mut self) -> usize {
        self.commit_due_if_focused();
        match self.store.clear_completed() {
            Ok(removed) if removed > 0 => {
                self.error = None;
                self.refresh_visible();
                removed
            }
            Ok(_) => 0,
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("todo.save_error"), error));
                0
            }
        }
    }

    /// Cambia la prioridad de la tarea seleccionada.
    pub fn set_priority(&mut self, priority: Priority) -> bool {
        if self.selected_id.is_none() {
            return false;
        }
        let current = self.selected_priority();
        if current == Some(priority) {
            return false;
        }
        self.commit_due_if_focused();
        if self.update_selected(|item| item.priority = priority) {
            self.refresh_visible();
            true
        } else {
            false
        }
    }

    /// Escribe el texto de vencimiento de la tarea seleccionada y recalcula la vista
    /// previa; no persiste hasta `apply_due`.
    pub fn set_due_text(&mut self, text: &str) -> bool {
        if self.selected_id.is_none() {
            return false;
        }
        let changed = self.detail_due.edit.text() != text;
        if changed {
            self.detail_due.edit.set_text(text);
            self.detail_due.scroll = 0.0;
        }
        self.refresh_due_preview();
        changed
    }

    /// Interpreta y guarda el texto de vencimiento actual: vacio = sin fecha, una
    /// fecha natural valida = `due_at`; un texto invalido no modifica la tarea.
    pub fn apply_due(&mut self) -> bool {
        if self.selected_id.is_none() {
            return false;
        }
        let before = self.due_preview;
        let preview = parse_due(self.detail_due.edit.text());
        self.due_preview = preview;
        let due_at = match preview {
            DuePreview::Empty => None,
            DuePreview::Valid(ms) => Some(ms),
            DuePreview::Invalid => return before != preview,
        };
        let current = self
            .selected_id
            .as_ref()
            .and_then(|id| self.store.get(id))
            .and_then(|item| item.due_at);
        if current == due_at {
            return before != preview;
        }
        if self.update_selected(|item| item.due_at = due_at) {
            self.refresh_visible();
            true
        } else {
            false
        }
    }

    /// Dibuja la vista completa en `size` DIPs y recalcula las regiones.
    pub fn draw(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        painter.clear(theme.window);
        self.draw_body(painter, theme, size, false)
    }

    /// Dibuja solo el contenido dentro de la isla (sin fondo ni cabecera) en modo compacto.
    pub fn draw_embedded(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
    ) -> Result<()> {
        self.draw_body(painter, theme, size, true)
    }

    /// Verdadero si hay un campo de texto enfocado.
    pub fn is_typing(&self) -> bool {
        self.focus.is_some()
    }

    /// Enciende o apaga el cursor de los campos de texto (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.new_task.blink_on = on;
        self.detail_title.blink_on = on;
        self.detail_notes.blink_on = on;
        self.detail_due.blink_on = on;
    }

    fn draw_body(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Result<()> {
        let (width, height) = size;
        self.regions.clear();
        self.list_state.selected = self.selected_index();
        let now = now_ms();
        // En modo embebido los campos usan un vidrio oscuro en vez de tarjeta opaca.
        let field_theme = if embedded {
            Theme {
                card: glass_fill(theme),
                ..*theme
            }
        } else {
            *theme
        };
        let pad = if embedded { EMBED_PAD } else { PAD };

        if !embedded {
            // Cabecera.
            let icon_rect = Rect::new(PAD, 20.0, 30.0, 30.0);
            painter.rounded_rect(icon_rect, 9.0, theme.accent_soft)?;
            painter.icon(ICON_TASKS, icon_rect, 15.0, theme.accent, Align::Center)?;
            let title_w = (width - PAD * 2.0 - 44.0).max(0.0);
            painter.text(
                &i18n::t("todo.title"),
                Rect::new(PAD + 42.0, 14.0, title_w, 36.0),
                TextStyle::new(26.0, 700, theme.text, Align::Left),
            )?;
            painter.text(
                &i18n::t("todo.subtitle"),
                Rect::new(PAD + 42.0, 50.0, title_w, 18.0),
                TextStyle::new(12.5, 400, theme.muted, Align::Left),
            )?;
        }

        let content_w = (width - pad * 2.0).max(0.0);
        if content_w < 160.0 {
            return Ok(());
        }

        // Fila de nueva tarea.
        let new_y = if embedded { EMBED_TOP } else { CONTENT_TOP };
        let new_h = if embedded { 32.0 } else { 34.0 };
        let add_label = i18n::t("todo.add");
        let add_w = (painter.measure_text(&add_label, if embedded { 12.5 } else { 13.0 }, 600)
            + if embedded { 28.0 } else { 32.0 })
        .clamp(
            if embedded { 84.0 } else { 96.0 },
            if embedded { 150.0 } else { 170.0 },
        );
        let add_rect = Rect::new(pad + content_w - add_w, new_y, add_w, new_h);
        let field_w = (content_w - add_w - 8.0).max(0.0);
        if field_w > 30.0 {
            let field_rect = Rect::new(pad, new_y, field_w, new_h);
            let placeholder = i18n::t("todo.new.placeholder");
            self.new_task.draw(
                painter,
                &field_theme,
                NEW_TASK,
                field_rect,
                self.focus == Some(TodoFocus::NewTask),
                Some(&placeholder),
            )?;
            self.regions.push(Region {
                id: NEW_TASK,
                rect: field_rect,
                extra: 0,
            });
        }
        widgets::button(painter, theme, ADD, add_rect, &add_label, true)?;
        self.regions.push(Region {
            id: ADD,
            rect: add_rect,
            extra: 0,
        });

        // Filtros segmentados.
        let filter_y = new_y + new_h + if embedded { 6.0 } else { 8.0 };
        let filter_h = if embedded { 26.0 } else { 28.0 };
        let filter_w = (content_w * if embedded { 0.62 } else { 0.45 })
            .clamp(200.0, 300.0)
            .min(content_w);
        let filter_rect = Rect::new(pad, filter_y, filter_w, filter_h);
        let filter_labels = [
            i18n::t("todo.filter.all"),
            i18n::t("todo.filter.pending"),
            i18n::t("todo.filter.done"),
        ];
        let filter_ids = [FILTER_ALL, FILTER_PENDING, FILTER_DONE];
        let filter_selected = match self.filter {
            TodoFilter::All => 0,
            TodoFilter::Pending => 1,
            TodoFilter::Done => 2,
        };
        widgets::segmented(
            painter,
            theme,
            FILTER_ALL,
            &filter_ids,
            filter_rect,
            &[
                filter_labels[0].as_str(),
                filter_labels[1].as_str(),
                filter_labels[2].as_str(),
            ],
            filter_selected,
        )?;
        if filter_rect.w > 0.0 {
            let cell_w = filter_rect.w / 3.0;
            for (index, id) in filter_ids.iter().enumerate() {
                self.regions.push(Region {
                    id,
                    rect: Rect::new(
                        filter_rect.x + cell_w * index as f32,
                        filter_rect.y,
                        cell_w,
                        filter_rect.h,
                    ),
                    extra: 0,
                });
            }
        }

        let main_top = filter_y + filter_h + if embedded { 8.0 } else { 12.0 };
        let (footer_y, footer_h) = if embedded {
            (height - 8.0 - 24.0, 24.0)
        } else {
            (height - 34.0, 26.0)
        };
        let main_bottom = (footer_y - if embedded { 6.0 } else { 8.0 }).max(main_top);
        let main_h = main_bottom - main_top;
        if main_h < 24.0 {
            return Ok(());
        }

        let two_columns = if embedded {
            embed_two_columns(content_w)
        } else {
            width >= 720.0
        };
        let (list_card, detail_card) = if two_columns {
            let gap = if embedded { 12.0 } else { 18.0 };
            let list_w = if embedded {
                (content_w * 0.42).clamp(196.0, 250.0).min(content_w)
            } else {
                ((content_w - gap) * 0.46).clamp(260.0, 430.0)
            };
            let detail_w = (content_w - list_w - gap).max(0.0);
            (
                Rect::new(pad, main_top, list_w, main_h),
                Rect::new(pad + list_w + gap, main_top, detail_w, main_h),
            )
        } else {
            let gap = if embedded { 8.0 } else { 10.0 };
            let list_h = if embedded {
                (main_h * 0.45)
                    .clamp(64.0, 110.0)
                    .min((main_h - gap - 80.0).max(64.0))
            } else {
                (main_h * 0.4)
                    .clamp(80.0, 200.0)
                    .min((main_h - gap - 40.0).max(80.0))
            };
            let detail_y = main_top + list_h + gap;
            let detail_h = (main_bottom - detail_y).max(0.0);
            (
                Rect::new(pad, main_top, content_w, list_h),
                Rect::new(pad, detail_y, content_w, detail_h),
            )
        };

        // Lista.
        if list_card.w > 20.0 && list_card.h > 12.0 {
            draw_card(painter, theme, list_card, embedded)?;
            let inset = if embedded { 5.0 } else { 6.0 };
            let list_inner = Rect::new(
                list_card.x + inset,
                list_card.y + inset,
                (list_card.w - inset * 2.0).max(0.0),
                (list_card.h - inset * 2.0).max(0.0),
            );
            if list_inner.w > 0.0 && list_inner.h > 0.0 {
                self.list_rect = list_inner;
                let list_row_h = if embedded { EMBED_ROW_H } else { ROW_H };
                self.list_row_h = list_row_h;
                let untitled = i18n::t("todo.untitled");
                let rows: Vec<RowInfo> = self
                    .visible_ids
                    .iter()
                    .filter_map(|id| self.store.get(id))
                    .map(|item| RowInfo {
                        title: if item.title.trim().is_empty() {
                            untitled.clone()
                        } else {
                            item.title.clone()
                        },
                        done: item.done,
                        priority: item.priority,
                        due_at: item.due_at,
                    })
                    .collect();
                if rows.is_empty() {
                    let text = if self.store.is_empty() {
                        i18n::t("todo.empty")
                    } else {
                        i18n::t("todo.empty_filter")
                    };
                    painter.text(
                        &text,
                        Rect::new(
                            list_inner.x,
                            list_inner.y + (list_inner.h - 24.0) / 2.0,
                            list_inner.w,
                            24.0,
                        ),
                        TextStyle::new(
                            if embedded { 12.0 } else { 12.5 },
                            400,
                            theme.muted,
                            Align::Center,
                        ),
                    )?;
                } else {
                    let list_state = &mut self.list_state;
                    let regions = &mut self.regions;
                    let mut subregions: Vec<Region> = Vec::new();
                    draw_list(
                        painter,
                        theme,
                        list_state,
                        ITEM,
                        list_inner,
                        rows.len(),
                        list_row_h,
                        |painter, row, index, selected| {
                            let info = &rows[index];
                            if selected {
                                let inset_y = if embedded { 2.0 } else { 3.0 };
                                painter.rounded_rect(
                                    Rect::new(
                                        row.x + 2.0,
                                        row.y + inset_y,
                                        (row.w - 4.0).max(0.0),
                                        (row.h - inset_y * 2.0).max(0.0),
                                    ),
                                    if embedded { 9.0 } else { 10.0 },
                                    theme.accent_soft,
                                )?;
                            }
                            // Casilla.
                            let box_size = if embedded { 16.0 } else { 18.0 };
                            let box_radius = if embedded { 4.5 } else { 5.0 };
                            let check = Rect::new(
                                row.x + if embedded { 10.0 } else { 12.0 },
                                row.y + (row.h - box_size) / 2.0,
                                box_size,
                                box_size,
                            );
                            if info.done {
                                painter.rounded_rect(check, box_radius, theme.accent)?;
                                painter.icon(
                                    ICON_CHECK,
                                    check,
                                    if embedded { 9.0 } else { 10.0 },
                                    theme.on_accent,
                                    Align::Center,
                                )?;
                            } else {
                                painter.rounded_rect(check, box_radius, theme.line)?;
                                painter.rounded_rect(
                                    Rect::new(
                                        check.x + 1.5,
                                        check.y + 1.5,
                                        check.w - 3.0,
                                        check.h - 3.0,
                                    ),
                                    (box_radius - 1.0).max(1.0),
                                    field_theme.card,
                                )?;
                            }
                            // Textos.
                            let text_x = row.x + if embedded { 34.0 } else { 44.0 };
                            let text_w =
                                (row.w - (text_x - row.x) - if embedded { 34.0 } else { 42.0 })
                                    .max(0.0);
                            let sub = row_subline(info, now);
                            let title_size = if embedded { 13.0 } else { 13.5 };
                            let title_h = if embedded { 18.0 } else { 20.0 };
                            let title_y = if sub.is_some() {
                                row.y + if embedded { 5.0 } else { 8.0 }
                            } else {
                                row.y + (row.h - title_h) / 2.0
                            };
                            let title_color = if info.done { theme.muted } else { theme.text };
                            painter.text(
                                &info.title,
                                Rect::new(text_x, title_y, text_w, title_h),
                                TextStyle::new(title_size, 600, title_color, Align::Left),
                            )?;
                            if info.done {
                                let width = painter
                                    .measure_text(&info.title, title_size, 600)
                                    .min(text_w);
                                if width > 1.0 {
                                    painter.hline(
                                        text_x,
                                        title_y + if embedded { 9.0 } else { 10.0 },
                                        width,
                                        1.0,
                                        theme.muted,
                                    )?;
                                }
                            }
                            if let Some((sub_text, overdue)) = sub {
                                let color = if overdue { theme.danger } else { theme.muted };
                                let sub_rect = if embedded {
                                    Rect::new(text_x, row.y + 23.0, text_w, 14.0)
                                } else {
                                    Rect::new(text_x, row.y + 29.0, text_w, 16.0)
                                };
                                painter.text(
                                    &sub_text,
                                    sub_rect,
                                    TextStyle::new(
                                        if embedded { 11.0 } else { 11.5 },
                                        400,
                                        color,
                                        Align::Left,
                                    ),
                                )?;
                            }
                            // Boton eliminar.
                            let del_size = if embedded { 26.0 } else { 28.0 };
                            let delete_rect = Rect::new(
                                row.x + row.w - if embedded { 32.0 } else { 36.0 },
                                row.y + (row.h - del_size) / 2.0,
                                del_size,
                                del_size,
                            );
                            painter.text(
                                "\u{00D7}",
                                delete_rect,
                                TextStyle::new(
                                    if embedded { 15.0 } else { 16.0 },
                                    600,
                                    theme.muted,
                                    Align::Center,
                                ),
                            )?;
                            // Zona de la casilla (mas grande que el dibujo).
                            let toggle_rect = if embedded {
                                Rect::new(row.x + 2.0, row.y + (row.h - 32.0) / 2.0, 32.0, 32.0)
                            } else {
                                Rect::new(row.x + 4.0, row.y + (row.h - 30.0) / 2.0, 34.0, 30.0)
                            };
                            let visible_top = row.y.max(list_inner.y);
                            let visible_bottom = (row.y + row.h).min(list_inner.y + list_inner.h);
                            if visible_bottom > visible_top {
                                regions.push(Region {
                                    id: ITEM,
                                    rect: Rect::new(
                                        row.x,
                                        visible_top,
                                        row.w,
                                        visible_bottom - visible_top,
                                    ),
                                    extra: index as u64,
                                });
                                for (id, rect) in [(TOGGLE, toggle_rect), (DELETE, delete_rect)] {
                                    let top = rect.y.max(visible_top);
                                    let bottom = (rect.y + rect.h).min(visible_bottom);
                                    if bottom > top {
                                        let clipped = Rect::new(rect.x, top, rect.w, bottom - top);
                                        regions.push(Region {
                                            id,
                                            rect: clipped,
                                            extra: index as u64,
                                        });
                                        subregions.push(Region {
                                            id,
                                            rect: clipped,
                                            extra: index as u64,
                                        });
                                    }
                                }
                            }
                            Ok(())
                        },
                    )?;
                    // Las subregiones de fila deben ganar a `todo.item` tambien en el HitMap.
                    for region in subregions {
                        painter.region_with(region.id, region.rect, region.extra);
                    }
                }
            }
        }

        // Detalle.
        if detail_card.w > 40.0 && detail_card.h > 20.0 {
            draw_card(painter, theme, detail_card, embedded)?;
            let selected: Option<TodoItem> = self
                .selected_id
                .as_ref()
                .and_then(|id| self.store.get(id))
                .cloned();
            match selected {
                Some(item) => {
                    let layout = if embedded && two_columns {
                        detail_layout_embedded(detail_card)
                            .or_else(|| detail_layout(detail_card, true))
                    } else {
                        detail_layout(detail_card, embedded || !two_columns)
                    };
                    if let Some(layout) = layout {
                        let label_size = if embedded { 11.0 } else { 11.5 };
                        let title_ph = i18n::t("todo.field.title.placeholder");
                        self.detail_title.draw(
                            painter,
                            &field_theme,
                            TITLE,
                            layout.title,
                            self.focus == Some(TodoFocus::Title),
                            Some(&title_ph),
                        )?;
                        self.regions.push(Region {
                            id: TITLE,
                            rect: layout.title,
                            extra: 0,
                        });

                        if let Some(notes_rect) = layout.notes {
                            let notes_ph = i18n::t("todo.field.notes.placeholder");
                            self.detail_notes.draw(
                                painter,
                                &field_theme,
                                NOTES,
                                notes_rect,
                                self.focus == Some(TodoFocus::Notes),
                                Some(&notes_ph),
                            )?;
                            self.regions.push(Region {
                                id: NOTES,
                                rect: notes_rect,
                                extra: 0,
                            });
                        }

                        if let Some(label_rect) = layout.priority_label {
                            painter.text(
                                &i18n::t("todo.priority.label"),
                                label_rect,
                                TextStyle::new(label_size, 600, theme.muted, Align::Left),
                            )?;
                        }
                        let prio_labels = [
                            i18n::t("todo.priority.low"),
                            i18n::t("todo.priority.normal"),
                            i18n::t("todo.priority.high"),
                        ];
                        let prio_ids = [PRIORITY_LOW, PRIORITY_NORMAL, PRIORITY_HIGH];
                        widgets::segmented(
                            painter,
                            theme,
                            PRIORITY_NORMAL,
                            &prio_ids,
                            layout.priority,
                            &[
                                prio_labels[0].as_str(),
                                prio_labels[1].as_str(),
                                prio_labels[2].as_str(),
                            ],
                            priority_index(item.priority),
                        )?;
                        if layout.priority.w > 0.0 {
                            let cell_w = layout.priority.w / 3.0;
                            for (index, id) in prio_ids.iter().enumerate() {
                                self.regions.push(Region {
                                    id,
                                    rect: Rect::new(
                                        layout.priority.x + cell_w * index as f32,
                                        layout.priority.y,
                                        cell_w,
                                        layout.priority.h,
                                    ),
                                    extra: 0,
                                });
                            }
                        }

                        let due_ph = i18n::t("todo.field.due.placeholder");
                        self.detail_due.draw(
                            painter,
                            &field_theme,
                            DUE,
                            layout.due,
                            self.focus == Some(TodoFocus::Due),
                            Some(&due_ph),
                        )?;
                        self.regions.push(Region {
                            id: DUE,
                            rect: layout.due,
                            extra: 0,
                        });
                        let apply_label = i18n::t("todo.due.apply");
                        widgets::button(
                            painter,
                            theme,
                            DUE_APPLY,
                            layout.apply,
                            &apply_label,
                            false,
                        )?;
                        self.regions.push(Region {
                            id: DUE_APPLY,
                            rect: layout.apply,
                            extra: 0,
                        });

                        if let Some(hint_rect) = layout.hint {
                            let (text, color) = match self.due_preview {
                                DuePreview::Empty => (i18n::t("todo.due.none"), theme.muted),
                                DuePreview::Valid(ms) => (
                                    format!("{} {}", i18n::t("todo.due.preview"), format_due(ms)),
                                    theme.muted,
                                ),
                                DuePreview::Invalid => (i18n::t("todo.due.invalid"), theme.danger),
                            };
                            painter.text(
                                &text,
                                hint_rect,
                                TextStyle::new(
                                    if embedded { 11.0 } else { 11.5 },
                                    400,
                                    color,
                                    Align::Left,
                                ),
                            )?;
                        }
                    }
                }
                None => {
                    painter.text(
                        &i18n::t("todo.empty_detail"),
                        Rect::new(
                            detail_card.x + 12.0,
                            detail_card.y + (detail_card.h - 24.0) / 2.0,
                            (detail_card.w - 24.0).max(0.0),
                            24.0,
                        ),
                        TextStyle::new(
                            if embedded { 12.0 } else { 12.5 },
                            400,
                            theme.muted,
                            Align::Center,
                        ),
                    )?;
                }
            }
        }

        // Pie: limpiar completadas, error y contador de pendientes.
        let pending = self
            .store
            .list()
            .into_iter()
            .filter(|item| !item.done)
            .count();
        let completed = self.store.len() - pending;
        let mut left = pad;
        if completed > 0 && content_w > 200.0 {
            let label = i18n::t("todo.clear_completed");
            let clear_w = (painter.measure_text(&label, 13.0, 600)
                + if embedded { 26.0 } else { 30.0 })
            .clamp(120.0, 220.0);
            let clear_rect = Rect::new(pad, footer_y, clear_w, footer_h);
            widgets::button(painter, theme, CLEAR_COMPLETED, clear_rect, &label, false)?;
            self.regions.push(Region {
                id: CLEAR_COMPLETED,
                rect: clear_rect,
                extra: 0,
            });
            left = pad + clear_w + 12.0;
        }
        let counter = i18n::t("todo.pending_count").replace("{n}", &pending.to_string());
        let counter_w = 150.0_f32.min((content_w * 0.45).max(0.0));
        let counter_x = (width - pad - counter_w).max(pad);
        let counter_rect = if embedded {
            Rect::new(counter_x, footer_y, counter_w, footer_h)
        } else {
            Rect::new(counter_x, height - 32.0, counter_w, 22.0)
        };
        painter.text(
            &counter,
            counter_rect,
            TextStyle::new(
                if embedded { 11.5 } else { 12.0 },
                500,
                theme.muted,
                Align::Right,
            ),
        )?;
        if let Some(error) = &self.error {
            let right = counter_x - 10.0;
            if right - left > 40.0 {
                let error_rect = if embedded {
                    Rect::new(left, footer_y, right - left, footer_h)
                } else {
                    Rect::new(left, height - 32.0, right - left, 22.0)
                };
                painter.text(
                    error,
                    error_rect,
                    TextStyle::new(
                        if embedded { 11.0 } else { 11.5 },
                        500,
                        theme.danger,
                        Align::Left,
                    ),
                )?;
            }
        }
        Ok(())
    }

    /// Atiende un clic usando las regiones del ultimo `draw`. Hoy no emite acciones.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let region = self.hit_region(x, y)?;
        match region.id {
            NEW_TASK => self.focus_from_click(TodoFocus::NewTask),
            ADD => {
                self.add_from_input();
                self.focus = Some(TodoFocus::NewTask);
            }
            FILTER_ALL => {
                self.set_filter(TodoFilter::All);
            }
            FILTER_PENDING => {
                self.set_filter(TodoFilter::Pending);
            }
            FILTER_DONE => {
                self.set_filter(TodoFilter::Done);
            }
            ITEM => {
                if self.select(region.extra as usize) {
                    self.focus = Some(TodoFocus::Title);
                    self.detail_title.edit.key(Key::End, false, false);
                }
            }
            TOGGLE => {
                self.toggle_index(region.extra as usize);
            }
            DELETE => {
                self.delete_index(region.extra as usize);
            }
            TITLE => self.focus_from_click(TodoFocus::Title),
            NOTES => self.focus_from_click(TodoFocus::Notes),
            DUE => self.focus_from_click(TodoFocus::Due),
            PRIORITY_LOW => {
                self.set_priority(Priority::Low);
            }
            PRIORITY_NORMAL => {
                self.set_priority(Priority::Normal);
            }
            PRIORITY_HIGH => {
                self.set_priority(Priority::High);
            }
            DUE_APPLY => {
                self.apply_due();
            }
            CLEAR_COMPLETED => {
                self.clear_completed();
            }
            _ => {}
        }
        None
    }

    /// Aplica una tecla virtual Win32 al campo enfocado.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        if vk == VK_TAB {
            return self.cycle_focus(!shift);
        }
        let Some(focus) = self.focus else {
            return false;
        };
        if focus != TodoFocus::NewTask && self.selected_id.is_none() {
            return false;
        }
        match (focus, vk) {
            (TodoFocus::NewTask, VK_RETURN) => return self.add_from_input(),
            (TodoFocus::Title, VK_RETURN) => {
                if self.focus == Some(TodoFocus::Notes) {
                    return false;
                }
                self.focus = Some(TodoFocus::Notes);
                return true;
            }
            (TodoFocus::Due, VK_RETURN) => return self.apply_due(),
            _ => {}
        }
        let changed = {
            let edit: &mut TextEdit = match focus {
                TodoFocus::NewTask => &mut self.new_task.edit,
                TodoFocus::Title => &mut self.detail_title.edit,
                TodoFocus::Notes => &mut self.detail_notes.edit,
                TodoFocus::Due => &mut self.detail_due.edit,
            };
            if ctrl {
                match vk {
                    VK_A => {
                        let before = edit.selection();
                        edit.select_all();
                        before != edit.selection()
                    }
                    VK_Z => {
                        if shift {
                            edit.redo()
                        } else {
                            edit.undo()
                        }
                    }
                    VK_Y => edit.redo(),
                    _ => match map_key(vk) {
                        Some(key) => edit.key(key, ctrl, shift),
                        None => false,
                    },
                }
            } else {
                match map_key(vk) {
                    Some(key) => edit.key(key, ctrl, shift),
                    None => false,
                }
            }
        };
        if !changed {
            return false;
        }
        match focus {
            TodoFocus::NewTask => {}
            TodoFocus::Title | TodoFocus::Notes => self.save_detail_text(),
            TodoFocus::Due => self.refresh_due_preview(),
        }
        true
    }

    /// Inserta un caracter en el campo enfocado.
    pub fn char_input(&mut self, ch: char) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        if focus != TodoFocus::NewTask && self.selected_id.is_none() {
            return false;
        }
        let changed = match focus {
            TodoFocus::NewTask => self.new_task.edit.insert_char(ch),
            TodoFocus::Title => self.detail_title.edit.insert_char(ch),
            TodoFocus::Notes => self.detail_notes.edit.insert_char(ch),
            TodoFocus::Due => self.detail_due.edit.insert_char(ch),
        };
        if !changed {
            return false;
        }
        match focus {
            TodoFocus::NewTask => {}
            TodoFocus::Title | TodoFocus::Notes => self.save_detail_text(),
            TodoFocus::Due => self.refresh_due_preview(),
        }
        true
    }

    /// Pega texto en el campo enfocado.
    pub fn paste(&mut self, text: &str) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        if focus != TodoFocus::NewTask && self.selected_id.is_none() {
            return false;
        }
        let changed = match focus {
            TodoFocus::NewTask => self.new_task.edit.paste(text),
            TodoFocus::Title => self.detail_title.edit.paste(text),
            TodoFocus::Notes => self.detail_notes.edit.paste(text),
            TodoFocus::Due => self.detail_due.edit.paste(text),
        };
        if !changed {
            return false;
        }
        match focus {
            TodoFocus::NewTask => {}
            TodoFocus::Title | TodoFocus::Notes => self.save_detail_text(),
            TodoFocus::Due => self.refresh_due_preview(),
        }
        true
    }

    /// Texto seleccionado del campo enfocado.
    pub fn copy(&self) -> Option<String> {
        match self.focus? {
            TodoFocus::NewTask => self.new_task.edit.copy(),
            TodoFocus::Title => self.detail_title.edit.copy(),
            TodoFocus::Notes => self.detail_notes.edit.copy(),
            TodoFocus::Due => self.detail_due.edit.copy(),
        }
    }

    /// Desplaza la lista con la rueda (convencion Win32: positivo arriba).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if delta == 0 || self.visible_ids.is_empty() || self.list_rect.h <= 0.0 {
            return false;
        }
        let before = self.list_state.scroll;
        self.list_state.wheel(
            delta,
            self.list_row_h,
            self.visible_ids.len(),
            self.list_rect.h,
        );
        self.list_state.scroll != before
    }

    fn hit_region(&self, x: f32, y: f32) -> Option<Region> {
        self.regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied()
    }

    fn selected_index(&self) -> Option<usize> {
        let id = self.selected_id.as_deref()?;
        self.visible_ids.iter().position(|visible| visible == id)
    }

    fn selected_priority(&self) -> Option<Priority> {
        self.selected_id
            .as_ref()
            .and_then(|id| self.store.get(id))
            .map(|item| item.priority)
    }

    fn compute_visible_ids(&self) -> Vec<String> {
        let filter = self.filter;
        self.store
            .list()
            .into_iter()
            .filter(|item| match filter {
                TodoFilter::All => true,
                TodoFilter::Pending => !item.done,
                TodoFilter::Done => item.done,
            })
            .map(|item| item.id.clone())
            .collect()
    }

    /// Recalcula la lista visible y mantiene la seleccion si sigue presente; si no,
    /// elige la primera visible y recarga el detalle.
    fn refresh_visible(&mut self) -> bool {
        let previous = self.selected_id.clone();
        self.visible_ids = self.compute_visible_ids();
        if !self
            .selected_id
            .as_ref()
            .is_some_and(|id| self.visible_ids.contains(id))
        {
            self.selected_id = self.visible_ids.first().cloned();
        }
        self.list_state.selected = self.selected_index();
        let changed = self.selected_id != previous;
        if changed {
            self.load_detail();
            if self.selected_id.is_none()
                && matches!(
                    self.focus,
                    Some(TodoFocus::Title | TodoFocus::Notes | TodoFocus::Due)
                )
            {
                self.focus = Some(TodoFocus::NewTask);
            }
        }
        changed
    }

    fn load_detail(&mut self) {
        let item = self
            .selected_id
            .as_ref()
            .and_then(|id| self.store.get(id))
            .cloned();
        match item {
            Some(item) => {
                self.detail_title.edit.set_text(&item.title);
                self.detail_notes.edit.set_text(&item.notes);
                match item.due_at {
                    Some(ms) => {
                        self.detail_due.edit.set_text(&format_due(ms));
                        self.due_preview = DuePreview::Valid(ms);
                    }
                    None => {
                        self.detail_due.edit.set_text("");
                        self.due_preview = DuePreview::Empty;
                    }
                }
            }
            None => {
                self.detail_title.edit.set_text("");
                self.detail_notes.edit.set_text("");
                self.detail_due.edit.set_text("");
                self.due_preview = DuePreview::Empty;
            }
        }
    }

    fn save_detail_text(&mut self) {
        if self.selected_id.is_none() {
            return;
        }
        let title = self.detail_title.edit.text().to_string();
        let notes = self.detail_notes.edit.text().to_string();
        self.update_selected(|item| {
            item.title = title;
            item.notes = notes;
        });
    }

    fn update_selected(&mut self, change: impl FnOnce(&mut TodoItem)) -> bool {
        let Some(id) = self.selected_id.clone() else {
            return false;
        };
        let Some(mut item) = self.store.get(&id).cloned() else {
            return false;
        };
        change(&mut item);
        match self.store.update(item) {
            Ok(_) => {
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {}", i18n::t("todo.save_error"), error));
                false
            }
        }
    }

    fn refresh_due_preview(&mut self) {
        self.due_preview = parse_due(self.detail_due.edit.text());
    }

    fn commit_due_if_focused(&mut self) {
        if self.focus == Some(TodoFocus::Due) {
            self.apply_due();
        }
    }

    fn focus_from_click(&mut self, field: TodoFocus) {
        if self.focus == Some(field) {
            return;
        }
        if field != TodoFocus::NewTask && self.selected_id.is_none() {
            return;
        }
        if self.focus == Some(TodoFocus::Due) {
            self.apply_due();
        }
        self.focus = Some(field);
        // Al enfocar con clic, el cursor va al final.
        match field {
            TodoFocus::NewTask => {
                self.new_task.edit.key(Key::End, false, false);
            }
            TodoFocus::Title => {
                self.detail_title.edit.key(Key::End, false, false);
            }
            TodoFocus::Notes => {
                self.detail_notes.edit.key(Key::End, true, false);
            }
            TodoFocus::Due => {
                self.detail_due.edit.key(Key::End, false, false);
            }
        }
    }

    fn cycle_focus(&mut self, forward: bool) -> bool {
        let order: &[TodoFocus] = if self.selected_id.is_some() {
            &[
                TodoFocus::NewTask,
                TodoFocus::Title,
                TodoFocus::Notes,
                TodoFocus::Due,
            ]
        } else {
            &[TodoFocus::NewTask]
        };
        let current = self
            .focus
            .and_then(|focus| order.iter().position(|field| *field == focus));
        let next = match (current, forward) {
            (Some(index), true) => (index + 1) % order.len(),
            (Some(index), false) => (index + order.len() - 1) % order.len(),
            (None, true) => 0,
            (None, false) => order.len() - 1,
        };
        let next = Some(order[next]);
        if self.focus == next {
            return false;
        }
        if self.focus == Some(TodoFocus::Due) {
            self.apply_due();
        }
        self.focus = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TodoStore;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("dux-todo-panel-{name}-{nanos}-{seq}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn store_with(names: &[&str]) -> (TempDir, TodoStore) {
        let dir = TempDir::new("store");
        let mut store = TodoStore::open(dir.file("todo.json"));
        for (index, name) in names.iter().enumerate() {
            store.add(*name, 100 + index as i64).unwrap();
        }
        (dir, store)
    }

    fn ids(store: &TodoStore) -> Vec<String> {
        store
            .list()
            .into_iter()
            .map(|item| item.id.clone())
            .collect()
    }

    #[test]
    fn nueva_tarea_desde_el_campo_con_enter_y_boton() {
        let (_dir, store) = store_with(&[]);
        let mut panel = TodoPanel::new(store);
        assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
        assert!(!panel.key(VK_RETURN, false, false), "vacio no crea nada");
        assert!(panel.paste("Comprar pan"));
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(panel.store().len(), 1);
        let id = panel.selected_id().unwrap().to_string();
        assert_eq!(panel.store().get(&id).unwrap().title, "Comprar pan");
        assert_eq!(panel.new_task.edit.text(), "");
        assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
        // Boton "+ Anadir" con la logica publica.
        assert!(panel.paste("Llamar"));
        assert!(panel.add_from_input());
        assert_eq!(panel.store().len(), 2);
        assert!(!panel.add_from_input(), "campo vacio no crea");
        assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
    }

    #[test]
    fn filtros_y_rotacion() {
        let (_dir, store) = store_with(&["A", "B"]);
        let order = ids(&store);
        let mut panel = TodoPanel::new(store);
        assert_eq!(panel.filter(), TodoFilter::All);
        assert!(panel.toggle_index(1));
        assert_eq!(panel.visible_ids(), &order[..]);
        assert!(panel.cycle_filter());
        assert_eq!(panel.filter(), TodoFilter::Pending);
        assert_eq!(panel.visible_ids(), &order[..1]);
        assert!(panel.cycle_filter());
        assert_eq!(panel.filter(), TodoFilter::Done);
        assert_eq!(panel.visible_ids(), &order[1..2]);
        assert!(!panel.set_filter(TodoFilter::Done));
        assert!(panel.cycle_filter());
        assert_eq!(panel.filter(), TodoFilter::All);
    }

    #[test]
    fn alternar_eliminar_y_limpiar_completadas() {
        let (_dir, store) = store_with(&["A", "B", "C"]);
        let order = ids(&store);
        let mut panel = TodoPanel::new(store);
        assert!(panel.toggle_index(1));
        assert!(panel.store().get(&order[1]).unwrap().done);
        // Pendientes primero: A, C y luego la completada B.
        assert_eq!(
            panel.visible_ids(),
            &[order[0].clone(), order[2].clone(), order[1].clone()]
        );
        assert!(panel.delete_index(1));
        assert!(panel.store().get(&order[2]).is_none());
        assert_eq!(panel.store().len(), 2);
        assert_eq!(panel.clear_completed(), 1);
        assert_eq!(panel.store().len(), 1);
        assert_eq!(panel.clear_completed(), 0);
        assert_eq!(panel.visible_ids(), &[order[0].clone()]);
    }

    #[test]
    fn eliminar_la_seleccionada_pasa_a_la_siguiente_o_vacia() {
        let (_dir, store) = store_with(&["A", "B"]);
        let order = ids(&store);
        let mut panel = TodoPanel::new(store);
        assert_eq!(panel.selected_id(), Some(order[0].as_str()));
        assert!(panel.delete_index(0));
        assert_eq!(panel.selected_id(), Some(order[1].as_str()));
        assert!(panel.delete_index(0));
        assert_eq!(panel.selected_id(), None);
        assert!(panel.store().is_empty());
        assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
    }

    #[test]
    fn editar_detalle_prioridad_y_vencimiento() {
        let (_dir, store) = store_with(&["Tarea"]);
        let id = ids(&store)[0].clone();
        let mut panel = TodoPanel::new(store);
        assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
        // Tab: Nueva tarea -> Titulo -> Notas -> Vencimiento.
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(TodoFocus::Title));
        assert!(panel.char_input('!'));
        assert_eq!(panel.store().get(&id).unwrap().title, "Tarea!");
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(panel.focus(), Some(TodoFocus::Notes));
        assert!(panel.paste("Detalle\nlinea 2"));
        assert_eq!(panel.store().get(&id).unwrap().notes, "Detalle\nlinea 2");

        assert!(panel.set_priority(Priority::High));
        assert_eq!(panel.store().get(&id).unwrap().priority, Priority::High);
        assert!(!panel.set_priority(Priority::High));

        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(TodoFocus::Due));
        assert!(panel.set_due_text("25/12 18:00"));
        assert!(!panel.due_invalid());
        assert!(panel.due_preview_ms().is_some());
        assert_eq!(
            panel.store().get(&id).unwrap().due_at,
            None,
            "escribir no persiste hasta aplicar"
        );
        let expected_before = dux_core::natural::parse("25/12 18:00", Local::now().naive_local())
            .and_then(|naive| Local.from_local_datetime(&naive).earliest())
            .map(|dt| dt.timestamp_millis());
        assert!(panel.key(VK_RETURN, false, false));
        let expected_after = dux_core::natural::parse("25/12 18:00", Local::now().naive_local())
            .and_then(|naive| Local.from_local_datetime(&naive).earliest())
            .map(|dt| dt.timestamp_millis());
        let due = panel.store().get(&id).unwrap().due_at.expect("aplicada");
        assert!(Some(due) == expected_before || Some(due) == expected_after);
        assert_eq!(panel.due_preview_ms(), Some(due));

        // Texto invalido: no modifica la tarea y marca error.
        assert!(panel.set_due_text("no es una fecha"));
        assert!(panel.due_invalid());
        assert!(!panel.apply_due());
        assert_eq!(panel.store().get(&id).unwrap().due_at, Some(due));

        // Vacio = sin fecha.
        assert!(panel.set_due_text(""));
        assert!(panel.apply_due());
        assert_eq!(panel.store().get(&id).unwrap().due_at, None);
        assert_eq!(panel.due_preview_ms(), None);

        // Al salir del campo con Tab se aplica el texto pendiente.
        assert!(panel.set_due_text("manana 09:00"));
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
        assert!(panel.store().get(&id).unwrap().due_at.is_some());
    }

    #[test]
    fn copiar_y_pegar_en_campos_enfocados() {
        let (_dir, store) = store_with(&["Hola"]);
        let id = ids(&store)[0].clone();
        let mut panel = TodoPanel::new(store);
        assert!(panel.paste("Nueva"));
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(TodoFocus::Title));
        assert!(panel.key(VK_A, true, false));
        assert_eq!(panel.copy().as_deref(), Some("Hola"));
        assert!(panel.paste("Editada"));
        assert_eq!(panel.store().get(&id).unwrap().title, "Editada");
        assert!(panel.key(VK_TAB, false, false));
        assert!(panel.paste("Notas"));
        assert_eq!(panel.store().get(&id).unwrap().notes, "Notas");
        assert!(panel.key(VK_TAB, false, false));
        assert!(panel.paste("25/12 10:00"));
        assert!(panel.key(VK_A, true, false));
        assert_eq!(panel.copy().as_deref(), Some("25/12 10:00"));
        // Ctrl+Z en el vencimiento se refleja en la vista previa.
        assert!(panel.key(VK_Z, true, false));
        assert_eq!(panel.detail_due.edit.text(), "");
        assert!(!panel.due_invalid());
        assert!(panel.key(VK_Y, true, false));
        assert_eq!(panel.detail_due.edit.text(), "25/12 10:00");
    }

    #[test]
    fn sin_dibujar_teclas_y_rueda_no_aplican() {
        let (dir, store) = store_with(&["A"]);
        let mut panel = TodoPanel::new(store);
        assert!(!panel.wheel(120));
        assert!(!panel.key(0x20, false, false));
        let mut empty = TodoPanel::new(TodoStore::open(dir.file("vacio.json")));
        assert_eq!(empty.focus(), Some(TodoFocus::NewTask));
        assert_eq!(empty.selected_id(), None);
        assert!(!empty.key(VK_TAB, false, false), "solo hay un campo");
        assert!(!empty.key(VK_TAB, true, false));
        assert_eq!(empty.click(0.0, 0.0), None);
        assert!(!empty.set_priority(Priority::High));
        assert!(!empty.set_due_text("manana"));
        assert!(!empty.apply_due());
    }

    #[test]
    fn is_typing_y_columnas_embebidas() {
        let (_dir, store) = store_with(&["A"]);
        let mut panel = TodoPanel::new(store);
        // Todos los campos enfocables (nueva tarea, titulo, notas, vencimiento) son de texto.
        assert!(panel.is_typing());
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus(), Some(TodoFocus::Title));
        assert!(panel.is_typing());
        // A 576 DIP de ancho (548 utiles) el detalle va en dos columnas.
        assert!(embed_two_columns(576.0 - 2.0 * EMBED_PAD));
        assert!(!embed_two_columns(459.0 - 2.0 * EMBED_PAD));
    }
}
