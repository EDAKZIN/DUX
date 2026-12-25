//! Avisos próximos calculados a partir de los eventos y sus recordatorios.

use std::collections::HashMap;

use crate::model::CalendarEvent;
use crate::recurrence::expand_range;

/// Aviso de un evento (o de una ocurrencia suya) que toca mostrar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarReminder {
    pub event_id: String,
    pub title: String,
    /// Momento en que debe mostrarse el aviso (ms Unix).
    pub at_ms: i64,
}

const MS_PER_MINUTE: i64 = 60_000;

/// Devuelve los avisos cuya hora (`inicio - reminder_minutes_before`) cae en
/// `[from_ms, to_ms)`, ordenados por `at_ms` y luego por evento.
///
/// Expande las recurrencias con margen por ambos lados para no perder ocurrencias
/// cuyo inicio queda fuera del rango pero cuyo aviso cae dentro. Ignora eventos sin
/// recordatorio y avisos pasados; con `m = 0` el aviso es el propio inicio.
pub fn upcoming_reminders(
    events: &[CalendarEvent],
    from_ms: i64,
    to_ms: i64,
) -> Vec<CalendarReminder> {
    if to_ms <= from_ms {
        return Vec::new();
    }
    let margin = events
        .iter()
        .filter_map(|event| event.reminder_minutes_before)
        .max()
        .map(|minutes| i64::from(minutes).saturating_mul(MS_PER_MINUTE))
        .unwrap_or(0);
    let range_start = from_ms.saturating_sub(margin);
    let range_end = to_ms.saturating_add(margin);
    let occurrences = expand_range(events, range_start, range_end);
    let by_id: HashMap<&str, &CalendarEvent> = events
        .iter()
        .map(|event| (event.id.as_str(), event))
        .collect();

    let mut reminders = Vec::new();
    for occurrence in occurrences {
        let Some(event) = by_id.get(occurrence.event_id.as_str()) else {
            continue;
        };
        let Some(minutes) = event.reminder_minutes_before else {
            continue;
        };
        let offset = i64::from(minutes).saturating_mul(MS_PER_MINUTE);
        let at_ms = occurrence.start.saturating_sub(offset);
        if at_ms >= from_ms && at_ms < to_ms {
            reminders.push(CalendarReminder {
                event_id: occurrence.event_id,
                title: event.title.clone(),
                at_ms,
            });
        }
    }
    reminders.sort_by(|a, b| {
        a.at_ms
            .cmp(&b.at_ms)
            .then_with(|| a.event_id.cmp(&b.event_id))
    });
    reminders
}

#[cfg(test)]
#[path = "../tests/unit/reminder_tests.rs"]
mod tests;
