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
mod tests {
    use super::*;
    use crate::recurrence::expand_event;
    use crate::time::local_to_ms;
    use chrono::NaiveDate;

    fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        local_to_ms(
            NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(h, min, 0)
                .unwrap(),
        )
    }

    fn with_reminder(mut event: CalendarEvent, minutes: u32) -> CalendarEvent {
        event.reminder_minutes_before = Some(minutes);
        event
    }

    #[test]
    fn eventos_sueltos_en_rango_y_fuera() {
        let mut included = with_reminder(CalendarEvent::new("Dentista", 1_500_000, 2_000_000), 5);
        let mut no_reminder = CalendarEvent::new("Sin aviso", 1_500_000, 2_000_000);
        no_reminder.reminder_minutes_before = None;
        let mut too_early = with_reminder(CalendarEvent::new("Antiguo", 1_500_000, 2_000_000), 15);
        let mut past = with_reminder(CalendarEvent::new("Pasado", 500_000, 700_000), 0);
        let mut exactly_from = with_reminder(
            CalendarEvent::new("Justo en el inicio", 1_000_000, 1_200_000),
            0,
        );
        included.id = "e1".into();
        too_early.id = "e2".into();
        past.id = "e3".into();
        exactly_from.id = "e4".into();

        let events = vec![included, no_reminder, too_early, past, exactly_from];
        let got = upcoming_reminders(&events, 1_000_000, 2_000_000);
        let ids: Vec<&str> = got.iter().map(|r| r.event_id.as_str()).collect();
        let mut expected = vec!["e1", "e4"];
        expected.sort();
        let mut sorted_ids = ids.clone();
        sorted_ids.sort();
        assert_eq!(sorted_ids, expected);
        let dentista = got.iter().find(|r| r.event_id == "e1").unwrap();
        assert_eq!(dentista.title, "Dentista");
        assert_eq!(dentista.at_ms, 1_200_000);
        let justo = got.iter().find(|r| r.event_id == "e4").unwrap();
        assert_eq!(justo.at_ms, 1_000_000);
        // El aviso de las 00:00 no entra porque el rango es [from, to).
        assert_eq!(upcoming_reminders(&events, 1_000_001, 2_000_000).len(), 1);
    }

    #[test]
    fn aviso_antes_del_inicio_con_inicio_tras_el_fin_del_rango() {
        // Inicio 100 s después de `to` con recordatorio de 2 min: el aviso cae en `from`.
        let mut event = with_reminder(CalendarEvent::new("Reunión", 1_120_000, 2_000_000), 2);
        event.id = "e1".into();
        let got = upcoming_reminders(&[event.clone()], 1_000_000, 1_020_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].at_ms, 1_000_000);
        assert!(upcoming_reminders(&[event], 1_000_001, 1_020_000).is_empty());
        // Un aviso en el límite superior exclusivo no se incluye.
        let ev = with_reminder(CalendarEvent::new("Borde", 1_000_000, 1_100_000), 0);
        assert!(upcoming_reminders(&[ev], 900_000, 1_000_000).is_empty());
    }

    #[test]
    fn ordena_por_hora_de_aviso() {
        let mut tarde = with_reminder(CalendarEvent::new("Tarde", 1_500_000, 1_600_000), 0);
        tarde.id = "b".into();
        let mut temprano = with_reminder(CalendarEvent::new("Temprano", 1_500_000, 1_600_000), 10);
        temprano.id = "a".into();
        let mut medio = with_reminder(CalendarEvent::new("Medio", 1_400_000, 1_500_000), 0);
        medio.id = "c".into();
        let got = upcoming_reminders(&[tarde, temprano, medio], 800_000, 2_000_000);
        assert_eq!(
            got.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
            vec!["Temprano", "Medio", "Tarde"]
        );
        assert_eq!(got[0].at_ms, 900_000);
        assert_eq!(got[1].at_ms, 1_400_000);
        assert_eq!(got[2].at_ms, 1_500_000);
    }

    #[test]
    fn recurrentes_generan_un_aviso_por_ocurrencia() {
        let start = local(2026, 1, 10, 9, 0);
        let mut event = with_reminder(CalendarEvent::new("Diaria", start, start + 30 * 60_000), 10);
        event.rrule = Some("FREQ=DAILY;COUNT=3".into());
        event.id = "e-rec".into();
        let events = vec![event.clone()];

        // Ventana amplia de 4 días: deben salir las 3 ocurrencias con su aviso.
        let from = local(2026, 1, 9, 0, 0);
        let to = local(2026, 1, 14, 0, 0);
        let got = upcoming_reminders(&events, from, to);
        let occurrences = expand_event(&event, from, to);
        assert_eq!(got.len(), 3);
        assert_eq!(occurrences.len(), 3);
        for (reminder, occurrence) in got.iter().zip(occurrences.iter()) {
            assert_eq!(reminder.event_id, "e-rec");
            assert_eq!(reminder.title, "Diaria");
            assert_eq!(reminder.at_ms, occurrence.start - 10 * 60_000);
        }
        assert!(got.windows(2).all(|pair| pair[0].at_ms <= pair[1].at_ms));

        // Ventana de un minuto alrededor del segundo aviso: solo esa ocurrencia.
        let second_at = got[1].at_ms;
        let solo = upcoming_reminders(&events, second_at, second_at + 60_000);
        assert_eq!(solo.len(), 1);
        assert_eq!(solo[0].at_ms, second_at);
        // El aviso ya pasado no se repite.
        assert!(upcoming_reminders(&events, second_at + 1, second_at + 59_999).is_empty());
    }

    #[test]
    fn recurrente_sin_recordatorio_se_ignora() {
        let start = local(2026, 1, 10, 9, 0);
        let mut event = CalendarEvent::new("Sin aviso", start, start + 60_000);
        event.rrule = Some("FREQ=DAILY;COUNT=5".into());
        let from = local(2026, 1, 9, 0, 0);
        let to = local(2026, 1, 20, 0, 0);
        assert!(upcoming_reminders(&[event], from, to).is_empty());
        // Un rango vacío o invertido no devuelve nada.
        let with = with_reminder(CalendarEvent::new("X", start, start + 60_000), 0);
        assert!(upcoming_reminders(std::slice::from_ref(&with), from, from).is_empty());
        assert!(upcoming_reminders(&[with], to, from).is_empty());
    }

    #[test]
    fn recordatorio_con_start_saturado_no_panica() {
        let mut event = with_reminder(
            CalendarEvent::new("Borde", i64::MAX / 2, i64::MAX),
            u32::MAX,
        );
        event.id = "e".into();
        assert!(upcoming_reminders(&[event], 0, 1_000).is_empty());
    }
}
