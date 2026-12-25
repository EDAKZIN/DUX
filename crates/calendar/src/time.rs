//! Conversion entre milisegundos Unix y hora local/UTC, y limites del dia local.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

/// Hora local de pared a milisegundos Unix. En horas ambiguas usa la primera;
/// en horas inexistentes (cambio de horario) interpreta la hora como UTC.
pub(crate) fn local_to_ms(naive: NaiveDateTime) -> i64 {
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => dt.timestamp_millis(),
        chrono::LocalResult::Ambiguous(first, _) => first.timestamp_millis(),
        chrono::LocalResult::None => naive.and_utc().timestamp_millis(),
    }
}

/// Milisegundos Unix a hora local de pared (fuera de rango cae al 1-1-1970).
pub(crate) fn ms_to_local(ms: i64) -> NaiveDateTime {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
        .with_timezone(&Local)
        .naive_local()
}

/// Hora UTC de pared a milisegundos Unix.
pub(crate) fn utc_to_ms(naive: NaiveDateTime) -> i64 {
    naive.and_utc().timestamp_millis()
}

/// Milisegundos Unix a hora UTC de pared; `None` si esta fuera del rango de chrono.
pub(crate) fn ms_to_utc(ms: i64) -> Option<NaiveDateTime> {
    DateTime::<Utc>::from_timestamp_millis(ms).map(|dt| dt.naive_utc())
}

/// Medianoche local de una fecha en milisegundos Unix.
pub(crate) fn local_midnight_ms(date: NaiveDate) -> i64 {
    local_to_ms(date.and_time(NaiveTime::MIN))
}

/// Inicio y fin (exclusivo) del dia local que contiene `day_ms`, en milisegundos Unix.
pub fn local_day_bounds(day_ms: i64) -> (i64, i64) {
    let date = ms_to_local(day_ms).date();
    let start = local_midnight_ms(date);
    let end = match date.succ_opt() {
        Some(next) => local_midnight_ms(next),
        None => start.saturating_add(crate::model::MS_PER_DAY),
    };
    (start, end)
}

/// Indica si el intervalo `[start, end)` se solapa con `[range_start, range_end)`.
/// Los eventos de duracion cero cuentan si su instante cae en el rango.
pub(crate) fn overlaps(start: i64, end: i64, range_start: i64, range_end: i64) -> bool {
    if range_end <= range_start {
        return false;
    }
    if end > start {
        end > range_start && start < range_end
    } else {
        start >= range_start && start < range_end
    }
}
