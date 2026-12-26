//! Panel de Calendar: vista mensual con rejilla y panel del día, alta rápida en lenguaje
//! natural y edición de eventos en una tarjeta modal.
//!
//! Integración con la app:
//! - `draw` limpia con `theme.window`, pinta en `size` y guarda las regiones de la última
//!   vista; conviene redibujar después de cada evento de entrada. `draw_embedded` pinta solo
//!   el contenido (sin fondo ni cabecera) para la isla.
//! - `click` usa esas regiones: la última registrada que contiene el punto gana.
//! - `mouse_move(x, y) -> bool` actualiza el hover (celdas, botones y filas) y devuelve
//!   verdadero si cambió; la app debe reenviarlo y repintar cuando devuelva verdadero.
//!   `clear_hover()` lo quita al salir el puntero de la isla (devuelve si había algo).
//! - `key` recibe códigos virtuales Win32 (`VK_*`); `char_input`, caracteres imprimibles;
//!   `paste` y `copy` actúan sobre el campo enfocado; `wheel` desplaza la lista del día.
//! - Teclado sin foco en campos: flechas mueven día/semana, RePág/AvPág cambian de mes,
//!   Inicio vuelve a hoy, Tab enfoca el alta rápida, Intro abre el primer evento del día
//!   (o enfoca el alta si no hay) y Ctrl+Arriba/Abajo (y Ctrl+RePág/AvPág) desplazan la
//!   lista del día. Escape nunca se consume sin edición abierta: la app colapsa la isla.
//!   Con la edición abierta, Escape la cierra y devuelve `true`.
//!
//! Regiones (prefijo `calendar.`):
//! - `calendar.prev`, `calendar.next`, `calendar.today`: navegación del mes.
//! - `calendar.new`: botón «Nuevo evento» de la cabecera (enfoca el alta con el día puesto).
//! - `calendar.day` (`extra` = índice en la cuadrícula visible, `0..42`): selecciona el día.
//! - `calendar.day.add`, `calendar.day.empty_add`: añaden un evento en el día seleccionado
//!   (también enfocan el alta con la fecha ya puesta).
//! - `calendar.event` (`extra` = índice en la lista del día): abre la edición del evento.
//! - `calendar.event.copy` (`extra` = índice): devuelve `PanelAction::Copy` con el resumen.
//! - `calendar.event.remove` (`extra` = índice): elimina el evento base sin confirmación.
//! - `calendar.quick`: enfoca la caja de alta rápida; `calendar.quick.add`: crea el evento.
//! - Edición: `calendar.edit.card` (fondo de la tarjeta, consume el clic),
//!   `calendar.edit.close`, `calendar.edit.field` (`extra` = `EditField`),
//!   `calendar.edit.allday`, `calendar.edit.repeat` (cicla la repetición),
//!   `calendar.edit.open` (devuelve `PanelAction::Open` con la ubicación no vacía),
//!   `calendar.edit.delete` (dos clics para confirmar) y `calendar.edit.save`.
//!   Un clic fuera de la tarjeta o Escape cierra la edición.
//!
//! Reglas decididas:
//! - Alta rápida: se prueba `natural::parse` con el texto completo y, si no lo entiende, con
//!   el sufijo más largo posible (quitando las mínimas palabras iniciales); ese prefijo es el
//!   título, o el texto entero si no queda prefijo. Si ningún sufijo se entiende, error suave
//!   y no se crea nada. Si la hora resuelta es medianoche (00:00) el evento es de todo el día
//!   (un día local); en cualquier otro caso dura una hora. Tras crear, se selecciona el día
//!   del evento y la vista salta a su mes.
//! - Al abrir el alta desde un día (botón «+ Nuevo evento», «+ Añadir» o el estado vacío) se
//!   rellena un texto válido («Nuevo evento 26/12/2026 10:00») con el título seleccionado
//!   para escribir encima sin perder la fecha; si el usuario ya escribió algo, se respeta.
//! - Edición: se aplica al pulsar Guardar o Enter (no hay autoguardado). «Todo el día»
//!   normaliza inicio y fin a medianoche local, con fin exclusivo y un día como mínimo. El
//!   editor siempre actúa sobre el evento base, aunque se abra desde una ocurrencia
//!   recurrente. Eliminar exige dos clics seguidos en el mismo botón. La repetición se
//!   muestra en legible y se cicla (diaria, semanal, mensual, anual, ninguna) conservando
//!   el resto de la regla (COUNT, UNTIL, etc.).
//! - El botón «×» de la lista y el de la tarjeta de edición eliminan el evento base completo.

use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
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
const NEW_EVENT: &str = "calendar.new";
const DAY_ADD: &str = "calendar.day.add";
const EMPTY_ADD: &str = "calendar.day.empty_add";
const QUICK: &str = "calendar.quick";
const QUICK_ADD: &str = "calendar.quick.add";
const EVENT: &str = "calendar.event";
const EVENT_COPY: &str = "calendar.event.copy";
const EVENT_REMOVE: &str = "calendar.event.remove";
const EDIT_CARD: &str = "calendar.edit.card";
const EDIT_CLOSE: &str = "calendar.edit.close";
const EDIT_FIELD: &str = "calendar.edit.field";
const EDIT_ALLDAY: &str = "calendar.edit.allday";
const EDIT_REPEAT: &str = "calendar.edit.repeat";
const EDIT_OPEN: &str = "calendar.edit.open";
const EDIT_DELETE: &str = "calendar.edit.delete";
const EDIT_SAVE: &str = "calendar.edit.save";

const GLYPH_CALENDAR: &str = "\u{E787}";
const GLYPH_PREV: &str = "\u{E76B}";
const GLYPH_NEXT: &str = "\u{E76C}";
const GLYPH_COPY: &str = "\u{E8C8}";
const GLYPH_OPEN: &str = "\u{E8A7}";
const GLYPH_ADD: &str = "\u{E710}";
const GLYPH_BELL: &str = "\u{E7ED}";
const GLYPH_REPEAT: &str = "\u{E8EE}";

const HEADER_H: f32 = 76.0;
const MARGIN_X: f32 = 24.0;
const MARGIN_BOTTOM: f32 = 14.0;
const GAP: f32 = 20.0;
const WIDE_MIN: f32 = 650.0;
const WIDE_LEFT_FRACTION: f32 = 0.56;

const ROW_H: f32 = 50.0;
const EMBED_ROW_H: f32 = 46.0;
const LIST_HEAD_H: f32 = 38.0;
const EMBED_LIST_HEAD_H: f32 = 32.0;

const EDIT_PAD: f32 = 14.0;
const EDIT_HEAD: f32 = 28.0;
const EDIT_GAP: f32 = 7.0;
const EDIT_LABEL: f32 = 16.0;
const EDIT_FIELD_H: f32 = 32.0;
const EDIT_BTN_H: f32 = 34.0;
const EDIT_ERROR_H: f32 = 18.0;

/// Alto de una fila de evento en la rejilla y separación entre filas.
const CHIP_H: f32 = 13.5;
const CHIP_GAP: f32 = 1.0;

/// Paleta pastel estable para eventos sin color propio (índice por hash del id).
const EVENT_PALETTE: [Rgba; 8] = [
    Rgba(0x93, 0xC5, 0xFD, 255),
    Rgba(0x86, 0xEF, 0xAC, 255),
    Rgba(0xFD, 0xE6, 0x8A, 255),
    Rgba(0xC4, 0xB5, 0xFD, 255),
    Rgba(0xF9, 0xA8, 0xD4, 255),
    Rgba(0x7D, 0xD3, 0xFC, 255),
    Rgba(0xFD, 0xA4, 0xAF, 255),
    Rgba(0xA7, 0xF3, 0xD0, 255),
];

const WEEKDAY_LONG_FALLBACK: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];

/// Elemento bajo el puntero: identificador de región y `extra`.
type Hover = (&'static str, u64);

/// Color opaco que aproxima `glass_strong` sobre el fondo de la ventana. Los campos y la
/// tarjeta de edición dibujan su borde bajo el relleno, así que el relleno debe taparlo.
fn glass_fill(theme: &Theme) -> Rgba {
    blend_over(theme.window, theme.glass_strong)
}

/// Color opaco que aproxima `glass` sobre la superficie de la isla (fondo de tarjetas).
fn island_card_fill(theme: &Theme) -> Rgba {
    blend_over(theme.surface, theme.glass)
}

fn blend_over(base: Rgba, top: Rgba) -> Rgba {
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

/// Solo en pruebas: permite simular textos ya integrados en los locales.
#[cfg(test)]
mod test_text {
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static OVERRIDES: RefCell<HashMap<&'static str, String>> = RefCell::new(HashMap::new());
    }

    pub fn set(key: &'static str, value: &str) {
        OVERRIDES.with(|map| {
            map.borrow_mut().insert(key, value.to_string());
        });
    }

    pub fn clear() {
        OVERRIDES.with(|map| map.borrow_mut().clear());
    }

    pub fn get(key: &str) -> Option<String> {
        OVERRIDES.with(|map| map.borrow().get(key).cloned())
    }
}

/// Traduce con respaldo: si la clave aún no está en los locales devuelve `fallback`.
fn tr(key: &str, fallback: &str) -> String {
    #[cfg(test)]
    if let Some(value) = test_text::get(key) {
        return value;
    }
    let value = i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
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
    rrule: Option<String>,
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
            rrule: event.rrule.clone(),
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

/// Evento resumido para las celdas de la rejilla (título y tinta ya calculada).
#[derive(Clone, Debug)]
struct CellChip {
    title: String,
    ink: Rgba,
}

/// Rectángulos calculados de la vista; `wide` reparte mes y día en dos columnas.
#[derive(Clone, Copy, Debug)]
struct Layout {
    wide: bool,
    left_header: Rect,
    right_header: Rect,
    grid: Rect,
    day_card: Rect,
    quick: Rect,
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
    /// Texto pre-rellenado por `start_quick_for_day` mientras el usuario no lo edite.
    quick_prefill: Option<String>,
    list: ListState,
    list_view_h: f32,
    list_row_h: f32,
    edit: Option<EditState>,
    focus: Option<Focus>,
    grid: Vec<GridDay>,
    day_items: Vec<Occurrence>,
    regions: Vec<Region>,
    hover: Option<Hover>,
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
            quick_prefill: None,
            list: ListState::new(),
            list_view_h: 0.0,
            list_row_h: ROW_H,
            edit: None,
            focus: None,
            grid: Vec::new(),
            day_items: Vec::new(),
            regions: Vec::new(),
            hover: None,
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

    /// Región actualmente bajo el puntero, si la hay (para pruebas y depuración).
    pub fn hovered(&self) -> Option<(&'static str, u64)> {
        self.hover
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

    /// Enfoca el alta rápida con `date` ya puesta como fecha del evento (hora local actual).
    /// Devuelve si cambió el foco o el texto. Si la edición está abierta, no hace nada.
    pub fn start_quick_for_day(&mut self, date: NaiveDate) -> bool {
        self.start_quick_for_day_with_now(date, Local::now().naive_local())
    }

    /// Igual que [`Self::start_quick_for_day`] con un instante de referencia explícito.
    /// Si la caja está vacía o solo tiene el pre-relleno anterior, escribe
    /// «Nuevo evento DD/MM/AAAA HH:00» con el título seleccionado para escribir encima;
    /// si el usuario ya escribió otra cosa, solo enfoca la caja sin pisarla.
    pub fn start_quick_for_day_with_now(&mut self, date: NaiveDate, now: NaiveDateTime) -> bool {
        if self.edit.is_some() {
            return false;
        }
        let current = self.quick.edit.text().to_string();
        let untouched =
            current.is_empty() || self.quick_prefill.as_deref() == Some(current.as_str());
        if untouched {
            let title = tr("calendar.new_event", "Nuevo evento");
            let hour = if date == now.date() {
                (now.hour() + 1).min(23)
            } else {
                10
            };
            let text = format!(
                "{title} {:02}/{:02}/{:04} {hour:02}:00",
                date.day(),
                date.month(),
                date.year()
            );
            self.quick.edit.set_text(&text);
            // Selecciona solo el título: lo que se escriba lo reemplaza y conserva la fecha.
            self.quick.edit.key(Key::Home, false, false);
            for _ in title.chars() {
                self.quick.edit.key(Key::Right, false, true);
            }
            self.quick_prefill = Some(text);
            self.quick_error = None;
            self.focus = Some(Focus::Quick);
            return true;
        }
        if self.focus == Some(Focus::Quick) {
            false
        } else {
            self.focus = Some(Focus::Quick);
            true
        }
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
                self.quick_prefill = None;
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

    /// Pasa a la siguiente repetición del evento en edición (diaria, semanal, mensual,
    /// anual y ninguna) conservando COUNT, UNTIL y demás partes de la regla.
    pub fn cycle_edit_repeat(&mut self) {
        if let Some(edit) = self.edit.as_mut() {
            edit.rrule = next_rrule(edit.rrule.as_deref());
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

    /// Verdadero si hay un campo de texto enfocado (caja rápida o edición abierta).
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

    /// Actualiza el elemento bajo el puntero con las regiones de la última vista dibujada.
    /// Devuelve verdadero si el hover cambió (la app debe repintar). Con la edición abierta
    /// solo cuentan los controles de la tarjeta.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hit = self
            .regions
            .iter()
            .rev()
            .find(|region| region.rect.contains(x, y))
            .map(|region| (region.id, region.extra));
        let next = hit.filter(|(id, _)| {
            interactive(id) && (self.edit.is_none() || id.starts_with("calendar.edit."))
        });
        if next == self.hover {
            false
        } else {
            self.hover = next;
            true
        }
    }

    /// Quita el hover actual (al salir el puntero de la isla). Devuelve si había algo resaltado.
    pub fn clear_hover(&mut self) -> bool {
        self.hover.take().is_some()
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

        let view_year = self.view_year;
        let view_month = self.view_month;
        if !embedded {
            draw_header(painter, theme, width)?;
        }
        let body_top = if embedded { 0.0 } else { HEADER_H };
        let body_bottom = if embedded {
            height
        } else {
            (height - MARGIN_BOTTOM).max(body_top + 1.0)
        };
        let layout = compute_layout(embedded, width, body_top, body_bottom);
        let hover = self.hover;

        let grid = month_grid(view_year, view_month);
        let first = grid.first().map(|day| day.date);
        let last = grid.last().map(|day| day.date);
        let (Some(first), Some(last)) = (first, last) else {
            self.grid.clear();
            self.day_items.clear();
            return Ok(());
        };

        let events: Vec<CalendarEvent> = self.store.list().into_iter().cloned().collect();
        let range_start = local_midnight_ms(first);
        let range_end = local_midnight_ms(last.succ_opt().unwrap_or(last));
        let occurrences = expand_range(&events, range_start, range_end);
        let mut cells: Vec<Vec<CellChip>> = vec![Vec::new(); grid.len()];
        for occurrence in &occurrences {
            let Some(event) = events.iter().find(|event| event.id == occurrence.event_id) else {
                continue;
            };
            let ink = event_accent(event, theme.is_light);
            let (from, to) = occurrence_span(occurrence);
            for (index, day) in grid.iter().enumerate() {
                if day.in_month && day.date >= from && day.date <= to {
                    cells[index].push(CellChip {
                        title: event.title.clone(),
                        ink,
                    });
                }
            }
        }
        self.day_items = self.occurrences_on_day(self.selected_day);
        self.grid = grid;

        draw_top_row(
            painter,
            theme,
            &mut self.regions,
            &layout,
            embedded,
            hover,
            view_year,
            view_month,
        )?;
        draw_month_grid(
            painter,
            theme,
            &mut self.regions,
            &self.grid,
            &cells,
            self.selected_day,
            self.today,
            layout.grid,
            embedded,
            hover,
        )?;
        self.list_view_h = draw_day_panel(
            painter,
            theme,
            &mut self.regions,
            &mut self.list,
            &self.day_items,
            &events,
            self.selected_day,
            layout.day_card,
            embedded,
            hover,
        )?;
        draw_quick(
            painter,
            &field_theme,
            &mut self.regions,
            &mut self.quick,
            self.focus == Some(Focus::Quick),
            self.quick_error,
            layout.quick,
            embedded,
            hover,
        )?;
        self.draw_edit_layer(painter, theme, width, height, embedded)?;

        // Descarta un hover que ya no apunte a ninguna región válida de esta vista.
        let still_valid = self.hover.is_some_and(|(id, extra)| {
            interactive(id)
                && (self.edit.is_none() || id.starts_with("calendar.edit."))
                && self
                    .regions
                    .iter()
                    .any(|region| region.id == id && region.extra == extra)
        });
        if !still_valid {
            self.hover = None;
        }
        Ok(())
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
            NEW_EVENT | DAY_ADD | EMPTY_ADD => {
                let day = self.selected_day;
                self.start_quick_for_day(day);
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

    /// Aplica una tecla virtual Win32 al foco actual. Devuelve si la consumió o cambió algo.
    pub fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        // Edición abierta sin campo enfocado (p. ej. tras pulsar el fondo de la tarjeta).
        if self.edit.is_some() && !matches!(self.focus, Some(Focus::Edit(_))) {
            return match vk {
                VK_ESCAPE => {
                    self.close_edit();
                    true
                }
                VK_TAB => {
                    self.focus = Some(Focus::Edit(EditField::Title));
                    true
                }
                VK_RETURN => {
                    let _ = self.save_edit();
                    true
                }
                _ => false,
            };
        }
        match self.focus {
            Some(Focus::Quick) => self.key_quick(vk, ctrl, shift),
            Some(Focus::Edit(field)) => self.key_edit(field, vk, ctrl, shift),
            None => self.key_idle(vk, ctrl, shift),
        }
    }

    /// Inserta un carácter imprimible en el campo enfocado.
    pub fn char_input(&mut self, ch: char) -> bool {
        match self.focus {
            Some(Focus::Quick) => {
                let changed = self.quick.edit.insert_char(ch);
                if changed {
                    self.quick_error = None;
                    self.quick_prefill = None;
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
                    self.quick_prefill = None;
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
            self.hover,
        )
    }

    fn close_edit(&mut self) {
        self.edit = None;
        if matches!(self.focus, Some(Focus::Edit(_))) {
            self.focus = None;
        }
        if self
            .hover
            .is_some_and(|(id, _)| id.starts_with("calendar.edit."))
        {
            self.hover = None;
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
        next.rrule = edit.rrule.clone();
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
            EDIT_REPEAT => self.cycle_edit_repeat(),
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
            self.quick_prefill = None;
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

    fn key_idle(&mut self, vk: u32, ctrl: bool, _shift: bool) -> bool {
        if ctrl {
            return match vk {
                VK_DOWN => self.scroll_list(true),
                VK_UP => self.scroll_list(false),
                VK_NEXT => self.scroll_list_page(true),
                VK_PRIOR => self.scroll_list_page(false),
                _ => false,
            };
        }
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
            VK_RETURN => {
                if let Some(id) = self.day_items.first().map(|o| o.event_id.clone()) {
                    self.edit_event(&id);
                } else {
                    let day = self.selected_day;
                    self.start_quick_for_day(day);
                }
                true
            }
            _ => false,
        }
    }

    fn scroll_list(&mut self, down: bool) -> bool {
        if self.list_view_h <= 0.0 || self.day_items.is_empty() {
            return false;
        }
        let max = ListState::max_scroll(self.list_row_h, self.day_items.len(), self.list_view_h);
        if max <= 0.0 {
            return false;
        }
        let step = if down {
            self.list_row_h
        } else {
            -self.list_row_h
        };
        let before = self.list.scroll;
        self.list.scroll = (self.list.scroll + step).clamp(0.0, max);
        self.list.scroll != before
    }

    fn scroll_list_page(&mut self, down: bool) -> bool {
        if self.list_view_h <= 0.0 || self.day_items.is_empty() {
            return false;
        }
        let max = ListState::max_scroll(self.list_row_h, self.day_items.len(), self.list_view_h);
        if max <= 0.0 {
            return false;
        }
        let page = (self.list_view_h - self.list_row_h).max(self.list_row_h);
        let step = if down { page } else { -page };
        let before = self.list.scroll;
        self.list.scroll = (self.list.scroll + step).clamp(0.0, max);
        self.list.scroll != before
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

/// Color de acento legible para un evento: usa `event.color` si es un color válido
/// (`#RRGGBB`, `#RGB` o unos nombres básicos) o una variante pastel estable derivada del
/// id. En tema claro oscurece la tinta para mantener el contraste.
pub fn event_accent(event: &CalendarEvent, is_light: bool) -> Rgba {
    let base = event
        .color
        .as_deref()
        .and_then(parse_event_color)
        .unwrap_or_else(|| EVENT_PALETTE[(stable_hash(&event.id) as usize) % EVENT_PALETTE.len()]);
    if is_light {
        base.lerp(Rgba(24, 24, 34, 255), 0.52)
    } else {
        base
    }
}

fn stable_hash(text: &str) -> u32 {
    let mut hash = 2_166_136_261u32;
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_event_color(raw: &str) -> Option<Rgba> {
    let text = raw.trim();
    if let Some(hex) = text.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        let bytes = hex.as_bytes();
        return match bytes.len() {
            6 => Some(Rgba(
                (hex_nibble(bytes[0])? << 4) | hex_nibble(bytes[1])?,
                (hex_nibble(bytes[2])? << 4) | hex_nibble(bytes[3])?,
                (hex_nibble(bytes[4])? << 4) | hex_nibble(bytes[5])?,
                255,
            )),
            3 => {
                let r = hex_nibble(bytes[0])?;
                let g = hex_nibble(bytes[1])?;
                let b = hex_nibble(bytes[2])?;
                Some(Rgba(r * 17, g * 17, b * 17, 255))
            }
            _ => None,
        };
    }
    let color = match text.to_ascii_lowercase().as_str() {
        "red" => Rgba(0xFD, 0xA4, 0xAF, 255),
        "orange" => Rgba(0xFD, 0xBA, 0x74, 255),
        "yellow" | "gold" => Rgba(0xFD, 0xE6, 0x8A, 255),
        "green" => Rgba(0x86, 0xEF, 0xAC, 255),
        "teal" | "turquoise" => Rgba(0x5E, 0xEA, 0xD4, 255),
        "blue" => Rgba(0x93, 0xC5, 0xFD, 255),
        "purple" | "violet" => Rgba(0xC4, 0xB5, 0xFD, 255),
        "pink" => Rgba(0xF9, 0xA8, 0xD4, 255),
        "gray" | "grey" => Rgba(0x9C, 0xA3, 0xAF, 255),
        _ => return None,
    };
    Some(color)
}

/// Etiqueta legible de la repetición de una regla RRULE (sin jerga).
fn repeat_label(rrule: Option<&str>) -> String {
    match rrule.and_then(rrule_freq).as_deref() {
        Some("DAILY") => tr("calendar.repeat.daily", "Cada día"),
        Some("WEEKLY") => tr("calendar.repeat.weekly", "Cada semana"),
        Some("MONTHLY") => tr("calendar.repeat.monthly", "Cada mes"),
        Some("YEARLY") => tr("calendar.repeat.yearly", "Cada año"),
        Some(_) => tr("calendar.repeat.other", "Se repite"),
        None => tr("calendar.repeat.none", "No se repite"),
    }
}

fn rrule_freq(rrule: &str) -> Option<String> {
    for part in rrule.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("FREQ") {
            let value = value.trim().to_ascii_uppercase();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

/// Siguiente regla al ciclar la repetición: ninguna, diaria, semanal, mensual, anual y
/// vuelta a ninguna. Conserva el resto de partes de la regla (COUNT, UNTIL, BYDAY...).
fn next_rrule(current: Option<&str>) -> Option<String> {
    let freq = current.and_then(rrule_freq);
    let next = match freq.as_deref() {
        None => Some("DAILY"),
        Some("DAILY") => Some("WEEKLY"),
        Some("WEEKLY") => Some("MONTHLY"),
        Some("MONTHLY") => Some("YEARLY"),
        Some("YEARLY") => None,
        Some(_) => Some("DAILY"),
    };
    let next_freq = next?;
    match current {
        Some(rule) if !rule.trim().is_empty() => {
            let mut parts: Vec<String> = Vec::new();
            let mut replaced = false;
            for part in rule.split(';') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if let Some((key, _)) = part.split_once('=')
                    && key.trim().eq_ignore_ascii_case("FREQ")
                {
                    parts.push(format!("FREQ={next_freq}"));
                    replaced = true;
                    continue;
                }
                parts.push(part.to_string());
            }
            if !replaced {
                parts.insert(0, format!("FREQ={next_freq}"));
            }
            Some(parts.join(";"))
        }
        _ => Some(format!("FREQ={next_freq}")),
    }
}

/// Texto corto del aviso: «Al empezar», «10 min antes» o «1 h antes».
fn reminder_label(minutes: u32) -> String {
    if minutes == 0 {
        tr("calendar.reminder_at_start", "Al empezar")
    } else if minutes.is_multiple_of(60) {
        tr("calendar.reminder_hours_before", "{n} h antes")
            .replace("{n}", &(minutes / 60).to_string())
    } else {
        tr("calendar.reminder_minutes_before", "{n} min antes").replace("{n}", &minutes.to_string())
    }
}

/// Recorta `text` con puntos suspensivos para que quepa en `max_w` DIP.
fn ellipsize(painter: &Painter<'_>, text: &str, size: f32, weight: u16, max_w: f32) -> String {
    if text.is_empty() || max_w <= 0.0 {
        return String::new();
    }
    if painter.measure_text(text, size, weight) <= max_w {
        return text.to_string();
    }
    if painter.measure_text("…", size, weight) > max_w {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut low, mut high) = (0usize, chars.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if painter.measure_text(&candidate, size, weight) <= max_w {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut fitted: String = chars[..low].iter().collect();
    fitted.push('…');
    fitted
}

/// Regiones que aceptan hover.
fn interactive(id: &str) -> bool {
    matches!(
        id,
        DAY | PREV
            | NEXT
            | TODAY
            | NEW_EVENT
            | DAY_ADD
            | EMPTY_ADD
            | QUICK_ADD
            | EVENT
            | EVENT_COPY
            | EVENT_REMOVE
            | EDIT_CLOSE
            | EDIT_ALLDAY
            | EDIT_REPEAT
            | EDIT_OPEN
            | EDIT_DELETE
            | EDIT_SAVE
    )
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

fn compute_layout(embedded: bool, width: f32, body_top: f32, body_bottom: f32) -> Layout {
    let pad_x = if embedded { 4.0 } else { MARGIN_X };
    let top = body_top + 2.0;
    let bottom = (body_bottom - 2.0).max(top + 1.0);
    let avail_w = (width - pad_x * 2.0).max(0.0);
    let avail_h = (bottom - top).max(0.0);
    let header_h = if embedded { 24.0 } else { 28.0 };
    let hgap = if embedded { 4.0 } else { 6.0 };
    let quick_h = if embedded { 46.0 } else { 58.0 };
    if width >= WIDE_MIN && avail_w > 0.0 {
        let gap = if embedded { 14.0 } else { GAP };
        let left_w = ((avail_w - gap) * WIDE_LEFT_FRACTION).floor().max(0.0);
        let right_w = (avail_w - gap - left_w).max(0.0);
        let right_x = pad_x + left_w + gap;
        let left_header = Rect::new(pad_x, top, left_w, header_h);
        let right_header = Rect::new(right_x, top, right_w, header_h);
        let grid = Rect::new(
            pad_x,
            top + header_h + hgap,
            left_w,
            (avail_h - header_h - hgap).max(0.0),
        );
        let quick = Rect::new(
            right_x,
            (bottom - quick_h).max(top + header_h + hgap),
            right_w,
            quick_h,
        );
        let card_top = top + header_h + hgap;
        let card_bottom = (quick.y - if embedded { 5.0 } else { 8.0 }).max(card_top);
        let day_card = Rect::new(
            right_x,
            card_top,
            right_w,
            (card_bottom - card_top).max(0.0),
        );
        Layout {
            wide: true,
            left_header,
            right_header,
            grid,
            day_card,
            quick,
        }
    } else {
        let header = Rect::new(pad_x, top, avail_w, header_h);
        let quick = Rect::new(
            pad_x,
            (bottom - quick_h).max(top + header_h),
            avail_w,
            quick_h,
        );
        let mid_top = top + header_h + hgap;
        let mid_bottom = (quick.y - hgap).max(mid_top);
        let mid_h = (mid_bottom - mid_top).max(0.0);
        let grid_h = ((mid_h - hgap) * 0.55)
            .max(110.0)
            .min((mid_h - hgap).max(0.0));
        let grid = Rect::new(pad_x, mid_top, avail_w, grid_h);
        let card_top = mid_top + grid_h + hgap;
        let day_card = Rect::new(pad_x, card_top, avail_w, (mid_bottom - card_top).max(0.0));
        Layout {
            wide: false,
            left_header: header,
            right_header: header,
            grid,
            day_card,
            quick,
        }
    }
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
fn draw_pill_button(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    id: &'static str,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    primary: bool,
    hovered: bool,
    font_size: f32,
) -> Result<()> {
    let radius = (rect.h / 2.0).max(0.0);
    let (fill, fg) = if primary {
        let fill = if hovered {
            theme.accent.lerp(theme.on_accent, 0.14)
        } else {
            theme.accent
        };
        (fill, theme.on_accent)
    } else if hovered {
        (theme.glass_hover, theme.text)
    } else {
        (theme.glass_strong, theme.text)
    };
    painter.rounded_rect(rect, radius, fill)?;
    if !primary {
        painter.round_rect_stroke(rect, radius, 1.0, theme.line)?;
    }
    let icon_size = (font_size + 0.5).min(rect.h - 4.0).max(8.0);
    let icon_w = if icon.is_some() { icon_size + 1.0 } else { 0.0 };
    let gap = if icon.is_some() { 4.0 } else { 0.0 };
    let text_w = painter.measure_text(label, font_size, 600);
    let total = icon_w + gap + text_w;
    let start_x = rect.x + ((rect.w - total) / 2.0).max(0.0);
    if let Some(glyph) = icon {
        painter.icon(
            glyph,
            Rect::new(start_x, rect.y, icon_w, rect.h),
            icon_size,
            fg,
            Align::Center,
        )?;
    }
    painter.text(
        label,
        Rect::new(
            start_x + icon_w + gap,
            rect.y,
            text_w.min((rect.x + rect.w - (start_x + icon_w + gap)).max(0.0)),
            rect.h,
        ),
        TextStyle::new(font_size, 600, fg, Align::Left),
    )?;
    reg(painter, regions, id, rect, 0);
    Ok(())
}

/// Fila superior: navegación del mes (‹ ›, título y «Hoy») y botón «+ Nuevo evento».
#[allow(clippy::too_many_arguments)]
fn draw_top_row(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    layout: &Layout,
    embedded: bool,
    hover: Option<Hover>,
    year: i32,
    month: u32,
) -> Result<()> {
    let nav = if embedded { 24.0 } else { 28.0 };
    let radius = if embedded { 7.0 } else { 8.0 };
    let icon_size = if embedded { 10.0 } else { 11.5 };
    let header = layout.left_header;
    let btn_h = if embedded { 24.0 } else { 28.0 };
    let font = if embedded { 11.5 } else { 12.5 };
    if header.w <= 2.0 || header.h <= 2.0 {
        return Ok(());
    }
    let prev = Rect::new(header.x, header.y + (header.h - nav) / 2.0, nav, nav);
    let next = Rect::new(prev.x + nav + 4.0, prev.y, nav, nav);
    for (rect, glyph, id) in [(prev, GLYPH_PREV, PREV), (next, GLYPH_NEXT, NEXT)] {
        let hovered = hover == Some((id, 0));
        let fill = if hovered {
            theme.glass_hover
        } else {
            theme.glass
        };
        painter.rounded_rect(rect, radius, fill)?;
        painter.round_rect_stroke(rect, radius, 1.0, theme.line)?;
        painter.icon(glyph, rect, icon_size, theme.text, Align::Center)?;
        reg(painter, regions, id, rect, 0);
    }

    // Botón primario «+ Nuevo evento» a la derecha.
    let new_label = tr("calendar.new_event", "Nuevo evento");
    let new_icon = if embedded { 10.0 } else { 11.0 };
    let new_text_w = painter.measure_text(&new_label, font, 600);
    let new_w = (12.0 + new_icon + 1.0 + 4.0 + new_text_w + 12.0).min(header.w);
    let new_rect = Rect::new(
        (layout.right_header.x + layout.right_header.w - new_w).max(layout.right_header.x),
        layout.right_header.y + (layout.right_header.h - btn_h) / 2.0,
        new_w,
        btn_h,
    );
    draw_pill_button(
        painter,
        theme,
        regions,
        NEW_EVENT,
        new_rect,
        &new_label,
        Some(GLYPH_ADD),
        true,
        hover == Some((NEW_EVENT, 0)),
        font,
    )?;

    // Botón «Hoy» discreto: al final de la cabecera del mes o junto al de nuevo evento.
    let today_label = i18n::t("calendar.today");
    let today_w = painter.measure_text(&today_label, font, 600) + 20.0;
    let today_rect = if layout.wide {
        Rect::new(
            layout.left_header.x + layout.left_header.w - today_w,
            layout.left_header.y + (layout.left_header.h - btn_h) / 2.0,
            today_w,
            btn_h,
        )
    } else {
        Rect::new(new_rect.x - 6.0 - today_w, new_rect.y, today_w, btn_h)
    };
    let today_visible = today_rect.x > next.x + next.w + 4.0;
    if today_visible {
        let hovered = hover == Some((TODAY, 0));
        if hovered {
            painter.rounded_rect(today_rect, btn_h / 2.0, theme.glass_hover)?;
            painter.round_rect_stroke(today_rect, btn_h / 2.0, 1.0, theme.line)?;
        }
        painter.text(
            &today_label,
            today_rect,
            TextStyle::new(
                font,
                600,
                if hovered { theme.text } else { theme.muted },
                Align::Center,
            ),
        )?;
        reg(painter, regions, TODAY, today_rect, 0);
    }

    // Título «diciembre 2026» entre los chevrones y «Hoy».
    let title_x = next.x + next.w + if embedded { 8.0 } else { 12.0 };
    let title_right = if today_visible {
        today_rect.x - 6.0
    } else {
        new_rect.x - 6.0
    };
    let title_w = (title_right - title_x).max(0.0);
    if title_w > 24.0 {
        let title = format!("{} {}", i18n::t(&format!("calendar.month.{month}")), year);
        let fitted = ellipsize(
            painter,
            &title,
            if embedded { 15.0 } else { 17.0 },
            700,
            title_w,
        );
        painter.text(
            &fitted,
            Rect::new(title_x, header.y, title_w, header.h),
            TextStyle::new(
                if embedded { 15.0 } else { 17.0 },
                700,
                theme.text,
                Align::Left,
            ),
        )?;
    }
    Ok(())
}

/// Número máximo de filas de evento que caben en una celda según el alto disponible.
fn chip_slots(available: f32) -> usize {
    if available >= CHIP_H * 3.0 + CHIP_GAP * 2.0 {
        3
    } else if available >= CHIP_H * 2.0 + CHIP_GAP {
        2
    } else if available >= CHIP_H {
        1
    } else {
        0
    }
}

fn draw_chip(
    painter: &mut Painter<'_>,
    theme: &Theme,
    rect: Rect,
    text: &str,
    ink: Rgba,
) -> Result<()> {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return Ok(());
    }
    let alpha = if theme.is_light { 26 } else { 36 };
    painter.rounded_rect(rect, 3.5, ink.with_alpha(alpha))?;
    let text_rect = Rect::new(rect.x + 4.0, rect.y, (rect.w - 8.0).max(0.0), rect.h);
    let fitted = ellipsize(painter, text, 11.0, 600, text_rect.w);
    if !fitted.is_empty() {
        painter.text(
            &fitted,
            text_rect,
            TextStyle::new(11.0, 600, ink, Align::Left),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_month_grid(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    days: &[GridDay],
    cells: &[Vec<CellChip>],
    selected: NaiveDate,
    today: NaiveDate,
    area: Rect,
    embedded: bool,
    hover: Option<Hover>,
) -> Result<()> {
    let weekday_h = if embedded { 13.0 } else { 18.0 };
    let weekday_size = if embedded { 11.0 } else { 11.5 };
    if area.w <= 14.0 || area.h <= weekday_h + 10.0 || days.is_empty() {
        return Ok(());
    }
    let cell_w = area.w / 7.0;
    for col in 0..7 {
        let weekend = col >= 5;
        painter.text(
            &i18n::t(&format!("date.weekday.{col}")),
            Rect::new(area.x + col as f32 * cell_w, area.y, cell_w, weekday_h),
            TextStyle::new(
                weekday_size,
                600,
                if weekend {
                    theme.muted_faint
                } else {
                    theme.muted
                },
                Align::Center,
            ),
        )?;
    }
    let grid_top = area.y + weekday_h + 2.0;
    let grid_h = (area.y + area.h - grid_top).max(0.0);
    let rows = (days.len() / 7).max(1) as f32;
    let row_h = grid_h / rows;
    let gap = if embedded { 1.0 } else { 2.0 };
    let cell_radius = (row_h * 0.18).clamp(5.0, 10.0);
    let num_size = if embedded { 11.5 } else { 12.5 };
    if row_h < 12.0 {
        // Sin alto para pintar días: se registran igualmente las celdas vacías.
        for (index, day) in days.iter().enumerate() {
            let cell = Rect::new(
                area.x + (index % 7) as f32 * cell_w + gap / 2.0,
                grid_top + (index / 7) as f32 * row_h + gap / 2.0,
                (cell_w - gap).max(0.0),
                (row_h - gap).max(0.0),
            );
            reg(painter, regions, DAY, cell, index as u64);
            let _ = day;
        }
        return Ok(());
    }
    for (index, day) in days.iter().enumerate() {
        let row = index / 7;
        let col = index % 7;
        let cell = Rect::new(
            area.x + col as f32 * cell_w + gap / 2.0,
            grid_top + row as f32 * row_h + gap / 2.0,
            (cell_w - gap).max(0.0),
            (row_h - gap).max(0.0),
        );
        if cell.w <= 2.0 || cell.h <= 2.0 {
            reg(painter, regions, DAY, cell, index as u64);
            continue;
        }
        let is_today = day.date == today;
        let is_selected = day.date == selected;
        let hovered = hover == Some((DAY, index as u64));
        if is_selected {
            painter.rounded_rect(
                cell,
                cell_radius,
                if hovered {
                    theme.glass_hover
                } else {
                    theme.glass_strong
                },
            )?;
            painter.round_rect_stroke(
                cell,
                cell_radius,
                1.2,
                theme
                    .accent
                    .with_alpha(if theme.is_light { 120 } else { 140 }),
            )?;
        } else if hovered {
            painter.rounded_rect(cell, cell_radius, theme.glass)?;
        }

        let cx = cell.x + cell.w / 2.0;
        let radius = (row_h * 0.16).clamp(6.5, 10.0).min(cell.w * 0.22);
        let cy = cell.y + 1.0 + radius;
        if is_today {
            painter.rounded_rect(
                Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
                radius,
                theme.accent_soft,
            )?;
            if is_selected {
                painter.round_rect_stroke(
                    Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
                    radius,
                    1.2,
                    theme.accent.with_alpha(170),
                )?;
            }
        }
        let color = if is_today {
            // En tema claro el acento del módulo es gris; el texto garantiza contraste.
            if theme.is_light {
                theme.text
            } else {
                theme.accent
            }
        } else if is_selected {
            theme.text
        } else if !day.in_month {
            theme.muted_faint
        } else if col >= 5 {
            theme.muted
        } else {
            theme.text
        };
        let weight = if is_today || is_selected { 700 } else { 500 };
        painter.text(
            &day.date.day().to_string(),
            Rect::new(cell.x, cy - 9.0, cell.w, 18.0),
            TextStyle::new(num_size, weight, color, Align::Center),
        )?;

        if day.in_month
            && let Some(chips) = cells.get(index)
            && !chips.is_empty()
        {
            {
                let chips_top = cy + radius + 0.5;
                let available = (cell.y + cell.h - 0.5 - chips_top).max(0.0);
                let slots = chip_slots(available);
                if slots > 0 {
                    let chip_x = cell.x + 2.0;
                    let chip_w = (cell.w - 4.0).max(0.0);
                    let total = chips.len();
                    if slots == 1 && total > 1 {
                        // Sin alto para dos filas: puntos de color (máx. 3) y contador.
                        let dots = total.min(3);
                        let extra = total.saturating_sub(3);
                        let extra_text = if extra > 0 {
                            format!("+{extra}")
                        } else {
                            String::new()
                        };
                        let extra_w = if extra > 0 {
                            painter.measure_text(&extra_text, 11.0, 600) + 2.0
                        } else {
                            0.0
                        };
                        let dot = 4.5;
                        let dot_gap = 2.5;
                        let dots_w = dots as f32 * dot + (dots.saturating_sub(1)) as f32 * dot_gap;
                        let start = cell.x + ((cell.w - dots_w - extra_w) / 2.0).max(1.0);
                        let dot_y = chips_top + 0.5;
                        for (n, chip) in chips.iter().take(dots).enumerate() {
                            let x = start + n as f32 * (dot + dot_gap);
                            painter.rounded_rect(
                                Rect::new(x, dot_y, dot, dot),
                                dot / 2.0,
                                chip.ink,
                            )?;
                        }
                        if extra > 0 {
                            painter.text(
                                &extra_text,
                                Rect::new(start + dots_w + 2.0, dot_y - 5.0, extra_w, 14.0),
                                TextStyle::new(11.0, 600, theme.muted, Align::Left),
                            )?;
                        }
                    } else {
                        let shown = if total > slots { slots - 1 } else { total };
                        let mut y = chips_top;
                        for chip in chips.iter().take(shown) {
                            draw_chip(
                                painter,
                                theme,
                                Rect::new(chip_x, y, chip_w, CHIP_H),
                                &chip.title,
                                chip.ink,
                            )?;
                            y += CHIP_H + CHIP_GAP;
                        }
                        if total > shown {
                            let hidden = total - shown;
                            let more = format!("+{hidden}");
                            let more_w = painter.measure_text(&more, 11.0, 600);
                            let dot = 4.0;
                            let start_x = chip_x + 3.0;
                            if let Some(chip) = chips.get(shown) {
                                painter.rounded_rect(
                                    Rect::new(start_x, y + (CHIP_H - dot) / 2.0 + 0.5, dot, dot),
                                    dot / 2.0,
                                    chip.ink,
                                )?;
                            }
                            painter.text(
                                &more,
                                Rect::new(
                                    start_x + dot + 3.0,
                                    y,
                                    (more_w + 1.0)
                                        .min((chip_x + chip_w - start_x - dot - 3.0).max(0.0)),
                                    CHIP_H,
                                ),
                                TextStyle::new(11.0, 600, theme.muted, Align::Left),
                            )?;
                        }
                    }
                }
            }
        }
        reg(painter, regions, DAY, cell, index as u64);
    }
    Ok(())
}

fn format_day_heading(date: NaiveDate) -> String {
    let index = date.weekday().num_days_from_monday() as usize;
    let weekday = tr(
        &format!("calendar.weekday_long.{index}"),
        WEEKDAY_LONG_FALLBACK[index],
    );
    let month = i18n::t(&format!("calendar.month.{}", date.month()));
    let pattern = tr("calendar.day_heading", "{weekday}, {day} de {month}");
    pattern
        .replace("{weekday}", &weekday)
        .replace("{day}", &date.day().to_string())
        .replace("{month}", &month)
}

/// Dibuja la tarjeta del día seleccionado y devuelve el alto visible de la lista.
#[allow(clippy::too_many_arguments)]
fn draw_day_panel(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    list: &mut ListState,
    items: &[Occurrence],
    events: &[CalendarEvent],
    day: NaiveDate,
    area: Rect,
    embedded: bool,
    hover: Option<Hover>,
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

    // Botón «+ Añadir» de la cabecera del día.
    let add_font: f32 = if embedded { 11.5 } else { 12.0 };
    let add_label = tr("calendar.add", "Añadir");
    let add_h: f32 = if embedded { 22.0 } else { 24.0 };
    let add_icon = (add_font + 0.5).min(add_h - 6.0).max(8.0);
    let add_text_w = painter.measure_text(&add_label, add_font, 600);
    let add_w =
        (8.0 + add_icon + 1.0 + 3.0 + add_text_w + 8.0).min((area.w - inset * 2.0).max(0.0));
    let add_rect = Rect::new(
        area.x + area.w - inset - add_w,
        area.y + (head_h - 1.0 - add_h) / 2.0,
        add_w,
        add_h,
    );

    let head_size = if embedded { 13.5 } else { 16.0 };
    let head_y = area.y + 6.0;
    let head_h_text = if embedded { 18.0 } else { 22.0 };
    let head_w = (add_rect.x - 8.0 - (area.x + inset)).max(0.0);
    let heading = format_day_heading(day);
    let fitted = ellipsize(painter, &heading, head_size, 700, head_w);
    if !fitted.is_empty() {
        painter.text(
            &fitted,
            Rect::new(area.x + inset, head_y, head_w, head_h_text),
            TextStyle::new(head_size, 700, theme.text, Align::Left),
        )?;
    }
    if add_w > 10.0 {
        draw_pill_button(
            painter,
            theme,
            regions,
            DAY_ADD,
            add_rect,
            &add_label,
            Some(GLYPH_ADD),
            false,
            hover == Some((DAY_ADD, 0)),
            add_font,
        )?;
    }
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
        draw_day_empty(painter, theme, regions, view, embedded, hover)?;
        return Ok(view.h);
    }

    let scroll = list.scroll;
    let (first, last) = visible_range(scroll, row_h, view.h, items.len());
    let all_day_label = i18n::t("calendar.all_day");
    let action = if embedded { 22.0 } else { 24.0 };
    let actions_w = action * 2.0 + 10.0;
    let time_x = 18.0;
    let time_w = if embedded { 44.0 } else { 50.0 };
    let title_x_off = time_x + time_w;
    painter.push_clip(view);
    for index in first..last {
        let top = view.y - scroll + index as f32 * row_h;
        let row = Rect::new(view.x, top, view.w, row_h);
        let Some(occurrence) = items.get(index) else {
            continue;
        };
        let event = events.iter().find(|event| event.id == occurrence.event_id);
        let ink = event
            .map(|event| event_accent(event, theme.is_light))
            .unwrap_or(theme.accent);
        let row_hover = hover.is_some_and(|(id, extra)| {
            extra == index as u64 && matches!(id, EVENT | EVENT_COPY | EVENT_REMOVE)
        });
        if row_hover {
            painter.rounded_rect(
                Rect::new(row.x + 2.0, top + 2.0, (row.w - 4.0).max(0.0), row_h - 4.0),
                8.0,
                theme.glass,
            )?;
        }
        // Barra de color del evento.
        painter.rounded_rect(
            Rect::new(row.x + 8.0, top + 9.0, 3.0, (row_h - 18.0).max(0.0)),
            1.5,
            ink,
        )?;
        // Columna de hora.
        let tx = row.x + time_x;
        if occurrence.all_day {
            painter.icon(
                GLYPH_CALENDAR,
                Rect::new(tx, top + 7.0, 16.0, 16.0),
                11.0,
                ink,
                Align::Left,
            )?;
        } else {
            let start_text = ms_to_local(occurrence.start).format("%H:%M").to_string();
            painter.text(
                &start_text,
                Rect::new(tx, top + 5.0, time_w, 16.0),
                TextStyle::new(11.5, 600, theme.text, Align::Left),
            )?;
            let end_text = ms_to_local(occurrence.end).format("%H:%M").to_string();
            if end_text != start_text && occurrence.end > occurrence.start {
                painter.text(
                    &end_text,
                    Rect::new(tx, top + 22.0, time_w, 15.0),
                    TextStyle::new(11.0, 400, theme.muted, Align::Left),
                )?;
            }
        }
        // Título y acciones.
        let title_x = row.x + title_x_off;
        let recurring = event.is_some_and(CalendarEvent::is_recurring);
        let repeat_w = if recurring { 14.0 } else { 0.0 };
        let title_w = (row.x + row.w - actions_w - 6.0 - repeat_w - title_x).max(0.0);
        let title = event.map(|event| event.title.as_str()).unwrap_or("");
        let title_size = if embedded { 12.5 } else { 13.0 };
        let fitted = ellipsize(painter, title, title_size, 600, title_w);
        if !fitted.is_empty() {
            painter.text(
                &fitted,
                Rect::new(title_x, top + 5.0, title_w, 17.0),
                TextStyle::new(title_size, 600, theme.text, Align::Left),
            )?;
        }
        if recurring {
            painter.icon(
                GLYPH_REPEAT,
                Rect::new(
                    row.x + row.w - actions_w - 6.0 - 12.0,
                    top + 5.0,
                    12.0,
                    16.0,
                ),
                9.5,
                theme.muted,
                Align::Center,
            )?;
        }
        // Línea de metadatos: aviso, todo el día / ubicación / repetición / descripción.
        let meta_y = top + 23.0;
        let meta_h = 15.0;
        let mut meta_x = title_x;
        let meta_right = row.x + row.w - actions_w - 6.0;
        if let Some(minutes) = event.and_then(|event| event.reminder_minutes_before) {
            let label = reminder_label(minutes);
            let text_w = painter.measure_text(&label, 11.0, 500);
            let chip_w = 4.0 + 10.0 + 2.0 + text_w + 5.0;
            if meta_x + chip_w <= meta_right {
                let chip = Rect::new(meta_x, meta_y, chip_w, 15.0);
                let alpha = if theme.is_light { 26 } else { 34 };
                painter.rounded_rect(chip, 7.5, ink.with_alpha(alpha))?;
                painter.icon(
                    GLYPH_BELL,
                    Rect::new(chip.x + 4.0, chip.y, 10.0, chip.h),
                    9.0,
                    ink,
                    Align::Center,
                )?;
                painter.text(
                    &label,
                    Rect::new(chip.x + 16.0, chip.y, text_w + 1.0, chip.h),
                    TextStyle::new(11.0, 500, ink, Align::Left),
                )?;
                meta_x += chip_w + 5.0;
            }
        }
        if occurrence.all_day {
            let remain = (meta_right - meta_x).max(0.0);
            let fitted = ellipsize(painter, &all_day_label, 11.0, 600, remain);
            if !fitted.is_empty() {
                painter.text(
                    &fitted,
                    Rect::new(meta_x, meta_y, remain, meta_h),
                    TextStyle::new(11.0, 600, ink, Align::Left),
                )?;
            }
        } else {
            let secondary = if let Some(location) = event
                .map(|event| event.location.trim())
                .filter(|location| !location.is_empty())
            {
                Some(location.to_string())
            } else if let Some(rule) = event
                .and_then(|event| event.rrule.as_deref())
                .filter(|rule| !rule.trim().is_empty())
            {
                Some(repeat_label(Some(rule)))
            } else {
                event
                    .map(|event| event.description.trim())
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
            };
            if let Some(text) = secondary {
                let remain = (meta_right - meta_x).max(0.0);
                let fitted = ellipsize(painter, &text, 11.0, 400, remain);
                if !fitted.is_empty() {
                    painter.text(
                        &fitted,
                        Rect::new(meta_x, meta_y, remain, meta_h),
                        TextStyle::new(11.0, 400, theme.muted, Align::Left),
                    )?;
                }
            }
        }
        if index + 1 < items.len() {
            painter.hline(
                row.x + 16.0,
                top + row_h - 0.5,
                (row.w - 32.0).max(0.0),
                1.0,
                theme.line,
            )?;
        }
        // Botones copiar y eliminar de la fila.
        let btn_y = top + (row_h - action) / 2.0;
        let remove_rect = Rect::new(row.x + row.w - 6.0 - action, btn_y, action, action);
        let copy_rect = Rect::new(remove_rect.x - action - 2.0, btn_y, action, action);
        for (rect, id, glyph) in [
            (copy_rect, EVENT_COPY, Some(GLYPH_COPY)),
            (remove_rect, EVENT_REMOVE, None),
        ] {
            let hovered = hover == Some((id, index as u64));
            if hovered {
                painter.rounded_rect(rect, 6.0, theme.glass_hover)?;
            }
            let color = if hovered { theme.text } else { theme.muted };
            if let Some(glyph) = glyph {
                painter.icon(
                    glyph,
                    rect,
                    if embedded { 10.5 } else { 11.0 },
                    color,
                    Align::Center,
                )?;
            } else {
                painter.text(
                    "×",
                    rect,
                    TextStyle::new(
                        if embedded { 14.5 } else { 15.5 },
                        500,
                        color,
                        Align::Center,
                    ),
                )?;
            }
        }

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
            Rect::new(view.x + view.w - 4.0, view.y, 3.5, track),
            1.75,
            theme.line,
        )?;
        painter.rounded_rect(
            Rect::new(view.x + view.w - 4.0, y, 3.5, thumb),
            1.75,
            theme.muted.with_alpha(150),
        )?;
    }
    Ok(view.h)
}

/// Estado vacío del día: icono, mensaje amable y botón «Añadir evento» con la fecha puesta.
fn draw_day_empty(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    view: Rect,
    embedded: bool,
    hover: Option<Hover>,
) -> Result<()> {
    let title = tr("calendar.day_empty_title", "Nada este día");
    let hint = tr("calendar.day_empty_hint", "Tienes el día libre");
    let add_label = tr("calendar.add_event", "Añadir evento");
    let title_size = if embedded { 12.5 } else { 14.0 };
    let hint_size = if embedded { 11.0 } else { 12.0 };
    let btn_h: f32 = if embedded { 28.0 } else { 32.0 };
    let btn_font: f32 = if embedded { 11.5 } else { 12.5 };
    let icon_side = if embedded { 34.0 } else { 40.0 };
    let btn_icon = (btn_font + 0.5).min(btn_h - 6.0).max(8.0);
    let btn_text_w = painter.measure_text(&add_label, btn_font, 600);
    let btn_w = 12.0 + btn_icon + 1.0 + 4.0 + btn_text_w + 12.0;

    let icon_block = icon_side + 8.0;
    let text_block = 18.0 + 2.0 + 15.0;
    let btn_block = 10.0 + btn_h;
    let full_h = icon_block + text_block + btn_block;
    let compact = view.h < full_h + 8.0;
    let block_h = if compact {
        text_block + btn_block
    } else {
        full_h
    };
    let mut y = view.y + ((view.h - block_h) / 2.0).max(4.0);
    if !compact {
        let badge = Rect::new(view.x + (view.w - icon_side) / 2.0, y, icon_side, icon_side);
        painter.rounded_rect(badge, icon_side / 2.0, theme.glass_strong)?;
        painter.icon(
            GLYPH_CALENDAR,
            badge,
            if embedded { 15.0 } else { 17.0 },
            theme.muted,
            Align::Center,
        )?;
        y += icon_block;
    }
    painter.text(
        &title,
        Rect::new(view.x, y, view.w, 18.0),
        TextStyle::new(title_size, 600, theme.text, Align::Center),
    )?;
    y += 18.0 + 2.0;
    let show_hint = view.h >= 18.0 + 2.0 + 15.0 + btn_block + 6.0;
    if show_hint {
        painter.text(
            &hint,
            Rect::new(view.x, y, view.w, 15.0),
            TextStyle::new(hint_size, 400, theme.muted, Align::Center),
        )?;
        y += 15.0;
    }
    y += 10.0;
    if y + btn_h <= view.y + view.h + 0.5 && view.w > btn_w + 16.0 {
        let btn_w = btn_w.min(view.w - 16.0);
        let btn_rect = Rect::new(view.x + (view.w - btn_w) / 2.0, y, btn_w, btn_h);
        draw_pill_button(
            painter,
            theme,
            regions,
            EMPTY_ADD,
            btn_rect,
            &add_label,
            Some(GLYPH_ADD),
            true,
            hover == Some((EMPTY_ADD, 0)),
            btn_font,
        )?;
    }
    Ok(())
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
    hover: Option<Hover>,
) -> Result<()> {
    if area.w <= 2.0 || area.h <= 2.0 {
        return Ok(());
    }
    let quick_h = if embedded { 30.0 } else { 36.0 };
    let add_w = if embedded { 64.0 } else { 78.0 };
    let field_w = (area.w - add_w - 6.0).max(0.0);
    let field_rect = Rect::new(area.x, area.y, field_w, quick_h);
    let add_rect = Rect::new(area.x + area.w - add_w, area.y, add_w, quick_h);
    let placeholder = tr("calendar.quick_placeholder", "Nuevo evento — mañana 18:00");
    quick.draw(
        painter,
        theme,
        QUICK,
        field_rect,
        focused,
        Some(&placeholder),
    )?;
    reg(painter, regions, QUICK, field_rect, 0);

    let add_label = tr("calendar.add", "Añadir");
    draw_pill_button(
        painter,
        theme,
        regions,
        QUICK_ADD,
        add_rect,
        &add_label,
        Some(GLYPH_ADD),
        true,
        hover == Some((QUICK_ADD, 0)),
        if embedded { 12.0 } else { 12.5 },
    )?;

    let hint_y = area.y + quick_h + 2.0;
    let hint_h = (area.y + area.h - hint_y).max(12.0);
    let hint_rect = Rect::new(area.x + 2.0, hint_y, (area.w - 4.0).max(0.0), hint_h);
    let (text, color, weight) = match error_key {
        Some(key) => (i18n::t(key), theme.danger, 500),
        None if focused => (
            tr("calendar.quick_enter_hint", "↵ Intro para añadir"),
            theme.muted,
            500,
        ),
        None => (
            tr(
                "calendar.quick_hint",
                "Ej.: Dentista mañana 17:00 · 25/12 10:00",
            ),
            theme.muted,
            400,
        ),
    };
    let fitted = ellipsize(painter, &text, 11.0, weight, hint_rect.w);
    if !fitted.is_empty() {
        painter.text(
            &fitted,
            hint_rect,
            TextStyle::new(11.0, weight, color, Align::Left),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_edit_field(
    painter: &mut Painter<'_>,
    theme: &Theme,
    regions: &mut Vec<Region>,
    field: &mut TextField,
    which: EditField,
    focus: Option<EditField>,
    rect: Rect,
    placeholder: Option<&str>,
) -> Result<()> {
    field.draw(
        painter,
        theme,
        EDIT_FIELD,
        rect,
        focus == Some(which),
        placeholder,
    )?;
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
    let fallback = i18n::t(key);
    let label = tr(key, &fallback);
    painter.text(
        &label,
        rect,
        TextStyle::new(size, 600, theme.muted, Align::Left),
    )
}

/// Medidas de la tarjeta de edición; en modo embebido se compactan y se reducen
/// un poco más si el alto disponible no alcanza.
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
    hover: Option<Hover>,
) -> Result<()> {
    // Fondo atenuado y tarjeta centrada.
    let scrim = if theme.is_light { 72 } else { 110 };
    painter.rounded_rect(
        Rect::new(0.0, 0.0, width, height),
        0.0,
        Rgba::BLACK.with_alpha(scrim),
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
    let border = if embedded && theme.is_light {
        Rgba(0, 0, 0, 44)
    } else {
        theme.border
    };
    painter.rounded_rect(card, card_radius, border)?;
    let card_fill = if embedded {
        island_card_fill(theme)
    } else {
        theme.card
    };
    painter.rounded_rect(
        Rect::new(
            card.x + 1.0,
            card.y + 1.0,
            (card.w - 2.0).max(0.0),
            (card.h - 2.0).max(0.0),
        ),
        card_radius - 1.0,
        card_fill,
    )?;
    reg(painter, regions, EDIT_CARD, card, 0);

    // Campos con el relleno opaco derivado del vidrio en modo embebido.
    let field_theme = if embedded {
        Theme {
            card: glass_fill(theme),
            ..*theme
        }
    } else {
        *theme
    };

    let inner_x = card.x + inner_pad;
    let inner_w = (card.w - inner_pad * 2.0).max(0.0);
    let half_w = ((inner_w - 12.0) / 2.0).floor();
    let row_y = card.y + m.pad;

    // Cabecera: título, píldora de repetición y cierre.
    let close_rect = Rect::new(
        card.x + card.w - inner_pad - m.close_size,
        row_y + ((m.head - m.close_size) / 2.0).max(0.0),
        m.close_size,
        m.close_size,
    );
    let pill_h = (m.head - 4.0).clamp(20.0, 24.0);
    let repeat_text = repeat_label(edit.rrule.as_deref());
    let repeat_font = if embedded { 11.0 } else { 11.5 };
    let repeat_text_w = painter.measure_text(&repeat_text, repeat_font, 600);
    let repeat_w = 8.0 + 10.0 + 4.0 + repeat_text_w + 10.0;
    let repeat_rect = Rect::new(
        close_rect.x - 8.0 - repeat_w,
        row_y + (m.head - pill_h) / 2.0,
        repeat_w,
        pill_h,
    );
    let title_w = (repeat_rect.x - 8.0 - inner_x).max(0.0);
    let edit_title = i18n::t("calendar.edit");
    let fitted_title = ellipsize(painter, &edit_title, m.title_size, 700, title_w);
    if !fitted_title.is_empty() {
        painter.text(
            &fitted_title,
            Rect::new(inner_x, row_y, title_w, m.head),
            TextStyle::new(m.title_size, 700, theme.text, Align::Left),
        )?;
    }

    let repeating = edit
        .rrule
        .as_deref()
        .is_some_and(|rule| !rule.trim().is_empty());
    let repeat_hover = hover == Some((EDIT_REPEAT, 0));
    let repeat_fill = if repeating {
        if repeat_hover {
            theme.accent_soft.lerp(theme.glass_hover, 0.35)
        } else {
            theme.accent_soft
        }
    } else if repeat_hover {
        theme.glass_hover
    } else {
        theme.glass_strong
    };
    let repeat_fg = if repeating { theme.accent } else { theme.muted };
    painter.rounded_rect(repeat_rect, pill_h / 2.0, repeat_fill)?;
    painter.round_rect_stroke(repeat_rect, pill_h / 2.0, 1.0, theme.line)?;
    painter.icon(
        GLYPH_REPEAT,
        Rect::new(repeat_rect.x + 8.0, repeat_rect.y, 11.0, pill_h),
        9.5,
        repeat_fg,
        Align::Center,
    )?;
    painter.text(
        &repeat_text,
        Rect::new(
            repeat_rect.x + 8.0 + 10.0 + 4.0,
            repeat_rect.y,
            repeat_text_w + 1.0,
            pill_h,
        ),
        TextStyle::new(repeat_font, 600, repeat_fg, Align::Left),
    )?;
    reg(painter, regions, EDIT_REPEAT, repeat_rect, 0);

    let close_hover = hover == Some((EDIT_CLOSE, 0));
    painter.rounded_rect(
        close_rect,
        if embedded { 7.0 } else { 8.0 },
        if close_hover {
            theme.glass_hover
        } else {
            theme.glass_strong
        },
    )?;
    painter.text(
        "×",
        close_rect,
        TextStyle::new(
            if embedded { 13.5 } else { 15.0 },
            500,
            theme.text,
            Align::Center,
        ),
    )?;
    reg(painter, regions, EDIT_CLOSE, close_rect, 0);

    let date_hint = tr("calendar.date_placeholder", "AAAA-MM-DD HH:MM");
    let mut y = row_y + m.head + m.gap;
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
        &field_theme,
        regions,
        &mut edit.title,
        EditField::Title,
        focus,
        Rect::new(inner_x, y + m.label_h, inner_w, m.field_h),
        None,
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
        &field_theme,
        regions,
        &mut edit.start,
        EditField::Start,
        focus,
        Rect::new(inner_x, y + m.label_h, half_w, m.field_h),
        Some(&date_hint),
    )?;
    draw_edit_field(
        painter,
        &field_theme,
        regions,
        &mut edit.end,
        EditField::End,
        focus,
        Rect::new(inner_x + half_w + 12.0, y + m.label_h, half_w, m.field_h),
        Some(&date_hint),
    )?;
    y += row_step;

    // Aviso y todo el día.
    draw_label(
        painter,
        theme,
        Rect::new(inner_x, y, half_w, m.label_h),
        "calendar.reminder",
        m.label_size,
    )?;
    draw_edit_field(
        painter,
        &field_theme,
        regions,
        &mut edit.reminder,
        EditField::Reminder,
        focus,
        Rect::new(inner_x, y + m.label_h, half_w, m.field_h),
        Some("10, 30, 60"),
    )?;
    let second_x = inner_x + half_w + 12.0;
    let control_offset = m.label_h + ((m.field_h - 24.0) / 2.0).max(0.0);
    let switch_rect = Rect::new(second_x, y + control_offset, 44.0, 24.0);
    widgets::switch_hovered(
        painter,
        theme,
        EDIT_ALLDAY,
        switch_rect,
        edit.all_day,
        hover == Some((EDIT_ALLDAY, 0)),
    )?;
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
        &field_theme,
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
        None,
    )?;
    let open_hover = hover == Some((EDIT_OPEN, 0));
    painter.rounded_rect(
        open_rect,
        if embedded { 8.0 } else { 10.0 },
        if open_hover {
            theme.glass_hover
        } else {
            theme.glass_strong
        },
    )?;
    painter.round_rect_stroke(
        open_rect,
        if embedded { 8.0 } else { 10.0 },
        1.0,
        theme.line,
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
        &field_theme,
        regions,
        &mut edit.description,
        EditField::Description,
        focus,
        Rect::new(inner_x, y + m.label_h, inner_w, m.field_h),
        None,
    )?;
    y += m.label_h + m.field_h + m.extra_gap;

    if let Some(message) = edit.error.as_deref() {
        let fitted = ellipsize(
            painter,
            message,
            if embedded { 11.0 } else { 12.0 },
            500,
            inner_w,
        );
        painter.text(
            &fitted,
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
    let btn_radius = m.btn_h / 2.0;
    let delete_rect = Rect::new(inner_x, y, m.delete_w, m.btn_h);
    let delete_hover = hover == Some((EDIT_DELETE, 0));
    let (delete_fill, delete_color, delete_label) = if edit.confirm_delete {
        (
            theme.danger,
            Rgba::WHITE,
            i18n::t("calendar.delete_confirm"),
        )
    } else {
        (
            if delete_hover {
                theme.glass_hover
            } else {
                theme.glass_strong
            },
            theme.danger,
            i18n::t("calendar.delete"),
        )
    };
    painter.rounded_rect(delete_rect, btn_radius, delete_fill)?;
    painter.round_rect_stroke(delete_rect, btn_radius, 1.0, theme.line)?;
    painter.text(
        &delete_label,
        delete_rect,
        TextStyle::new(m.button_size, 600, delete_color, Align::Center),
    )?;
    reg(painter, regions, EDIT_DELETE, delete_rect, 0);

    let save_rect = Rect::new(inner_x + inner_w - m.save_w, y, m.save_w, m.btn_h);
    draw_pill_button(
        painter,
        theme,
        regions,
        EDIT_SAVE,
        save_rect,
        &i18n::t("calendar.save"),
        None,
        true,
        hover == Some((EDIT_SAVE, 0)),
        m.button_size,
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/panel_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/panel_render_tests.rs"]
mod render_tests;
