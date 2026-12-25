//! Eventos, ocurrencias y origen de los eventos.

use serde::{Deserialize, Serialize};

use crate::next_id;

pub(crate) const MS_PER_MINUTE: i64 = 60_000;
pub(crate) const MS_PER_DAY: i64 = 86_400_000;

/// Origen del evento. Los importados de ICS no se reexportan salvo que se pida.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventSource {
    #[default]
    Local,
    Ics,
}

/// Evento de calendario. `start` y `end` en milisegundos Unix; `end` es exclusivo.
/// En eventos de dia completo (`all_day`), `start` y `end` son medianoche local.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub location: String,
    pub start: i64,
    pub end: i64,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub reminder_minutes_before: Option<u32>,
    #[serde(default)]
    pub rrule: Option<String>,
    #[serde(default)]
    pub source: EventSource,
}

impl CalendarEvent {
    /// Crea un evento local sin descripcion, color, recordatorio ni recurrencia.
    /// Si `end < start`, se iguala a `start`.
    pub fn new(title: impl Into<String>, start: i64, end: i64) -> Self {
        Self {
            id: next_id('e', start, |_| false),
            title: title.into(),
            description: String::new(),
            location: String::new(),
            start,
            end: end.max(start),
            all_day: false,
            color: None,
            reminder_minutes_before: None,
            rrule: None,
            source: EventSource::Local,
        }
    }

    /// Duracion en milisegundos (nunca negativa).
    pub fn duration_ms(&self) -> i64 {
        self.end.saturating_sub(self.start).max(0)
    }

    /// Instante del aviso (inicio menos los minutos indicados), si hay recordatorio.
    pub fn reminder_at(&self) -> Option<i64> {
        self.reminder_minutes_before.map(|minutes| {
            self.start
                .saturating_sub(i64::from(minutes).saturating_mul(MS_PER_MINUTE))
        })
    }

    pub fn is_recurring(&self) -> bool {
        self.rrule
            .as_deref()
            .is_some_and(|rule| !rule.trim().is_empty())
    }
}

/// Instancia concreta de un evento en un rango de tiempo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub event_id: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
}
