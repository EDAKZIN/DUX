//! Calendario: eventos, almacenamiento JSON atomico, ICS (RFC 5545 basico) y recurrencias.
//!
//! Las marcas de tiempo (`start`, `end`, `until`, rangos) estan en milisegundos Unix.
//! El JSON usa `snake_case`: campos tal cual, `EventSource` como `"local"` o `"ics"`.
//! Los ids locales tienen la forma `e<hex(start)><hex(contador)>`, unicos por proceso y
//! comprobados contra los eventos existentes del almacen.

mod ics;
mod model;
mod panel;
mod recurrence;
mod reminder;
mod store;
mod time;

pub use ics::{parse_ics, to_ics};
pub use model::{CalendarEvent, EventSource, Occurrence};
pub use panel::{
    AddError, CalendarPanel, EditField, GridDay, PanelAction, format_local_datetime, month_grid,
    parse_local_datetime, parse_quick, shift_month,
};
pub use recurrence::{expand_event, expand_range};
pub use reminder::{CalendarReminder, upcoming_reminders};
pub use store::{CalendarError, CalendarStore};
pub use time::local_day_bounds;

use std::sync::atomic::{AtomicU64, Ordering};

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_id(prefix: char, seed: i64, taken: impl Fn(&str) -> bool) -> String {
    loop {
        let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("{prefix}{:x}{:x}", seed.max(0), seq);
        if !taken(&id) {
            return id;
        }
    }
}
