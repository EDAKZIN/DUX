//! Panel de Calendar: vista mensual con lista del día, alta rápida en lenguaje natural y
//! edición de eventos en una tarjeta modal.
//!
//! Integración con la app:
//! - `draw` limpia con `theme.window`, pinta en `size` (mínimo recomendado 620x420) y guarda
//!   las regiones de la última vista; conviene redibujar después de cada evento de entrada.
//! - `click` usa esas regiones: la última registrada que contiene el punto gana.
//! - `key` recibe códigos virtuales Win32 (`VK_*`); `char_input`, caracteres imprimibles;
//!   `paste` y `copy` actúan sobre el campo enfocado; `wheel` desplaza la lista del día.
//!
//! Regiones (prefijo `calendar.`):
//! - `calendar.prev`, `calendar.next`, `calendar.today`: navegación del mes.
//! - `calendar.day` (`extra` = índice en la cuadrícula visible, `0..42`): selecciona el día.
//! - `calendar.event` (`extra` = índice en la lista del día): abre la edición del evento.
//! - `calendar.event.copy` (`extra` = índice): devuelve `PanelAction::Copy` con el resumen.
//! - `calendar.event.remove` (`extra` = índice): elimina el evento base sin confirmación.
//! - `calendar.quick`: enfoca la caja de alta rápida; `calendar.quick.add`: crea el evento.
//! - Edición: `calendar.edit.card` (fondo de la tarjeta, consume el clic),
//!   `calendar.edit.close`, `calendar.edit.field` (`extra` = `EditField`),
//!   `calendar.edit.allday`, `calendar.edit.open` (devuelve `PanelAction::Open` con la
//!   ubicación no vacía), `calendar.edit.delete` (dos clics para confirmar) y
//!   `calendar.edit.save`. Un clic fuera de la tarjeta o Escape cierra la edición.
//!
//! Reglas decididas:
//! - Alta rápida: se prueba `natural::parse` con el texto completo y, si no lo entiende, con
//!   el sufijo más largo posible (quitando las mínimas palabras iniciales); ese prefijo es el
//!   título, o el texto entero si no queda prefijo. Si ningún sufijo se entiende, error suave
//!   y no se crea nada. Si la hora resuelta es medianoche (00:00) el evento es de todo el día
//!   (un día local); en cualquier otro caso dura una hora. Tras crear, se selecciona el día
//!   del evento y la vista salta a su mes.
//! - Edición: se aplica al pulsar Guardar o Enter (no hay autoguardado). «Todo el día»
//!   normaliza inicio y fin a medianoche local, con fin exclusivo y un día como mínimo. El
//!   editor siempre actúa sobre el evento base, aunque se abra desde una ocurrencia
//!   recurrente. Eliminar exige dos clics seguidos en el mismo botón.
//! - El botón «×» de la lista y el de la tarjeta de edición eliminan el evento base completo.

use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime};
use dux_core::i18n;
use dux_core::natural;
use dux_ui::form::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB,
    VK_UP,
};
use dux_ui::input::{Key, TextEdit, TextField};
use dux_ui::list::{ListState, visible_range};
use dux_ui::widgets;
use dux_ui::{Align, Painter, Rect, Region, Result, Rgba, TextStyle, Theme};

use crate::model::{CalendarEvent, Occurrence};
use crate::recurrence::expand_range;
use crate::store::CalendarStore;
use crate::time::{local_day_bounds, local_midnight_ms, local_to_ms, ms_to_local};

const VK_A: u32 = 0x41;
const VK_Y: u32 = 0x59;
const VK_Z: u32 = 0x5A;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;

const DAY: &str = "calendar.day";
const PREV: &str = "calendar.prev";
const NEXT: &str = "calendar.next";
const TODAY: &str = "calendar.today";
const QUICK: &str = "calendar.quick";
const QUICK_ADD: &str = "calendar.quick.add";
const EVENT: &str = "calendar.event";
const EVENT_COPY: &str = "calendar.event.copy";
const EVENT_REMOVE: &str = "calendar.event.remove";
const EDIT_CARD: &str = "calendar.edit.card";
const EDIT_CLOSE: &str = "calendar.edit.close";
const EDIT_FIELD: &str = "calendar.edit.field";
const EDIT_ALLDAY: &str = "calendar.edit.allday";
const EDIT_OPEN: &str = "calendar.edit.open";
const EDIT_DELETE: &str = "calendar.edit.delete";
const EDIT_SAVE: &str = "calendar.edit.save";

const GLYPH_CALENDAR: &str = "\u{E787}";
const GLYPH_PREV: &str = "\u{E76B}";
const GLYPH_NEXT: &str = "\u{E76C}";
const GLYPH_COPY: &str = "\u{E8C8}";
const GLYPH_OPEN: &str = "\u{E8A7}";

const HEADER_H: f32 = 76.0;
const MARGIN_X: f32 = 24.0;
const MARGIN_BOTTOM: f32 = 14.0;
const GAP: f32 = 20.0;
const WIDE_MIN: f32 = 650.0;
const WIDE_LEFT_FRACTION: f32 = 0.56;
const QUICK_H: f32 = 34.0;
const QUICK_HINT_H: f32 = 16.0;
const QUICK_BLOCK: f32 = QUICK_H + 2.0 + QUICK_HINT_H;
const QUICK_BTN_W: f32 = 36.0;
const LIST_HEAD_H: f32 = 36.0;
const LIST_MIN_H: f32 = 96.0;
const ROW_H: f32 = 44.0;
const NAV_H: f32 = 28.0;
const WEEKDAY_H: f32 = 18.0;

const EDIT_PAD: f32 = 14.0;
const EDIT_HEAD: f32 = 28.0;
const EDIT_GAP: f32 = 7.0;
const EDIT_LABEL: f32 = 16.0;
const EDIT_FIELD_H: f32 = 32.0;
const EDIT_BTN_H: f32 = 34.0;
const EDIT_ERROR_H: f32 = 18.0;

// Modo embebido: sin cabecera, margenes reducidos y celdas/filas compactas.
const EMBED_PAD_X: f32 = 14.0;
const EMBED_TOP: f32 = 6.0;
const EMBED_BOTTOM: f32 = 8.0;
const EMBED_COL_GAP: f32 = 14.0;
const EMBED_QUICK_H: f32 = 30.0;
const EMBED_QUICK_HINT_H: f32 = 14.0;
const EMBED_QUICK_BLOCK: f32 = EMBED_QUICK_H + 2.0 + EMBED_QUICK_HINT_H;
const EMBED_ROW_H: f32 = 38.0;
const EMBED_LIST_HEAD_H: f32 = 30.0;
const EMBED_NAV_H: f32 = 26.0;
const EMBED_WEEKDAY_H: f32 = 16.0;

/// Color opaco que aproxima `glass_strong` sobre el fondo de la isla. Los campos y la
/// tarjeta de edicion dibujan su borde bajo el relleno, asi que el relleno debe taparlo.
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

/// Día de la cuadrícula mensual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridDay {
    pub date: NaiveDate,
    /// Verdadero si el día pertenece al mes pintado (si no, es de relleno).
    pub in_month: bool,
}

/// Acción que el panel pide a la app tras un clic.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    /// Copiar el texto al portapapeles (botón copiar de una fila de la lista).
    Copy(String),
    /// Abrir la ubicación del evento en edición (URL, ruta o carpeta).
    Open(String),
}

/// Motivo por el que no se pudo crear un evento desde la caja rápida.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddError {
    /// El texto está vacío.
    Empty,
    /// Ningún sufijo del texto se entiende como fecha u hora.
    NotUnderstood,
    /// El almacén no pudo guardar el evento.
    Save(String),
}

impl AddError {
    /// Clave i18n del mensaje visible.
    pub fn message_key(&self) -> &'static str {
        match self {
            Self::Empty => "calendar.empty_input",
            Self::NotUnderstood => "calendar.parse_error",
            Self::Save(_) => "calendar.save_error",
        }
    }
}

/// Campos editables del evento, en el mismo orden que el valor de `extra` de
/// `calendar.edit.field` y que el recorrido de Tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditField {
    Title = 0,
    Start = 1,
    End = 2,
    Reminder = 3,
    Location = 4,
    Description = 5,
}

impl EditField {
    fn from_index(index: u64) -> Option<Self> {
        match index {
            0 => Some(Self::Title),
            1 => Some(Self::Start),
            2 => Some(Self::End),
            3 => Some(Self::Reminder),
            4 => Some(Self::Location),
            5 => Some(Self::Description),
            _ => None,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Title => Self::Start,
            Self::Start => Self::End,
            Self::End => Self::Reminder,
            Self::Reminder => Self::Location,
            Self::Location => Self::Description,
            Self::Description => Self::Title,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Title => Self::Description,
            Self::Start => Self::Title,
            Self::End => Self::Start,
            Self::Reminder => Self::End,
            Self::Location => Self::Reminder,
            Self::Description => Self::Location,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Quick,
    Edit(EditField),
}

#[derive(Clone, Debug)]
struct EditState {
    id: String,
    title: TextField,
    location: TextField,
    description: TextField,
    start: TextField,
    end: TextField,
    reminder: TextField,
    all_day: bool,
    error: Option<String>,
    confirm_delete: bool,
}

impl EditState {
    fn from_event(event: &CalendarEvent) -> Self {
        let reminder = event
            .reminder_minutes_before
            .map(|minutes| minutes.to_string())
            .unwrap_or_default();
        Self {
            id: event.id.clone(),
            title: TextField::with_text(true, &event.title),
            location: TextField::with_text(true, &event.location),
            description: TextField::with_text(true, &event.description),
            start: TextField::with_text(true, &format_local_datetime(ms_to_local(event.start))),
            end: TextField::with_text(true, &format_local_datetime(ms_to_local(event.end))),
            reminder: TextField::with_text(true, &reminder),
            all_day: event.all_day,
            error: None,
            confirm_delete: false,
        }
    }

    fn field_mut(&mut self, field: EditField) -> &mut TextField {
        match field {
            EditField::Title => &mut self.title,
            EditField::Start => &mut self.start,
            EditField::End => &mut self.end,
            EditField::Reminder => &mut self.reminder,
            EditField::Location => &mut self.location,
            EditField::Description => &mut self.description,
        }
    }
}

/// Panel de Calendar con estado propio (vista, selección, foco y edición en curso).
#[derive(Debug)]
pub struct CalendarPanel {
    store: CalendarStore,
    today: NaiveDate,
    view_year: i32,
    view_month: u32,
    selected_day: NaiveDate,
    quick: TextField,
    quick_error: Option<&'static str>,
    list: ListState,
    list_view_h: f32,
    list_row_h: f32,
    edit: Option<EditState>,
    focus: Option<Focus>,
    grid: Vec<GridDay>,
    day_items: Vec<Occurrence>,
    regions: Vec<Region>,
}

impl CalendarPanel {
    /// Crea el panel sobre un almacén ya abierto; la vista arranca en el día y mes actuales.
    pub fn new(store: CalendarStore) -> Self {
        let today = Local::now().date_naive();
        Self {
            store,
            today,
            view_year: today.year(),
            view_month: today.month(),
            selected_day: today,
            quick: TextField::new(true),
            quick_error: None,
            list: ListState::new(),
            list_view_h: 0.0,
            list_row_h: ROW_H,
            edit: None,
            focus: None,
            grid: Vec::new(),
            day_items: Vec::new(),
            regions: Vec::new(),
        }
    }

    pub fn store(&self) -> &CalendarStore {
        &self.store
    }

    pub fn selected_day(&self) -> NaiveDate {
        self.selected_day
    }

    /// Año y mes (1..=12) que muestra la cuadrícula.
    pub fn view_month(&self) -> (i32, u32) {
        (self.view_year, self.view_month)
    }

    /// Id del evento abierto en la tarjeta de edición, si la hay.
    pub fn editing(&self) -> Option<&str> {
        self.edit.as_ref().map(|edit| edit.id.as_str())
    }

    /// Selecciona un día y lleva la vista a su mes.
    pub fn select_day(&mut self, date: NaiveDate) {
        self.selected_day = date;
        self.view_year = date.year();
        self.view_month = date.month();
        self.list.scroll = 0.0;
    }

    /// Selecciona el día y el mes actuales.
    pub fn select_today(&mut self) {
        let today = Local::now().date_naive();
        self.today = today;
        self.select_day(today);
    }

    /// Retrocede o avanza la vista `delta` meses; el día seleccionado conserva su número o
    /// se ajusta al último día del mes si no existe.
    pub fn move_month(&mut self, delta: i32) {
        let (year, month) = shift_month(self.view_year, self.view_month, delta);
        let day = self
            .selected_day
            .day()
            .min(days_in_month(year, month).max(1));
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
            self.selected_day = date;
        }
        self.view_year = year;
        self.view_month = month;
        self.list.scroll = 0.0;
    }

    /// Enfoca la caja de alta rápida; devuelve si el foco cambió.
    pub fn focus_quick(&mut self) -> bool {
        if self.focus == Some(Focus::Quick) {
            return false;
        }
        self.focus = Some(Focus::Quick);
        true
    }

    /// Ocurrencias que tocan el día local `date`, incluidas las recurrentes, ordenadas.
    pub fn occurrences_on_day(&self, date: NaiveDate) -> Vec<Occurrence> {
        let day_ms = local_to_ms(date.and_time(NaiveTime::MIN));
        let (start, end) = local_day_bounds(day_ms);
        let events: Vec<CalendarEvent> = self.store.list().into_iter().cloned().collect();
        expand_range(&events, start, end)
    }

    /// Crea un evento a partir del texto de la caja rápida usando la hora local actual.
    pub fn submit_quick(&mut self) -> std::result::Result<CalendarEvent, AddError> {
        let text = self.quick.edit.text().to_string();
        let now = Local::now().naive_local();
        match self.add_from_input_with_now(&text, now) {
            Ok(event) => {
                self.quick.edit.set_text("");
                self.quick_error = None;
                Ok(event)
            }
            Err(error) => {
                self.quick_error = Some(error.message_key());
                Err(error)
            }
        }
    }

    /// Crea un evento interpretando `text` respecto a `now` (sin tocar la caja rápida).
    pub fn add_from_input_with_now(
        &mut self,
        text: &str,
        now: NaiveDateTime,
    ) -> std::result::Result<CalendarEvent, AddError> {
        if text.trim().is_empty() {
            return Err(AddError::Empty);
        }
        let (title, when) = parse_quick(text, now).ok_or(AddError::NotUnderstood)?;
        let all_day = when.time() == NaiveTime::MIN;
        let (start, end) = if all_day {
            local_day_bounds(local_to_ms(when))
        } else {
            let start = local_to_ms(when);
            (start, start.saturating_add(60 * 60 * 1_000))
        };
        let mut event = CalendarEvent::new(title, start, end);
        event.all_day = all_day;
        let saved = self
            .store
            .add(event)
            .map_err(|error| AddError::Save(error.to_string()))?;
        self.select_day(ms_to_local(saved.start).date());
        Ok(saved)
    }

    /// Abre la tarjeta de edición del evento `id`; devuelve si existe.
    pub fn edit_event(&mut self, id: &str) -> bool {
        let Some(event) = self.store.get(id).cloned() else {
            return false;
        };
        self.edit = Some(EditState::from_event(&event));
        self.focus = Some(Focus::Edit(EditField::Title));
        true
    }

    /// Sustituye el texto de un campo del evento en edición.
    pub fn set_edit_field(&mut self, field: EditField, value: &str) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        edit.field_mut(field).edit.set_text(value);
        edit.error = None;
        edit.confirm_delete = false;
    }

    /// Alterna «Todo el día» en la edición en curso.
    pub fn toggle_edit_all_day(&mut self) {
        if let Some(edit) = self.edit.as_mut() {
            edit.all_day = !edit.all_day;
            edit.error = None;
            edit.confirm_delete = false;
        }
    }

    /// Valida y guarda el evento en edición; si hay error lo deja en la tarjeta y sigue abierta.
    pub fn save_edit(&mut self) -> bool {
        let attempt = self.build_edit_update();
        let next = match attempt {
            Ok(next) => next,
            Err(key) => {
                self.set_edit_error(i18n::t(key));
                return false;
            }
        };
        match self.store.update(next) {
            Ok(_) => {
                self.edit = None;
                self.focus = None;
                true
            }
            Err(error) => {
                self.set_edit_error(format!("{}: {error}", i18n::t("calendar.save_error")));
                false
            }
        }
    }

    /// Clic en el botón eliminar de la edición: el primero pide confirmación y el segundo
    /// elimina. Devuelve verdadero solo si llegó a eliminar.
    pub fn request_delete_edit(&mut self) -> bool {
        let Some(edit) = self.edit.as_mut() else {
            return false;
        };
        if !edit.confirm_delete {
            edit.confirm_delete = true;
            return false;
        }
        self.delete_editing()
    }

    /// Elimina directamente el evento en edición (sin confirmación).
    pub fn delete_editing(&mut self) -> bool {
        let Some(id) = self.edit.as_ref().map(|edit| edit.id.clone()) else {
            return false;
        };
        match self.store.delete(&id) {
            Ok(_) => {
                self.close_edit();
                true
            }
            Err(error) => {
                self.set_edit_error(format!("{}: {error}", i18n::t("calendar.save_error")));
                false
            }
        }
    }

    /// Dibuja el panel completo en `size` (DIPs) y guarda las regiones de esta vista.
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

    /// Verdadero si hay un campo de texto enfocado (caja rapida o edicion abierta).
    pub fn is_typing(&self) -> bool {
        self.focus.is_some()
    }

    /// Enciende o apaga el cursor de los campos de texto (parpadeo de la app).
    pub fn set_blink(&mut self, on: bool) {
        self.quick.blink_on = on;
        if let Some(edit) = &mut self.edit {
            for field in [
                EditField::Title,
                EditField::Start,
                EditField::End,
                EditField::Reminder,
                EditField::Location,
                EditField::Description,
            ] {
                edit.field_mut(field).blink_on = on;
            }
        }
    }

    fn draw_body(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        size: (f32, f32),
        embedded: bool,
    ) -> Result<()> {
        let width = size.0.max(0.0);
        let height = size.1.max(0.0);
        self.regions.clear();
        self.today = Local::now().date_naive();
        self.list_view_h = 0.0;
        self.list_row_h = if embedded { EMBED_ROW_H } else { ROW_H };
        // En modo embebido los campos usan un vidrio oscuro en vez de tarjeta opaca.
        let field_theme = if embedded {
            Theme {
                card: glass_fill(theme),
                ..*theme
            }
        } else {
            *theme
        };

        let grid = month_grid(self.view_year, self.view_month);
        let first = grid.first().map(|day| day.date);
        let last = grid.last().map(|day| day.date);
        if !embedded {
            draw_header(painter, theme, width)?;
        }
        let (Some(first), Some(last)) = (first, last) else {
            self.grid.clear();
            self.day_items.clear();
            return Ok(());
        };

        let events: Vec<CalendarEvent> = self.store.list().into_iter().cloned().collect();
        let range_start = local_midnight_ms(first);
        let range_end = local_midnight_ms(last.succ_opt().unwrap_or(last));
        let occurrences = expand_range(&events, range_start, range_end);
        let mut marks = vec![false; grid.len()];
        for occurrence in &occurrences {
            let (from, to) = occurrence_span(occurrence);
            for (index, day) in grid.iter().enumerate() {
                if day.date >= from && day.date <= to {
                    marks[index] = true;
                }
            }
        }
        self.day_items = self.occurrences_on_day(self.selected_day);
        self.grid = grid;

        let margin_x = if embedded { EMBED_PAD_X } else { MARGIN_X };
        let body_top = if embedded { EMBED_TOP } else { HEADER_H };
        let body_bottom = (height
            - if embedded {
                EMBED_BOTTOM
            } else {
                MARGIN_BOTTOM
            })
        .max(body_top + 1.0);
        let available_w = (width - margin_x * 2.0).max(0.0);
        let available_h = (body_bottom - body_top).max(0.0);
        let gap = if embedded { EMBED_COL_GAP } else { GAP };
        let quick_block = if embedded {
            EMBED_QUICK_BLOCK
        } else {
            QUICK_BLOCK
        };
        let list_gap = if embedded { 8.0 } else { 10.0 };
        let selected = self.selected_day;
        let today = self.today;
        let year = self.view_year;
        let month = self.view_month;

        if available_w > 0.0 && available_h > 0.0 {
            if width >= WIDE_MIN {
                let left_w = ((available_w - gap) * WIDE_LEFT_FRACTION).floor();
                let right_w = (available_w - gap - left_w).max(0.0);
                let month_area = Rect::new(margin_x, body_top, left_w, available_h);
                draw_month(
                    painter,
                    theme,
                    &mut self.regions,
                    &self.grid,
                    &marks,
                    year,
                    month,
                    selected,
                    today,
                    month_area,
                    embedded,
                )?;
                let list_h = (available_h - quick_block - list_gap).max(0.0);
                let right_x = margin_x + left_w + gap;
                let list_rect = Rect::new(right_x, body_top, right_w, list_h);
                self.list_view_h = draw_day_list(
                    painter,
                    theme,
                    &mut self.regions,
                    &mut self.list,
                    &self.day_items,
                    &events,
                    selected,
                    list_rect,
                    embedded,
                )?;
                let quick_rect =
                    Rect::new(right_x, body_top + list_h + list_gap, right_w, quick_block);
                draw_quick(
                    painter,
                    &field_theme,
                    &mut self.regions,
                    &mut self.quick,
                    self.focus == Some(Focus::Quick),
                    self.quick_error,
                    quick_rect,
                    embedded,
                )?;
            } else {
                let list_min_h = if embedded { 72.0 } else { LIST_MIN_H };
                let grid_h = (available_h - quick_block - 8.0 - list_min_h - 8.0).max(120.0);
                let month_area = Rect::new(margin_x, body_top, available_w, grid_h);
                draw_month(
                    painter,
                    theme,
                    &mut self.regions,
                    &self.grid,
                    &marks,
                    year,
                    month,
                    selected,
                    today,
                    month_area,
                    embedded,
                )?;
                let quick_rect =
                    Rect::new(margin_x, body_top + grid_h + 8.0, available_w, quick_block);
                draw_quick(
                    painter,
                    &field_theme,
                    &mut self.regions,
                    &mut self.quick,
                    self.focus == Some(Focus::Quick),
                    self.quick_error,
                    quick_rect,
                    embedded,
                )?;
                let list_y = quick_rect.y + quick_block + 4.0;
                let list_rect = Rect::new(
                    margin_x,
                    list_y,
                    available_w,
                    (body_bottom - list_y).max(0.0),
                );
                self.list_view_h = draw_day_list(
                    painter,
                    theme,
                    &mut self.regions,
                    &mut self.list,
                    &self.day_items,
                    &events,
                    selected,
                    list_rect,
                    embedded,
                )?;
            }
        }
        self.draw_edit_layer(painter, &field_theme, width, height, embedded)
    }

    /// Atiende un clic con las regiones de la última vista dibujada.
    pub fn click(&mut self, x: f32, y: f32) -> Option<PanelAction> {
        let hit = self
            .regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .copied();
        if self.edit.is_some() {
            return match hit {
                Some(region) if region.id.starts_with("calendar.edit.") => self.click_edit(region),
                _ => {
                    self.close_edit();
                    None
                }
            };
        }
        let Some(region) = hit else {
            self.focus = None;
            return None;
        };
        match region.id {
            DAY => {
                if let Some(day) = self.grid.get(region.extra as usize).copied() {
                    self.select_day(day.date);
                }
                self.focus = None;
            }
            PREV => {
                self.move_month(-1);
                self.focus = None;
            }
            NEXT => {
                self.move_month(1);
                self.focus = None;
            }
            TODAY => {
                self.select_today();
                self.focus = None;
            }
            QUICK => {
                self.focus = Some(Focus::Quick);
            }
            QUICK_ADD => {
                let _ = self.submit_quick();
                self.focus = Some(Focus::Quick);
            }
            EVENT => {
                if let Some(id) = self
                    .day_items
                    .get(region.extra as usize)
                    .map(|occurrence| occurrence.event_id.clone())
                {
                    self.edit_event(&id);
                }
            }
            EVENT_COPY => {
                if let Some(occurrence) = self.day_items.get(region.extra as usize) {
                    return Some(PanelAction::Copy(self.event_summary(occurrence)));
                }
            }
            EVENT_REMOVE => {
                if let Some(id) = self
                    .day_items
                    .get(region.extra as usize)
                    .map(|occurrence| occurrence.event_id.clone())
                {
                    self.remove_event(&id);
                }
            }
            _ => {
                self.focus = None;
            }
        }
        None
    }

    /// Aplica una tecla virtual Win32 al foco actual. Devuelve si algo cambió.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match self.focus {
            Some(Focus::Quick) => self.key_quick(vk, ctrl, shift),
            Some(Focus::Edit(field)) => self.key_edit(field, vk, ctrl, shift),
            None => self.key_idle(vk),
        }
    }

    /// Inserta un carácter imprimible en el campo enfocado.
    pub fn char_input(&mut self, ch: char) -> bool {
        match self.focus {
            Some(Focus::Quick) => {
                let changed = self.quick.edit.insert_char(ch);
                if changed {
                    self.quick_error = None;
                }
                changed
            }
            Some(Focus::Edit(field)) => {
                let Some(edit) = self.edit.as_mut() else {
                    self.focus = None;
                    return false;
                };
                let changed = edit.field_mut(field).edit.insert_char(ch);
                if changed {
                    edit.error = None;
                    edit.confirm_delete = false;
                }
                changed
            }
            None => false,
        }
    }

    /// Pega texto en el campo enfocado.
    pub fn paste(&mut self, text: &str) -> bool {
        match self.focus {
            Some(Focus::Quick) => {
                let changed = self.quick.edit.paste(text);
                if changed {
                    self.quick_error = None;
                }
                changed
            }
            Some(Focus::Edit(field)) => {
                let Some(edit) = self.edit.as_mut() else {
                    self.focus = None;
                    return false;
                };
                let changed = edit.field_mut(field).edit.paste(text);
                if changed {
                    edit.error = None;
                    edit.confirm_delete = false;
                }
                changed
            }
            None => false,
        }
    }

    /// Texto seleccionado del campo enfocado (para Ctrl+C).
    pub fn copy(&self) -> Option<String> {
        match self.focus {
            Some(Focus::Quick) => self.quick.edit.copy(),
            Some(Focus::Edit(field)) => self.edit.as_ref()?.field(field).edit.copy(),
            None => None,
        }
    }

    /// Desplaza la lista del día con la rueda (delta Win32: negativo baja).
    pub fn wheel(&mut self, delta: i32) -> bool {
        if self.edit.is_some() {
            return false;
        }
        let before = self.list.scroll;
        self.list.wheel(
            delta,
            self.list_row_h,
            self.day_items.len(),
            self.list_view_h,
        );
        self.list.scroll != before
    }

    fn draw_edit_layer(
        &mut self,
        painter: &mut Painter<'_>,
        theme: &Theme,
        width: f32,
        height: f32,
        embedded: bool,
    ) -> Result<()> {
        let Some(edit) = self.edit.as_mut() else {
            return Ok(());
        };
        let focus = match self.focus {
            Some(Focus::Edit(field)) => Some(field),
            _ => None,
        };
        draw_edit(
            painter,
            theme,
            &mut self.regions,
            edit,
            focus,
            width,
            height,
            embedded,
        )
    }

    fn close_edit(&mut self) {
        self.edit = None;
        if matches!(self.focus, Some(Focus::Edit(_))) {
            self.focus = None;
        }
    }

    fn set_edit_error(&mut self, message: String) {
        if let Some(edit) = self.edit.as_mut() {
            edit.error = Some(message);
            edit.confirm_delete = false;
        }
    }

    /// Evento actualizado a partir de los campos, o clave i18n del primer error.
    fn build_edit_update(&self) -> std::result::Result<CalendarEvent, &'static str> {
        let Some(edit) = self.edit.as_ref() else {
            return Err("calendar.save_error");
        };
        let Some(original) = self.store.get(&edit.id).cloned() else {
            return Err("calendar.save_error");
        };
        let title = edit.title.edit.text().trim().to_string();
        if title.is_empty() {
            return Err("calendar.error.title");
        }
        let Some(start_dt) = parse_local_datetime(edit.start.edit.text()) else {
            return Err("calendar.error.datetime");
        };
        let Some(end_dt) = parse_local_datetime(edit.end.edit.text()) else {
            return Err("calendar.error.datetime");
        };
        if end_dt < start_dt {
            return Err("calendar.error.range");
        }
        let reminder_raw = edit.reminder.edit.text().trim();
        let reminder = if reminder_raw.is_empty() {
            None
        } else {
            match reminder_raw.parse::<u32>() {
                Ok(minutes) => Some(minutes),
                Err(_) => return Err("calendar.error.reminder"),
            }
        };
        let (start, end) = if edit.all_day {
            let start_date = start_dt.date();
            let end_date = end_dt.date();
            let end_date = if end_date <= start_date {
                start_date
                    .checked_add_days(Days::new(1))
                    .unwrap_or(start_date)
            } else {
                end_date
            };
            (local_midnight_ms(start_date), local_midnight_ms(end_date))
        } else {
            (local_to_ms(start_dt), local_to_ms(end_dt))
        };
        let mut next = original;
        next.title = title;
        next.description = edit.description.edit.text().trim().to_string();
        next.location = edit.location.edit.text().trim().to_string();
        next.start = start;
        next.end = end.max(start);
        next.all_day = edit.all_day;
        next.reminder_minutes_before = reminder;
        Ok(next)
    }

    fn click_edit(&mut self, region: Region) -> Option<PanelAction> {
        match region.id {
            EDIT_CARD => {}
            EDIT_CLOSE => self.close_edit(),
            EDIT_FIELD => {
                if let Some(field) = EditField::from_index(region.extra) {
                    self.focus = Some(Focus::Edit(field));
                }
            }
            EDIT_ALLDAY => self.toggle_edit_all_day(),
            EDIT_SAVE => {
                let _ = self.save_edit();
            }
            EDIT_DELETE => {
                let _ = self.request_delete_edit();
            }
            EDIT_OPEN => {
                if let Some(edit) = self.edit.as_ref() {
                    let location = edit.location.edit.text().trim();
                    if !location.is_empty() {
                        return Some(PanelAction::Open(location.to_string()));
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn remove_event(&mut self, id: &str) {
        match self.store.delete(id) {
            Ok(_) => {
                if self.edit.as_ref().is_some_and(|edit| edit.id == id) {
                    self.close_edit();
                }
            }
            Err(_) => self.quick_error = Some("calendar.save_error"),
        }
    }

    fn event_summary(&self, occurrence: &Occurrence) -> String {
        let title = self
            .store
            .get(&occurrence.event_id)
            .map(|event| event.title.as_str())
            .unwrap_or("");
        if occurrence.all_day {
            format!(
                "{} {} - {title}",
                ms_to_local(occurrence.start).format("%Y-%m-%d"),
                i18n::t("calendar.all_day")
            )
        } else {
            format!(
                "{} - {title}",
                ms_to_local(occurrence.start).format("%Y-%m-%d %H:%M")
            )
        }
    }

    fn key_quick(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        match vk {
            VK_RETURN => {
                let _ = self.submit_quick();
                return true;
            }
            VK_ESCAPE => {
                self.focus = None;
                return true;
            }
            VK_TAB => {
                self.focus = None;
                return true;
            }
            _ => {}
        }
        self.key_text_quick(vk, ctrl, shift)
    }

    fn key_text_quick(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        let Some(changed) = Self::edit_key(&mut self.quick.edit, vk, ctrl, shift) else {
            return false;
        };
        if changed {
            self.quick_error = None;
        }
        changed
    }

    fn key_edit(&mut self, field: EditField, vk: u32, ctrl: bool, shift: bool) -> bool {
        match vk {
            VK_ESCAPE => {
                self.close_edit();
                return true;
            }
            VK_RETURN => {
                let _ = self.save_edit();
                return true;
            }
            VK_TAB => {
                let next = if shift { field.prev() } else { field.next() };
                self.focus = Some(Focus::Edit(next));
                return true;
            }
            _ => {}
        }
        let Some(edit) = self.edit.as_mut() else {
            self.focus = None;
            return false;
        };
        let field_edit = &mut edit.field_mut(field).edit;
        let Some(changed) = Self::edit_key(field_edit, vk, ctrl, shift) else {
            return false;
        };
        if changed {
            edit.error = None;
            edit.confirm_delete = false;
        }
        changed
    }

    fn key_idle(&mut self, vk: u32) -> bool {
        match vk {
            VK_TAB => {
                self.focus = Some(Focus::Quick);
                true
            }
            VK_LEFT => self.nudge_day(-1),
            VK_RIGHT => self.nudge_day(1),
            VK_UP => self.nudge_day(-7),
            VK_DOWN => self.nudge_day(7),
            VK_PRIOR => {
                self.move_month(-1);
                true
            }
            VK_NEXT => {
                self.move_month(1);
                true
            }
            VK_HOME => {
                self.select_today();
                true
            }
            _ => false,
        }
    }

    fn nudge_day(&mut self, delta: i64) -> bool {
        let target = if delta >= 0 {
            self.selected_day.checked_add_days(Days::new(delta as u64))
        } else {
            self.selected_day
                .checked_sub_days(Days::new(delta.unsigned_abs()))
        };
        let Some(date) = target else {
            return false;
        };
        self.select_day(date);
        true
    }

    /// Teclas comunes de edición de texto; `None` si la tecla no aplica al campo.
    fn edit_key(edit: &mut TextEdit, vk: u32, ctrl: bool, shift: bool) -> Option<bool> {
        if ctrl {
            match vk {
                VK_A => {
                    let had = edit.has_selection();
                    edit.select_all();
                    return Some(!had && edit.has_selection());
                }
                VK_Z => return Some(if shift { edit.redo() } else { edit.undo() }),
                VK_Y => return Some(edit.redo()),
                _ => {}
            }
        }
        let key = match vk {
            VK_BACK => Key::Backspace,
            VK_DELETE => Key::Delete,
            VK_LEFT => Key::Left,
            VK_RIGHT => Key::Right,
            VK_UP => Key::Up,
            VK_DOWN => Key::Down,
            VK_HOME => Key::Home,
            VK_END => Key::End,
            _ => return None,
        };
        Some(edit.key(key, ctrl, shift))
    }
}

impl EditState {
    fn field(&self, field: EditField) -> &TextField {
        match field {
            EditField::Title => &self.title,
            EditField::Start => &self.start,
            EditField::End => &self.end,
            EditField::Reminder => &self.reminder,
            EditField::Location => &self.location,
            EditField::Description => &self.description,
        }
    }
}

/// Cuadrícula del mes: semanas de lunes a domingo, con 5 o 6 filas (mínimo 35 celdas).
/// Devuelve vacío si el año o el mes no son válidos.
pub fn month_grid(year: i32, month: u32) -> Vec<GridDay> {
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return Vec::new();
    };
    let days = days_in_month(year, month);
    if days == 0 {
        return Vec::new();
    }
    let offset = first.weekday().num_days_from_monday();
    let cells = ((offset + days).div_ceil(7).max(5) * 7) as usize;
    let Some(start) = first.checked_sub_days(Days::new(u64::from(offset))) else {
        return Vec::new();
    };
    let mut grid = Vec::with_capacity(cells);
    for index in 0..cells {
        let Some(date) = start.checked_add_days(Days::new(index as u64)) else {
            break;
        };
        grid.push(GridDay {
            date,
            in_month: date.year() == year && date.month() == month,
        });
    }
    grid
}

/// Suma `delta` meses a `(year, month)` normalizando el mes a 1..=12.
pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = i64::from(year) * 12 + i64::from(month.clamp(1, 12)) - 1 + i64::from(delta);
    let year = total.div_euclid(12) as i32;
    let month = total.rem_euclid(12) as u32 + 1;
    (year, month)
}

/// Formato canónico de los campos de fecha y hora del editor.
pub fn format_local_datetime(datetime: NaiveDateTime) -> String {
    datetime.format("%Y-%m-%d %H:%M").to_string()
}

/// Interpreta `YYYY-MM-DD HH:MM` en hora local de pared.
pub fn parse_local_datetime(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M").ok()
}

/// Separa el texto de la caja rápida en título y fecha/hora. Primero prueba el texto
/// completo y después cada sufijo quitando palabras iniciales; el primer acierto gana.
pub fn parse_quick(text: &str, now: NaiveDateTime) -> Option<(String, NaiveDateTime)> {
    let original = text.trim();
    if original.is_empty() {
        return None;
    }
    if let Some(when) = natural::parse(original, now) {
        return Some((original.to_string(), when));
    }
    let starts = token_starts(original);
    for pair in starts.windows(2) {
        let skipped = original[pair[0]..pair[1]].trim();
        // Un título no lleva tokens con forma de fecha u hora: si aparece uno, el texto
        // tenía una fecha inválida y no se sigue recortando.
        if looks_temporal(skipped) {
            break;
        }
        let suffix = &original[pair[1]..];
        if let Some(when) = natural::parse(suffix, now) {
            let prefix = original[..pair[1]].trim();
            let title = if prefix.is_empty() { original } else { prefix };
            return Some((title.to_string(), when));
        }
    }
    None
}

fn looks_temporal(token: &str) -> bool {
    token.chars().any(|ch| ch == ':' || ch == '/')
        || (token.contains('-') && token.chars().any(|ch| ch.is_ascii_digit()))
}

fn token_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut in_token = false;
    for (index, ch) in text.char_indices() {
        if ch.is_whitespace() {
            in_token = false;
        } else if !in_token {
            starts.push(index);
            in_token = true;
        }
    }
    starts
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return 0;
    };
    first
        .checked_add_months(Months::new(1))
        .and_then(|next| next.pred_opt())
        .map_or(0, |last| last.day())
}

/// Primera y última fecha local tocadas por una ocurrencia (el fin es exclusivo).
fn occurrence_span(occurrence: &Occurrence) -> (NaiveDate, NaiveDate) {
    let start = ms_to_local(occurrence.start).date();
    let end = if occurrence.end > occurrence.start {
        ms_to_local(occurrence.end.saturating_sub(1))
            .date()
            .max(start)
    } else {
        start
    };
    (start, end)
}

fn reg(
    painter: &mut Painter<'_>,
    regions: &mut Vec<Region>,
    id: &'static str,
    rect: Rect,
    extra: u64,
) {
    painter.region_with(id, rect, extra);
    regions.push(Region { id, rect, extra });
}

fn draw_header(painter: &mut Painter<'_>, theme: &Theme, width: f32) -> Result<()> {
    let logo = Rect::new(MARGIN_X, 16.0, 36.0, 36.0);
    painter.rounded_rect(logo, 10.0, theme.accent_soft)?;
    painter.icon(GLYPH_CALENDAR, logo, 18.0, theme.accent, Align::Center)?;
    let x = MARGIN_X + 36.0 + 12.0;
    let text_w = (width - x - MARGIN_X).max(0.0);
    painter.text(
        &i18n::t("calendar.title"),
        Rect::new(x, 10.0, text_w, 34.0),
        TextStyle::new(26.0, 700, theme.text, Align::Left),
    )?;
    painter.text(
        &i18n::t("calendar.subtitle"),
        Rect::new(x, 42.0, text_w, 18.0),
        TextStyle::new(12.5, 400, theme.muted, Align::Left),
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_month(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    days: &[GridDay],
    marks: &[bool],
    year: i32,
    month: u32,
    selected: NaiveDate,
    today: NaiveDate,
    area: Rect,
    embedded: bool,
) -> Result<()> {
    let nav_h = if embedded { EMBED_NAV_H } else { NAV_H };
    let nav_radius = if embedded { 9.0 } else { 10.0 };
    // Navegacion: mes anterior, mes siguiente y vuelta a hoy.
    let prev = Rect::new(area.x, area.y, nav_h, nav_h);
    let next = Rect::new(area.x + nav_h + 6.0, area.y, nav_h, nav_h);
    for (rect, glyph, id) in [(prev, GLYPH_PREV, PREV), (next, GLYPH_NEXT, NEXT)] {
        painter.rounded_rect(rect, nav_radius, theme.glass_strong)?;
        painter.icon(
            glyph,
            rect,
            if embedded { 10.5 } else { 11.0 },
            theme.text,
            Align::Center,
        )?;
        reg(painter, regions, id, rect, 0);
    }
    let today_label = i18n::t("calendar.today");
    let today_w = if embedded { 58.0 } else { 68.0 };
    let today_rect = Rect::new(area.x + area.w - today_w, area.y, today_w, nav_h);
    painter.rounded_rect(today_rect, nav_radius, theme.glass_strong)?;
    painter.text(
        &today_label,
        today_rect,
        TextStyle::new(
            if embedded { 11.5 } else { 12.5 },
            600,
            theme.text,
            Align::Center,
        ),
    )?;
    reg(painter, regions, TODAY, today_rect, 0);

    let title_x = next.x + next.w + 10.0;
    let title_w = (today_rect.x - 8.0 - title_x).max(0.0);
    let title = format!("{} {}", i18n::t(&format!("calendar.month.{month}")), year);
    painter.text(
        &title,
        Rect::new(title_x, area.y, title_w, nav_h),
        TextStyle::new(
            if embedded { 15.5 } else { 18.0 },
            700,
            theme.text,
            Align::Left,
        ),
    )?;

    // Encabezado de dias de la semana y cuadricula.
    let cell_w = area.w / 7.0;
    let weekday_y = area.y + nav_h + 4.0;
    let weekday_h = if embedded { EMBED_WEEKDAY_H } else { WEEKDAY_H };
    let weekday_size = if embedded { 11.0 } else { 11.5 };
    for col in 0..7 {
        let label = i18n::t(&format!("calendar.weekday.{col}"));
        painter.text(
            &label,
            Rect::new(area.x + col as f32 * cell_w, weekday_y, cell_w, weekday_h),
            TextStyle::new(weekday_size, 600, theme.muted, Align::Center),
        )?;
    }
    let mut grid_top = weekday_y + weekday_h + 2.0;
    let rows = (days.len() / 7).max(1) as f32;
    let row_h = if embedded {
        ((area.y + area.h - grid_top) / rows).clamp(18.0, 38.0)
    } else {
        ((area.y + area.h - grid_top) / rows).clamp(18.0, 56.0)
    };
    if embedded {
        // Centra la cuadricula en el alto sobrante para no dejar un hueco inferior.
        let extra = area.y + area.h - (grid_top + rows * row_h);
        grid_top += (extra / 2.0).max(0.0);
    }
    let num_size = if embedded { 12.0 } else { 13.0 };
    let num_h = if embedded { 18.0 } else { 20.0 };
    for (index, day) in days.iter().enumerate() {
        let row = index / 7;
        let col = index % 7;
        let cell = Rect::new(
            area.x + col as f32 * cell_w,
            grid_top + row as f32 * row_h,
            cell_w,
            row_h,
        );
        let cx = cell.x + cell_w / 2.0;
        let cy = cell.y + row_h * if embedded { 0.36 } else { 0.40 };
        let radius = if embedded {
            (row_h * 0.32).clamp(6.0, 12.0).min(cell_w * 0.3)
        } else {
            (row_h * 0.32).clamp(7.0, 15.0).min(cell_w * 0.3)
        };
        let is_today = day.date == today;
        let is_selected = day.date == selected;
        if is_today || is_selected {
            let halo = (radius + 3.0).min(row_h * 0.5 - 0.5).max(radius);
            painter.rounded_rect(
                Rect::new(cx - halo, cy - halo, halo * 2.0, halo * 2.0),
                10.0,
                theme.glass_strong,
            )?;
        }
        if is_today {
            painter.rounded_rect(
                Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
                radius,
                theme.accent,
            )?;
        }
        let color = if is_today {
            theme.on_accent
        } else if day.in_month {
            theme.text
        } else {
            theme.muted
        };
        let weight = if is_today || is_selected { 600 } else { 500 };
        painter.text(
            &day.date.day().to_string(),
            Rect::new(cell.x, cy - num_h / 2.0, cell_w, num_h),
            TextStyle::new(num_size, weight, color, Align::Center),
        )?;
        if marks.get(index).copied().unwrap_or(false) {
            let dot_y = (cy + radius + 4.0).min(cell.y + row_h - 3.5);
            painter.rounded_rect(
                Rect::new(cx - 1.8, dot_y - 1.8, 3.6, 3.6),
                1.8,
                theme.accent,
            )?;
        }
        reg(painter, regions, DAY, cell, index as u64);
    }
    Ok(())
}

fn format_day_label(date: NaiveDate) -> String {
    let weekday = i18n::t(&format!(
        "calendar.weekday.{}",
        date.weekday().num_days_from_monday()
    ));
    let month = i18n::t(&format!("calendar.month.{}", date.month()));
    format!("{} {} {} {}", weekday, date.day(), month, date.year())
}

/// Dibuja la tarjeta de eventos del día seleccionado y devuelve el alto visible de la lista.
#[allow(clippy::too_many_arguments)]
fn draw_day_list(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    list: &mut ListState,
    items: &[Occurrence],
    events: &[CalendarEvent],
    day: NaiveDate,
    area: Rect,
    embedded: bool,
) -> Result<f32> {
    if area.w <= 2.0 || area.h <= 2.0 {
        return Ok(0.0);
    }
    draw_card(painter, theme, area, embedded)?;
    let row_h = if embedded { EMBED_ROW_H } else { ROW_H };
    let head_h = if embedded {
        EMBED_LIST_HEAD_H
    } else {
        LIST_HEAD_H
    };
    let inset = if embedded { 12.0 } else { 16.0 };
    painter.text(
        &format_day_label(day),
        Rect::new(
            area.x + inset,
            area.y + if embedded { 7.0 } else { 10.0 },
            (area.w - inset * 2.0).max(0.0),
            if embedded { 18.0 } else { 20.0 },
        ),
        TextStyle::new(
            if embedded { 12.5 } else { 13.0 },
            600,
            theme.text,
            Align::Left,
        ),
    )?;
    painter.hline(
        area.x + inset,
        area.y + head_h - 1.0,
        (area.w - inset * 2.0).max(0.0),
        1.0,
        theme.line,
    )?;
    let view = Rect::new(
        area.x + 6.0,
        area.y + head_h,
        (area.w - 12.0).max(0.0),
        (area.h - head_h - 6.0).max(0.0),
    );
    if view.w <= 0.0 || view.h <= 0.0 {
        return Ok(0.0);
    }
    let max_scroll = ListState::max_scroll(row_h, items.len(), view.h);
    list.scroll = if list.scroll.is_finite() {
        list.scroll.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    if items.is_empty() {
        painter.text(
            &i18n::t("calendar.no_events"),
            Rect::new(
                view.x + 10.0,
                view.y + if embedded { 6.0 } else { 8.0 },
                (view.w - 20.0).max(0.0),
                24.0,
            ),
            TextStyle::new(
                if embedded { 12.0 } else { 12.5 },
                400,
                theme.muted,
                Align::Left,
            ),
        )?;
        return Ok(view.h);
    }

    let scroll = list.scroll;
    let (first, last) = visible_range(scroll, row_h, view.h, items.len());
    let all_day_label = i18n::t("calendar.all_day");
    let copy_rect_x = view.x + view.w - if embedded { 42.0 } else { 48.0 };
    let remove_rect_x = view.x + view.w - if embedded { 21.0 } else { 25.0 };
    let row_inset = if embedded { 10.0 } else { 12.0 };
    let when_w = if embedded { 60.0 } else { 68.0 };
    let title_offset = if embedded { 70.0 } else { 84.0 };
    let button_w = if embedded { 20.0 } else { 22.0 };
    painter.push_clip(view);
    for index in first..last {
        let top = view.y - scroll + index as f32 * row_h;
        let row = Rect::new(view.x, top, view.w, row_h);
        let Some(occurrence) = items.get(index) else {
            continue;
        };
        let when = if occurrence.all_day {
            all_day_label.clone()
        } else {
            ms_to_local(occurrence.start).format("%H:%M").to_string()
        };
        painter.text(
            &when,
            Rect::new(row.x + row_inset, top + 4.0, when_w, 18.0),
            TextStyle::new(
                if embedded { 11.0 } else { 11.5 },
                600,
                theme.accent,
                Align::Left,
            ),
        )?;
        let event = events.iter().find(|event| event.id == occurrence.event_id);
        let title = event.map(|event| event.title.as_str()).unwrap_or("");
        let title_x = row.x + title_offset;
        let title_w = (row.w - title_offset - if embedded { 44.0 } else { 52.0 }).max(0.0);
        let (title_y, title_h) = if embedded { (3.0, 17.0) } else { (4.0, 18.0) };
        if !title.is_empty() {
            painter.text(
                title,
                Rect::new(title_x, top + title_y, title_w, title_h),
                TextStyle::new(
                    if embedded { 12.5 } else { 13.0 },
                    600,
                    theme.text,
                    Align::Left,
                ),
            )?;
        }
        if let Some(location) = event.map(|event| event.location.as_str())
            && !location.is_empty()
        {
            let (loc_y, loc_h) = if embedded { (20.0, 14.0) } else { (21.0, 16.0) };
            painter.text(
                location,
                Rect::new(title_x, top + loc_y, title_w, loc_h),
                TextStyle::new(
                    if embedded { 11.0 } else { 11.5 },
                    400,
                    theme.muted,
                    Align::Left,
                ),
            )?;
        }
        if index + 1 < items.len() {
            let divider_inset = if embedded { 8.0 } else { 10.0 };
            painter.hline(
                row.x + divider_inset,
                top + row_h - 0.5,
                (row.w - divider_inset * 2.0).max(0.0),
                1.0,
                theme.line,
            )?;
        }
        let button_y = top + if embedded { 9.0 } else { 11.0 };
        let copy_rect = Rect::new(copy_rect_x, button_y, button_w, button_w);
        let remove_rect = Rect::new(remove_rect_x, button_y, button_w, button_w);
        painter.icon(
            GLYPH_COPY,
            copy_rect,
            if embedded { 10.5 } else { 11.0 },
            theme.muted,
            Align::Center,
        )?;
        painter.text(
            "×",
            remove_rect,
            TextStyle::new(
                if embedded { 14.0 } else { 15.0 },
                500,
                theme.muted,
                Align::Center,
            ),
        )?;

        let visible_top = top.max(view.y);
        let visible_bottom = (top + row_h).min(view.y + view.h);
        if visible_bottom > visible_top {
            reg(
                painter,
                regions,
                EVENT,
                Rect::new(row.x, visible_top, row.w, visible_bottom - visible_top),
                index as u64,
            );
        }
        // Los botones solo responden si la fila está completa dentro de la vista.
        if top >= view.y - 0.01 && top + row_h <= view.y + view.h + 0.01 {
            reg(painter, regions, EVENT_COPY, copy_rect, index as u64);
            reg(painter, regions, EVENT_REMOVE, remove_rect, index as u64);
        }
    }
    painter.pop_clip();

    if max_scroll > 0.0 {
        let track = view.h;
        let content = items.len() as f32 * row_h;
        let thumb = (track * track / content).clamp(24.0_f32.min(track), track);
        let y = view.y + (track - thumb) * (scroll / max_scroll);
        painter.rounded_rect(
            Rect::new(view.x + view.w - 4.0, y, 4.0, thumb),
            2.0,
            theme.muted.with_alpha(110),
        )?;
    }
    Ok(view.h)
}

#[allow(clippy::too_many_arguments)]
fn draw_quick(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    quick: &mut TextField,
    focused: bool,
    error_key: Option<&'static str>,
    area: Rect,
    embedded: bool,
) -> Result<()> {
    let quick_h = if embedded { EMBED_QUICK_H } else { QUICK_H };
    let button_w = if embedded { 32.0 } else { QUICK_BTN_W };
    let field_w = (area.w - button_w - 8.0).max(0.0);
    let field_rect = Rect::new(area.x, area.y, field_w, quick_h);
    let add_rect = Rect::new(area.x + area.w - button_w, area.y, button_w, quick_h);
    let placeholder = i18n::t("calendar.new_event");
    quick.draw(
        painter,
        theme,
        QUICK,
        field_rect,
        focused,
        Some(&placeholder),
    )?;
    reg(painter, regions, QUICK, field_rect, 0);

    painter.rounded_rect(add_rect, if embedded { 9.0 } else { 10.0 }, theme.accent)?;
    painter.text(
        "+",
        add_rect,
        TextStyle::new(
            if embedded { 18.0 } else { 20.0 },
            500,
            theme.on_accent,
            Align::Center,
        ),
    )?;
    reg(painter, regions, QUICK_ADD, add_rect, 0);

    let hint_y = area.y + quick_h + 2.0;
    let hint_h = if embedded {
        EMBED_QUICK_HINT_H
    } else {
        QUICK_HINT_H
    };
    let hint_size = if embedded { 11.0 } else { 11.5 };
    let hint_rect = Rect::new(area.x + 2.0, hint_y, (area.w - 4.0).max(0.0), hint_h);
    match error_key {
        Some(key) => {
            painter.text(
                &i18n::t(key),
                hint_rect,
                TextStyle::new(hint_size, 500, theme.danger, Align::Left),
            )?;
        }
        None => {
            painter.text(
                &i18n::t("calendar.quick_hint"),
                hint_rect,
                TextStyle::new(hint_size, 400, theme.muted, Align::Left),
            )?;
        }
    }
    Ok(())
}

fn draw_edit_field(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    field: &mut TextField,
    which: EditField,
    focus: Option<EditField>,
    rect: Rect,
) -> Result<()> {
    field.draw(painter, theme, EDIT_FIELD, rect, focus == Some(which), None)?;
    reg(painter, regions, EDIT_FIELD, rect, which as u64);
    Ok(())
}

fn draw_label(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    key: &str,
    size: f32,
) -> Result<()> {
    painter.text(
        &i18n::t(key),
        rect,
        TextStyle::new(size, 600, theme.muted, Align::Left),
    )
}

/// Medidas de la tarjeta de edicion; en modo embebido se compactan y se reducen
/// un poco mas si el alto disponible no alcanza.
struct EditMetrics {
    pad: f32,
    head: f32,
    gap: f32,
    label_h: f32,
    field_h: f32,
    btn_h: f32,
    error_h: f32,
    extra_gap: f32,
    title_size: f32,
    label_size: f32,
    button_size: f32,
    close_size: f32,
    delete_w: f32,
    save_w: f32,
    open_w: f32,
}

impl EditMetrics {
    fn full() -> Self {
        Self {
            pad: EDIT_PAD,
            head: EDIT_HEAD,
            gap: EDIT_GAP,
            label_h: EDIT_LABEL,
            field_h: EDIT_FIELD_H,
            btn_h: EDIT_BTN_H,
            error_h: EDIT_ERROR_H,
            extra_gap: 6.0,
            title_size: 16.0,
            label_size: 11.5,
            button_size: 13.0,
            close_size: 26.0,
            delete_w: 126.0,
            save_w: 116.0,
            open_w: 32.0,
        }
    }

    fn compact() -> Self {
        Self {
            pad: 10.0,
            head: 22.0,
            gap: 4.0,
            label_h: 12.0,
            field_h: 25.0,
            btn_h: 26.0,
            error_h: 14.0,
            extra_gap: 4.0,
            title_size: 14.5,
            label_size: 11.0,
            button_size: 12.5,
            close_size: 22.0,
            delete_w: 108.0,
            save_w: 100.0,
            open_w: 28.0,
        }
    }

    fn card_height(&self, has_error: bool) -> f32 {
        let row = self.label_h + self.field_h;
        self.pad * 2.0
            + self.head
            + self.gap
            + 5.0 * row
            + 4.0 * self.gap
            + self.extra_gap
            + if has_error { self.error_h } else { 0.0 }
            + self.extra_gap
            + self.btn_h
    }

    fn for_height(embedded: bool, height: f32, has_error: bool) -> Self {
        if !embedded {
            return Self::full();
        }
        let mut metrics = Self::compact();
        let max_h = (height - 8.0).max(120.0);
        while metrics.card_height(has_error) > max_h {
            if metrics.field_h > 20.0 {
                metrics.field_h -= 1.0;
            } else if metrics.gap > 2.0 {
                metrics.gap -= 0.5;
            } else if metrics.pad > 6.0 {
                metrics.pad -= 0.5;
            } else if metrics.head > 18.0 {
                metrics.head -= 1.0;
            } else if metrics.btn_h > 22.0 {
                metrics.btn_h -= 1.0;
            } else if metrics.error_h > 12.0 {
                metrics.error_h -= 1.0;
            } else {
                break;
            }
        }
        metrics
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_edit(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    edit: &mut EditState,
    focus: Option<EditField>,
    width: f32,
    height: f32,
    embedded: bool,
) -> Result<()> {
    // Fondo atenuado y tarjeta centrada.
    painter.rounded_rect(
        Rect::new(0.0, 0.0, width, height),
        0.0,
        Rgba::BLACK.with_alpha(96),
    )?;
    let m = EditMetrics::for_height(embedded, height, edit.error.is_some());
    let card_radius = if embedded { 14.0 } else { 16.0 };
    let inner_pad = if embedded { 14.0 } else { 16.0 };
    let card_w = if embedded {
        (width - 24.0).clamp(280.0, 600.0)
    } else {
        (width - 32.0).clamp(280.0, 620.0)
    };
    let card_x = ((width - card_w) / 2.0).max(0.0);
    let card_h = m.card_height(edit.error.is_some());
    let card_y = ((height - card_h) / 2.0).max(2.0);
    let card = Rect::new(card_x, card_y, card_w, card_h);
    painter.rounded_rect(card, card_radius, theme.line)?;
    painter.rounded_rect(
        Rect::new(
            card.x + 1.0,
            card.y + 1.0,
            (card.w - 2.0).max(0.0),
            (card.h - 2.0).max(0.0),
        ),
        card_radius - 1.0,
        theme.card,
    )?;
    reg(painter, regions, EDIT_CARD, card, 0);

    let inner_x = card.x + inner_pad;
    let inner_w = (card.w - inner_pad * 2.0).max(0.0);
    let half_w = ((inner_w - 12.0) / 2.0).floor();

    // Cabecera con cierre.
    painter.text(
        &i18n::t("calendar.edit"),
        Rect::new(
            inner_x,
            card.y + m.pad,
            (inner_w - m.close_size - 10.0).max(0.0),
            m.head,
        ),
        TextStyle::new(m.title_size, 700, theme.text, Align::Left),
    )?;
    let close_rect = Rect::new(
        card.x + card.w - inner_pad - m.close_size,
        card.y + m.pad + ((m.head - m.close_size) / 2.0).max(0.0),
        m.close_size,
        m.close_size,
    );
    painter.rounded_rect(
        close_rect,
        if embedded { 7.0 } else { 8.0 },
        theme.glass_strong,
    )?;
    painter.text(
        "×",
        close_rect,
        TextStyle::new(
            if embedded { 13.0 } else { 15.0 },
            500,
            theme.text,
            Align::Center,
        ),
    )?;
    reg(painter, regions, EDIT_CLOSE, close_rect, 0);

    let mut y = card.y + m.pad + m.head + m.gap;
    let row_step = m.label_h + m.field_h + m.gap;
    // Título.
    draw_label(
        painter,
        theme,
        Rect::new(inner_x, y, inner_w, m.label_h),
        "calendar.field_title",
        m.label_size,
    )?;
    draw_edit_field(
        painter,
        theme,
        regions,
        &mut edit.title,
        EditField::Title,
        focus,
        Rect::new(inner_x, y + m.label_h, inner_w, m.field_h),
    )?;
    y += row_step;

    // Inicio y fin.
    draw_label(
        painter,
        theme,
        Rect::new(inner_x, y, half_w, m.label_h),
        "calendar.start",
        m.label_size,
    )?;
    draw_label(
        painter,
        theme,
        Rect::new(inner_x + half_w + 12.0, y, half_w, m.label_h),
        "calendar.end",
        m.label_size,
    )?;
    draw_edit_field(
        painter,
        theme,
        regions,
        &mut edit.start,
        EditField::Start,
        focus,
        Rect::new(inner_x, y + m.label_h, half_w, m.field_h),
    )?;
    draw_edit_field(
        painter,
        theme,
        regions,
        &mut edit.end,
        EditField::End,
        focus,
        Rect::new(inner_x + half_w + 12.0, y + m.label_h, half_w, m.field_h),
    )?;
    y += row_step;

    // Recordatorio y todo el día.
    draw_label(
        painter,
        theme,
        Rect::new(inner_x, y, half_w, m.label_h),
        "calendar.reminder",
        m.label_size,
    )?;
    draw_edit_field(
        painter,
        theme,
        regions,
        &mut edit.reminder,
        EditField::Reminder,
        focus,
        Rect::new(inner_x, y + m.label_h, half_w, m.field_h),
    )?;
    let second_x = inner_x + half_w + 12.0;
    let control_offset = m.label_h + ((m.field_h - 24.0) / 2.0).max(0.0);
    let switch_rect = Rect::new(second_x, y + control_offset, 44.0, 24.0);
    widgets::switch(painter, theme, EDIT_ALLDAY, switch_rect, edit.all_day)?;
    reg(painter, regions, EDIT_ALLDAY, switch_rect, 0);
    painter.text(
        &i18n::t("calendar.all_day"),
        Rect::new(
            second_x + 52.0,
            y + control_offset,
            (half_w - 52.0).max(0.0),
            24.0,
        ),
        TextStyle::new(
            if embedded { 12.5 } else { 13.0 },
            500,
            theme.text,
            Align::Left,
        ),
    )?;
    y += row_step;

    // Ubicación con botón para abrirla.
    draw_label(
        painter,
        theme,
        Rect::new(inner_x, y, inner_w, m.label_h),
        "calendar.location",
        m.label_size,
    )?;
    let open_rect = Rect::new(
        inner_x + inner_w - m.open_w,
        y + m.label_h,
        m.open_w,
        m.field_h,
    );
    draw_edit_field(
        painter,
        theme,
        regions,
        &mut edit.location,
        EditField::Location,
        focus,
        Rect::new(
            inner_x,
            y + m.label_h,
            (inner_w - m.open_w - 6.0).max(0.0),
            m.field_h,
        ),
    )?;
    painter.rounded_rect(
        open_rect,
        if embedded { 8.0 } else { 10.0 },
        theme.glass_strong,
    )?;
    painter.icon(
        GLYPH_OPEN,
        open_rect,
        if embedded { 12.0 } else { 13.0 },
        theme.text,
        Align::Center,
    )?;
    reg(painter, regions, EDIT_OPEN, open_rect, 0);
    y += row_step;

    // Descripción.
    draw_label(
        painter,
        theme,
        Rect::new(inner_x, y, inner_w, m.label_h),
        "calendar.description",
        m.label_size,
    )?;
    draw_edit_field(
        painter,
        theme,
        regions,
        &mut edit.description,
        EditField::Description,
        focus,
        Rect::new(inner_x, y + m.label_h, inner_w, m.field_h),
    )?;
    y += m.label_h + m.field_h + m.extra_gap;

    if let Some(message) = edit.error.as_deref() {
        painter.text(
            message,
            Rect::new(inner_x, y, inner_w, m.error_h),
            TextStyle::new(
                if embedded { 11.0 } else { 12.0 },
                500,
                theme.danger,
                Align::Left,
            ),
        )?;
        y += m.error_h + m.extra_gap;
    }

    // Botones: eliminar (con confirmación en el mismo botón) y guardar.
    let btn_radius = if embedded { 8.0 } else { 10.0 };
    let delete_rect = Rect::new(inner_x, y, m.delete_w, m.btn_h);
    let (delete_fill, delete_color, delete_label) = if edit.confirm_delete {
        (
            theme.danger,
            Rgba::WHITE,
            i18n::t("calendar.delete_confirm"),
        )
    } else {
        (theme.glass_strong, theme.danger, i18n::t("calendar.delete"))
    };
    painter.rounded_rect(delete_rect, btn_radius, delete_fill)?;
    painter.text(
        &delete_label,
        delete_rect,
        TextStyle::new(m.button_size, 600, delete_color, Align::Center),
    )?;
    reg(painter, regions, EDIT_DELETE, delete_rect, 0);

    let save_rect = Rect::new(inner_x + inner_w - m.save_w, y, m.save_w, m.btn_h);
    painter.rounded_rect(save_rect, btn_radius, theme.accent)?;
    painter.text(
        &i18n::t("calendar.save"),
        save_rect,
        TextStyle::new(m.button_size, 600, theme.on_accent, Align::Center),
    )?;
    reg(painter, regions, EDIT_SAVE, save_rect, 0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("dux-calendar-panel-{name}-{nanos}-{seq}"));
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

    fn panel(name: &str) -> (CalendarPanel, TempDir) {
        let dir = TempDir::new(name);
        let store = CalendarStore::open(dir.file("calendar.json"));
        (CalendarPanel::new(store), dir)
    }

    fn dt(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    fn ms(datetime: NaiveDateTime) -> i64 {
        local_to_ms(datetime)
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn febrero_bisiesto_2028_tiene_29_dias() {
        let grid = month_grid(2028, 2);
        assert_eq!(grid.len(), 35);
        assert!(date(2028, 2, 1).weekday() == Weekday::Tue);
        assert_eq!(grid[0].date, date(2028, 1, 31));
        assert!(!grid[0].in_month);
        assert_eq!(grid[1].date, date(2028, 2, 1));
        assert!(grid[1].in_month);
        assert_eq!(grid[29].date, date(2028, 2, 29));
        assert!(grid[29].in_month);
        assert_eq!(grid[30].date, date(2028, 3, 1));
        assert!(!grid[30].in_month);
        assert_eq!(grid[34].date, date(2028, 3, 5));
        let in_month: Vec<NaiveDate> = grid
            .iter()
            .filter(|day| day.in_month)
            .map(|day| day.date)
            .collect();
        assert_eq!(in_month.len(), 29);
        assert_eq!(in_month.first(), Some(&date(2028, 2, 1)));
        assert_eq!(in_month.last(), Some(&date(2028, 2, 29)));
    }

    #[test]
    fn febrero_no_bisiesto_de_2026_empieza_en_domingo() {
        let grid = month_grid(2026, 2);
        assert_eq!(grid.len(), 35);
        assert!(date(2026, 2, 1).weekday() == Weekday::Sun);
        // La primera fila arranca el lunes 26 de enero y el domingo 1 abre la última columna.
        assert_eq!(grid[0].date, date(2026, 1, 26));
        assert_eq!(grid[6].date, date(2026, 2, 1));
        assert!(grid[6].in_month);
        assert_eq!(grid[6].date.weekday(), Weekday::Sun);
        assert_eq!(grid.iter().filter(|day| day.in_month).count(), 28);
    }

    #[test]
    fn mes_que_empieza_en_domingo_ocupa_seis_filas() {
        // Noviembre de 2026 empieza en domingo y tiene 30 días.
        let grid = month_grid(2026, 11);
        assert_eq!(grid.len(), 42);
        assert_eq!(grid[0].date, date(2026, 10, 26));
        assert!(!grid[0].in_month);
        assert_eq!(grid[6].date, date(2026, 11, 1));
        assert!(grid[6].in_month);
        assert_eq!(grid[6].date.weekday(), Weekday::Sun);
        assert_eq!(grid[41].date, date(2026, 12, 6));
        assert!(!grid[41].in_month);
        let in_month: Vec<NaiveDate> = grid
            .iter()
            .filter(|day| day.in_month)
            .map(|day| day.date)
            .collect();
        assert_eq!(in_month.len(), 30);
        assert_eq!(in_month[0], date(2026, 11, 1));
        assert_eq!(in_month[29], date(2026, 11, 30));
    }

    #[test]
    fn mes_que_empieza_en_lunes_no_baja_de_cinco_filas() {
        // Febrero de 2027 empieza en lunes y tiene 28 días: 4 semanas reales, 5 filas mínimas.
        let grid = month_grid(2027, 2);
        assert_eq!(grid.len(), 35);
        assert_eq!(grid[0].date, date(2027, 2, 1));
        assert!(grid[0].in_month);
        assert_eq!(grid[27].date, date(2027, 2, 28));
        assert_eq!(grid[28].date, date(2027, 3, 1));
        assert!(!grid[28].in_month);
        assert_eq!(grid.iter().filter(|day| day.in_month).count(), 28);
        // Diciembre de 2026 empieza en martes: 35 celdas. Agosto de 2026 (sábado): 42.
        assert_eq!(month_grid(2026, 12).len(), 35);
        assert_eq!(month_grid(2026, 8).len(), 42);
    }

    #[test]
    fn month_grid_invalido_devuelve_vacio() {
        assert!(month_grid(2026, 0).is_empty());
        assert!(month_grid(2026, 13).is_empty());
        assert_eq!(month_grid(2026, 4).len(), 35);
    }

    #[test]
    fn shift_month_cruza_anios() {
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_month(2026, 6, -6), (2025, 12));
        assert_eq!(shift_month(2026, 6, -18), (2024, 12));
        assert_eq!(shift_month(2026, 3, 0), (2026, 3));
        assert_eq!(shift_month(2026, 12, 13), (2028, 1));
        assert_eq!(shift_month(2026, 5, -17), (2024, 12));
    }

    #[test]
    fn formato_y_parseo_de_fecha_del_editor() {
        let value = dt(2026, 12, 24, 17, 5);
        assert_eq!(format_local_datetime(value), "2026-12-24 17:05");
        assert_eq!(parse_local_datetime("2026-12-24 17:05"), Some(value));
        assert_eq!(
            parse_local_datetime("  2026-01-05 09:00  "),
            Some(dt(2026, 1, 5, 9, 0))
        );
        assert_eq!(parse_local_datetime("2026-12-24"), None);
        assert_eq!(parse_local_datetime("24/12/2026 17:05"), None);
        assert_eq!(parse_local_datetime("2026-02-30 10:00"), None);
        assert_eq!(parse_local_datetime("2026-12-24 25:00"), None);
        assert_eq!(parse_local_datetime(""), None);
    }

    #[test]
    fn seleccion_cambia_de_mes_y_ajusta_el_dia() {
        let (mut panel, _dir) = panel("seleccion");
        panel.select_day(date(2027, 1, 15));
        assert_eq!(panel.selected_day(), date(2027, 1, 15));
        assert_eq!(panel.view_month(), (2027, 1));
        panel.move_month(-1);
        assert_eq!(panel.view_month(), (2026, 12));
        assert_eq!(panel.selected_day(), date(2026, 12, 15));
        panel.move_month(1);
        assert_eq!(panel.view_month(), (2027, 1));
        assert_eq!(panel.selected_day(), date(2027, 1, 15));

        panel.select_day(date(2027, 1, 31));
        panel.move_month(1);
        assert_eq!(panel.view_month(), (2027, 2));
        assert_eq!(panel.selected_day(), date(2027, 2, 28));
        panel.move_month(1);
        assert_eq!(panel.selected_day(), date(2027, 3, 28));
    }

    #[test]
    fn alta_natural_con_titulo_y_hora() {
        let (mut panel, _dir) = panel("alta-hora");
        let now = dt(2026, 12, 24, 15, 30);
        let event = panel
            .add_from_input_with_now("Cita dentista mañana 17:00", now)
            .unwrap();
        assert_eq!(event.title, "Cita dentista");
        assert!(!event.all_day);
        assert_eq!(event.start, ms(dt(2026, 12, 25, 17, 0)));
        assert_eq!(event.end, ms(dt(2026, 12, 25, 18, 0)));
        assert_eq!(event.description, "");
        assert_eq!(event.reminder_minutes_before, None);
        assert_eq!(panel.store().len(), 1);
        assert_eq!(panel.selected_day(), date(2026, 12, 25));
        assert_eq!(panel.view_month(), (2026, 12));
    }

    #[test]
    fn alta_natural_variantes_de_titulo() {
        let (mut panel, _dir) = panel("alta-variantes");
        let now = dt(2026, 12, 24, 15, 30);

        let meeting = panel
            .add_from_input_with_now("reunión 25/12 10:00", now)
            .unwrap();
        assert_eq!(meeting.title, "reunión");
        assert!(!meeting.all_day);
        assert_eq!(meeting.start, ms(dt(2026, 12, 25, 10, 0)));
        assert_eq!(meeting.end, ms(dt(2026, 12, 25, 11, 0)));

        let long = panel
            .add_from_input_with_now("Dentista 25 de diciembre a las 9:00", now)
            .unwrap();
        assert_eq!(long.title, "Dentista");
        assert_eq!(long.start, ms(dt(2026, 12, 25, 9, 0)));

        // Hora sin fecha: hoy si aún no ha pasado.
        let today = panel
            .add_from_input_with_now("Cita a las 17:00", now)
            .unwrap();
        assert_eq!(today.title, "Cita");
        assert_eq!(today.start, ms(dt(2026, 12, 24, 17, 0)));

        let soon = panel
            .add_from_input_with_now("Reunión en 2 horas", now)
            .unwrap();
        assert_eq!(soon.title, "Reunión");
        assert_eq!(soon.start, ms(dt(2026, 12, 24, 17, 30)));
        assert_eq!(soon.end, ms(dt(2026, 12, 24, 18, 30)));

        let spaced = panel
            .add_from_input_with_now("Cita   dentista   mañana   17:00", now)
            .unwrap();
        assert_eq!(spaced.title, "Cita   dentista");
        assert_eq!(panel.store().len(), 5);
    }

    #[test]
    fn alta_natural_sin_hora_es_todo_el_dia() {
        let (mut panel, _dir) = panel("alta-dia");
        let now = dt(2026, 12, 24, 15, 30);
        let event = panel
            .add_from_input_with_now("Dentista 25 de diciembre", now)
            .unwrap();
        assert_eq!(event.title, "Dentista");
        assert!(event.all_day);
        assert_eq!(event.start, ms(dt(2026, 12, 25, 0, 0)));
        assert_eq!(event.end, ms(dt(2026, 12, 26, 0, 0)));
        assert_eq!(panel.selected_day(), date(2026, 12, 25));

        // Texto que es solo fecha: el título es el texto completo.
        let only = panel.add_from_input_with_now("mañana", now).unwrap();
        assert_eq!(only.title, "mañana");
        assert!(only.all_day);
        assert_eq!(only.start, ms(dt(2026, 12, 25, 0, 0)));
        assert_eq!(only.end, ms(dt(2026, 12, 26, 0, 0)));

        // "medianoche" también resuelve a medianoche: todo el día.
        let midnight = panel
            .add_from_input_with_now("Cierre mañana medianoche", now)
            .unwrap();
        assert_eq!(midnight.title, "Cierre");
        assert!(midnight.all_day);
        assert_eq!(midnight.start, ms(dt(2026, 12, 25, 0, 0)));
    }

    #[test]
    fn alta_natural_errores_suaves() {
        let (mut panel, _dir) = panel("alta-errores");
        let now = dt(2026, 12, 24, 15, 30);
        assert_eq!(panel.add_from_input_with_now("", now), Err(AddError::Empty));
        assert_eq!(
            panel.add_from_input_with_now("   ", now),
            Err(AddError::Empty)
        );
        assert_eq!(
            panel.add_from_input_with_now("hola", now),
            Err(AddError::NotUnderstood)
        );
        assert_eq!(
            panel.add_from_input_with_now("Comprar pan 2", now),
            Err(AddError::NotUnderstood)
        );
        assert_eq!(
            panel.add_from_input_with_now("31/02 10:00", now),
            Err(AddError::NotUnderstood)
        );
        assert_eq!(AddError::Empty.message_key(), "calendar.empty_input");
        assert_eq!(
            AddError::NotUnderstood.message_key(),
            "calendar.parse_error"
        );
        assert_eq!(
            AddError::Save("x".into()).message_key(),
            "calendar.save_error"
        );
        assert!(panel.store().is_empty());
    }

    #[test]
    fn alta_navega_al_mes_del_evento() {
        let (mut panel, _dir) = panel("alta-mes");
        panel.select_day(date(2026, 12, 24));
        let now = dt(2026, 12, 24, 15, 30);
        let event = panel
            .add_from_input_with_now("Entrega 15/03/2027 09:00", now)
            .unwrap();
        assert_eq!(event.start, ms(dt(2027, 3, 15, 9, 0)));
        assert_eq!(panel.selected_day(), date(2027, 3, 15));
        assert_eq!(panel.view_month(), (2027, 3));
    }

    #[test]
    fn alta_con_guardado_fallido_devuelve_error() {
        let dir = TempDir::new("alta-fallo");
        // El archivo es un directorio: la carga falla y guardar también.
        let path = dir.file("calendar.json");
        fs::create_dir(&path).unwrap();
        let mut panel = CalendarPanel::new(CalendarStore::open(&path));
        assert!(matches!(
            panel.add_from_input_with_now("Cita mañana 17:00", dt(2026, 12, 24, 15, 30)),
            Err(AddError::Save(_))
        ));
        assert!(panel.store().is_empty());
    }

    #[test]
    fn teclado_en_caja_rapida_crea_y_limpia() {
        let (mut panel, _dir) = panel("teclado-rapida");
        assert!(panel.focus_quick());
        assert!(!panel.focus_quick());
        assert!(panel.paste("Cita mañana 17:00"));
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(panel.store().len(), 1);
        let event = panel.store().list()[0].clone();
        assert_eq!(event.title, "Cita");
        assert!(!event.all_day);
        assert_eq!(panel.selected_day(), ms_to_local(event.start).date());
        assert!(panel.quick.edit.is_empty());
        assert_eq!(panel.quick_error, None);
        assert_eq!(panel.copy(), None);

        // Texto no entendido: error suave, se conserva el texto y no se crea nada.
        assert!(panel.paste("hola"));
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(panel.store().len(), 1);
        assert_eq!(panel.quick_error, Some("calendar.parse_error"));
        assert_eq!(panel.quick.edit.text(), "hola");
        // Editar limpia el error; Escape quita el foco.
        assert!(panel.key(VK_BACK, false, false));
        assert_eq!(panel.quick_error, None);
        assert!(panel.key(VK_ESCAPE, false, false));
        assert_eq!(panel.focus, None);
        assert!(!panel.char_input('x'));
    }

    #[test]
    fn teclas_sin_foco_navegan_por_dias_y_meses() {
        let (mut panel, _dir) = panel("teclado-idle");
        panel.select_day(date(2026, 12, 24));
        assert!(panel.key(VK_RIGHT, false, false));
        assert_eq!(panel.selected_day(), date(2026, 12, 25));
        assert!(panel.key(VK_DOWN, false, false));
        assert_eq!(panel.selected_day(), date(2027, 1, 1));
        assert_eq!(panel.view_month(), (2027, 1));
        assert!(panel.key(VK_LEFT, false, false));
        assert!(panel.key(VK_UP, false, false));
        assert_eq!(panel.selected_day(), date(2026, 12, 24));
        assert!(panel.key(VK_NEXT, false, false));
        assert_eq!(panel.view_month(), (2027, 1));
        assert_eq!(panel.selected_day(), date(2027, 1, 24));
        assert!(panel.key(VK_PRIOR, false, false));
        assert_eq!(panel.view_month(), (2026, 12));
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus, Some(Focus::Quick));
        // Con foco en un campo, las flechas no cambian el día.
        assert!(!panel.key(VK_RIGHT, false, false));
        assert_eq!(panel.selected_day(), date(2026, 12, 24));
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus, None);
        // Home vuelve a hoy.
        panel.select_day(date(2020, 1, 1));
        assert!(panel.key(VK_HOME, false, false));
        assert_eq!(panel.selected_day(), Local::now().date_naive());
    }

    #[test]
    fn editar_evento_y_guardar() {
        let (mut panel, _dir) = panel("editar");
        let original = panel
            .store
            .add({
                let mut event = CalendarEvent::new(
                    "Viejo",
                    ms(dt(2026, 12, 24, 10, 0)),
                    ms(dt(2026, 12, 24, 11, 0)),
                );
                event.rrule = Some("FREQ=WEEKLY;COUNT=3".into());
                event
            })
            .unwrap();
        assert!(!panel.edit_event("no-existe"));
        assert!(panel.editing().is_none());
        assert!(panel.edit_event(&original.id));
        assert_eq!(panel.editing(), Some(original.id.as_str()));
        assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));

        panel.set_edit_field(EditField::Title, "Nuevo título");
        panel.set_edit_field(EditField::Start, "2026-12-24 09:30");
        panel.set_edit_field(EditField::End, "2026-12-24 10:45");
        panel.set_edit_field(EditField::Location, "Sala 1");
        panel.set_edit_field(EditField::Description, "Traer notas");
        panel.set_edit_field(EditField::Reminder, "15");
        assert!(panel.save_edit());
        assert_eq!(panel.editing(), None);
        assert_eq!(panel.focus, None);

        let saved = panel.store().get(&original.id).unwrap();
        assert_eq!(saved.title, "Nuevo título");
        assert_eq!(saved.location, "Sala 1");
        assert_eq!(saved.description, "Traer notas");
        assert_eq!(saved.start, ms(dt(2026, 12, 24, 9, 30)));
        assert_eq!(saved.end, ms(dt(2026, 12, 24, 10, 45)));
        assert_eq!(saved.reminder_minutes_before, Some(15));
        assert!(!saved.all_day);
        // La recurrencia y el origen se conservan.
        assert_eq!(saved.rrule, original.rrule);
        assert_eq!(saved.source, original.source);
        assert_eq!(panel.store().len(), 1);

        // Recordatorio vacío lo quita.
        assert!(panel.edit_event(&original.id));
        panel.set_edit_field(EditField::Reminder, "");
        assert!(panel.save_edit());
        assert_eq!(
            panel
                .store()
                .get(&original.id)
                .unwrap()
                .reminder_minutes_before,
            None
        );
    }

    #[test]
    fn editar_todo_el_dia_normaliza_a_medianoche() {
        let (mut panel, _dir) = panel("editar-dia");
        let event = panel
            .store
            .add(CalendarEvent::new(
                "Cita",
                ms(dt(2026, 12, 24, 10, 0)),
                ms(dt(2026, 12, 24, 11, 0)),
            ))
            .unwrap();
        assert!(panel.edit_event(&event.id));
        assert!(!panel.edit.as_ref().unwrap().all_day);
        panel.toggle_edit_all_day();
        assert!(panel.edit.as_ref().unwrap().all_day);
        // Mismo día: un día completo.
        panel.set_edit_field(EditField::Start, "2026-12-24 09:30");
        panel.set_edit_field(EditField::End, "2026-12-24 12:00");
        assert!(panel.save_edit());
        let saved = panel.store().get(&event.id).unwrap().clone();
        assert!(saved.all_day);
        assert_eq!(saved.start, ms(dt(2026, 12, 24, 0, 0)));
        assert_eq!(saved.end, ms(dt(2026, 12, 25, 0, 0)));

        // Varios días: el fin exclusivo cae a medianoche de la fecha de fin.
        assert!(panel.edit_event(&event.id));
        panel.set_edit_field(EditField::Start, "2026-12-24 08:00");
        panel.set_edit_field(EditField::End, "2026-12-26 08:00");
        assert!(panel.save_edit());
        let saved = panel.store().get(&event.id).unwrap().clone();
        assert_eq!(saved.start, ms(dt(2026, 12, 24, 0, 0)));
        assert_eq!(saved.end, ms(dt(2026, 12, 26, 0, 0)));

        // Volver a desactivarlo conserva las horas escritas.
        assert!(panel.edit_event(&event.id));
        panel.toggle_edit_all_day();
        panel.set_edit_field(EditField::Start, "2026-12-24 09:00");
        panel.set_edit_field(EditField::End, "2026-12-24 10:00");
        assert!(panel.save_edit());
        let saved = panel.store().get(&event.id).unwrap().clone();
        assert!(!saved.all_day);
        assert_eq!(saved.start, ms(dt(2026, 12, 24, 9, 0)));
        assert_eq!(saved.end, ms(dt(2026, 12, 24, 10, 0)));
    }

    #[test]
    fn editor_valida_campos_y_no_guarda_si_falla() {
        let (mut panel, _dir) = panel("editar-validacion");
        let event = panel
            .store
            .add(CalendarEvent::new(
                "Original",
                ms(dt(2026, 12, 24, 10, 0)),
                ms(dt(2026, 12, 24, 11, 0)),
            ))
            .unwrap();
        assert!(panel.edit_event(&event.id));

        panel.set_edit_field(EditField::Title, "   ");
        assert!(!panel.save_edit());
        assert_eq!(panel.editing(), Some(event.id.as_str()));
        assert_eq!(
            panel.edit.as_ref().unwrap().error.as_deref(),
            Some(i18n::t("calendar.error.title").as_str())
        );

        panel.set_edit_field(EditField::Title, "Válido");
        panel.set_edit_field(EditField::Start, "24/12/2026 10:00");
        assert!(!panel.save_edit());
        assert_eq!(
            panel.edit.as_ref().unwrap().error.as_deref(),
            Some(i18n::t("calendar.error.datetime").as_str())
        );

        panel.set_edit_field(EditField::Start, "2026-12-24 10:00");
        panel.set_edit_field(EditField::End, "2026-12-24 09:00");
        assert!(!panel.save_edit());
        assert_eq!(
            panel.edit.as_ref().unwrap().error.as_deref(),
            Some(i18n::t("calendar.error.range").as_str())
        );

        panel.set_edit_field(EditField::End, "2026-12-24 11:00");
        panel.set_edit_field(EditField::Reminder, "-5");
        assert!(!panel.save_edit());
        assert_eq!(
            panel.edit.as_ref().unwrap().error.as_deref(),
            Some(i18n::t("calendar.error.reminder").as_str())
        );

        // El almacén sigue intacto tras los intentos fallidos.
        let stored = panel.store().get(&event.id).unwrap();
        assert_eq!(stored.title, "Original");
        assert_eq!(stored.start, ms(dt(2026, 12, 24, 10, 0)));

        // Corregir y guardar limpia el error.
        panel.set_edit_field(EditField::Reminder, "0");
        assert!(panel.save_edit());
        let stored = panel.store().get(&event.id).unwrap();
        assert_eq!(stored.title, "Válido");
        assert_eq!(stored.reminder_minutes_before, Some(0));
    }

    #[test]
    fn eliminar_desde_edicion_pide_dos_clics() {
        let (mut panel, _dir) = panel("eliminar-edicion");
        let event = panel
            .store
            .add(CalendarEvent::new(
                "Borrar",
                ms(dt(2026, 12, 24, 10, 0)),
                ms(dt(2026, 12, 24, 11, 0)),
            ))
            .unwrap();
        assert!(!panel.request_delete_edit());
        assert!(panel.edit_event(&event.id));
        assert!(!panel.request_delete_edit());
        assert_eq!(panel.store().len(), 1);
        assert!(panel.edit.as_ref().unwrap().confirm_delete);
        assert_eq!(panel.editing(), Some(event.id.as_str()));

        // Editar un campo invalida la confirmación pendiente.
        panel.set_edit_field(EditField::Title, "Borrar ya");
        assert!(!panel.edit.as_ref().unwrap().confirm_delete);
        assert!(!panel.request_delete_edit());
        assert_eq!(panel.store().len(), 1);

        assert!(panel.request_delete_edit());
        assert_eq!(panel.store().len(), 0);
        assert_eq!(panel.editing(), None);
        assert_eq!(panel.focus, None);
    }

    #[test]
    fn edicion_teclado_tab_y_atajos() {
        let (mut panel, _dir) = panel("editar-teclado");
        let event = panel
            .store
            .add(CalendarEvent::new(
                "Hola",
                ms(dt(2026, 12, 24, 10, 0)),
                ms(dt(2026, 12, 24, 11, 0)),
            ))
            .unwrap();
        assert!(panel.edit_event(&event.id));
        assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
        assert!(panel.char_input('!'));
        assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Hola!");
        assert!(panel.key(VK_LEFT, false, false));
        assert!(panel.char_input(' '));
        assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Hola !");

        // Ctrl+A + copiar + pegar sobre la selección.
        assert!(panel.key(VK_A, true, false));
        assert_eq!(panel.copy().as_deref(), Some("Hola !"));
        assert!(panel.paste("Cita"));
        assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cita");
        // Deshacer y rehacer.
        assert!(panel.key(VK_Z, true, false));
        assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Hola !");
        assert!(panel.key(VK_Z, true, true));
        assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cita");
        // Sin nada que rehacer, Ctrl+Y no cambia el texto.
        assert!(!panel.key(VK_Y, true, false));
        assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cita");

        // Tab recorre los campos y Mayús+Tab vuelve atrás.
        assert!(panel.key(VK_TAB, false, false));
        assert_eq!(panel.focus, Some(Focus::Edit(EditField::Start)));
        assert!(panel.key(VK_TAB, false, true));
        assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
        assert!(panel.key(VK_TAB, false, true));
        assert_eq!(panel.focus, Some(Focus::Edit(EditField::Description)));

        // Enter guarda.
        assert!(panel.key(VK_RETURN, false, false));
        assert_eq!(panel.editing(), None);
        assert_eq!(panel.store().get(&event.id).unwrap().title, "Cita");

        // Escape descarta los cambios.
        assert!(panel.edit_event(&event.id));
        assert!(panel.char_input('x'));
        assert!(panel.key(VK_ESCAPE, false, false));
        assert_eq!(panel.editing(), None);
        assert_eq!(panel.store().get(&event.id).unwrap().title, "Cita");
    }

    #[test]
    fn ocurrencias_del_dia_incluyen_recurrentes() {
        let (mut panel, _dir) = panel("ocurrencias");
        let weekly = panel
            .store
            .add({
                let mut event = CalendarEvent::new(
                    "Semanal",
                    ms(dt(2026, 3, 2, 8, 0)),
                    ms(dt(2026, 3, 2, 9, 0)),
                );
                event.rrule = Some("FREQ=WEEKLY;COUNT=3".into());
                event
            })
            .unwrap();
        let start = ms(dt(2026, 12, 24, 0, 0));
        let mut trip = CalendarEvent::new("Viaje", start, ms(dt(2026, 12, 26, 0, 0)));
        trip.all_day = true;
        let trip = panel.store.add(trip).unwrap();

        // Lunes 9 de marzo: segunda ocurrencia semanal.
        let monday = panel.occurrences_on_day(date(2026, 3, 9));
        assert_eq!(monday.len(), 1);
        assert_eq!(monday[0].event_id, weekly.id);
        assert_eq!(monday[0].start, ms(dt(2026, 3, 9, 8, 0)));
        assert!(panel.occurrences_on_day(date(2026, 3, 10)).is_empty());

        // El viaje de todo el día toca 24 y 25, pero no 26 (fin exclusivo).
        let day24 = panel.occurrences_on_day(date(2026, 12, 24));
        assert_eq!(day24.len(), 1);
        assert_eq!(day24[0].event_id, trip.id);
        assert!(day24[0].all_day);
        assert_eq!(panel.occurrences_on_day(date(2026, 12, 25)).len(), 1);
        assert!(panel.occurrences_on_day(date(2026, 12, 26)).is_empty());
    }

    #[test]
    fn resumen_para_copiar() {
        let (mut panel, _dir) = panel("resumen");
        let timed = CalendarEvent::new(
            "Cita",
            ms(dt(2026, 12, 24, 17, 0)),
            ms(dt(2026, 12, 24, 18, 0)),
        );
        let mut all_day = CalendarEvent::new(
            "Festivo",
            ms(dt(2026, 12, 25, 0, 0)),
            ms(dt(2026, 12, 26, 0, 0)),
        );
        all_day.all_day = true;
        panel.store.add(timed.clone()).unwrap();
        panel.store.add(all_day.clone()).unwrap();
        let timed_occ = Occurrence {
            event_id: timed.id.clone(),
            start: timed.start,
            end: timed.end,
            all_day: false,
        };
        assert_eq!(panel.event_summary(&timed_occ), "2026-12-24 17:00 - Cita");
        let all_day_occ = Occurrence {
            event_id: all_day.id.clone(),
            start: all_day.start,
            end: all_day.end,
            all_day: true,
        };
        assert_eq!(
            panel.event_summary(&all_day_occ),
            format!("2026-12-25 {} - Festivo", i18n::t("calendar.all_day"))
        );
    }

    #[test]
    fn is_typing_y_editor_cabe_en_la_isla() {
        let (mut panel, _dir) = panel("typing");
        // Sin foco no hay campo de texto activo.
        assert!(!panel.is_typing());
        assert!(panel.focus_quick());
        assert!(panel.is_typing());
        assert!(panel.key(VK_ESCAPE, false, false));
        assert!(!panel.is_typing());

        // La tarjeta de edicion compacta cabe en el area de la isla (676x318).
        for has_error in [false, true] {
            let metrics = EditMetrics::for_height(true, 318.0, has_error);
            assert!(metrics.card_height(has_error) <= 318.0 - 8.0);
        }
        // En ventana se conservan las medidas originales.
        assert_eq!(EditMetrics::full().card_height(false), 377.0);
        assert_eq!(EditMetrics::full().card_height(true), 395.0);

        // Abrir la edicion enfoca un campo de texto; Escape cierra y suelta el foco.
        let event = panel
            .store
            .add(CalendarEvent::new(
                "Cita",
                ms(dt(2026, 12, 24, 10, 0)),
                ms(dt(2026, 12, 24, 11, 0)),
            ))
            .unwrap();
        assert!(panel.edit_event(&event.id));
        assert!(panel.is_typing());
        assert!(panel.key(VK_ESCAPE, false, false));
        assert!(!panel.is_typing());
    }
}
