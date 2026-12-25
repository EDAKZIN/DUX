//! Expansion de recurrencias simples (FREQ=DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT,
//! UNTIL, BYDAY para WEEKLY). Las reglas se interpretan en hora local de pared para
//! conservar la hora al cambiar el horario de verano. Hay topes duros de iteraciones
//! y de ocurrencias para evitar bucles infinitos.

use chrono::{Datelike, Days, Months, NaiveDateTime, Weekday};

use crate::ics::parse_date_value;
use crate::model::{CalendarEvent, Occurrence};
use crate::time::{local_day_bounds, local_to_ms, ms_to_local, overlaps};

/// Maximo de candidatos que se generan por regla (incluye los anteriores al rango).
const MAX_ITERATIONS: usize = 100_000;
/// Maximo de ocurrencias devueltas por evento.
const MAX_OCCURRENCES: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    freq: Freq,
    interval: u32,
    count: Option<u32>,
    until_ms: Option<i64>,
    byday: Vec<Weekday>,
}

fn parse_weekday(text: &str) -> Option<Weekday> {
    match text.to_ascii_uppercase().as_str() {
        "MO" => Some(Weekday::Mon),
        "TU" => Some(Weekday::Tue),
        "WE" => Some(Weekday::Wed),
        "TH" => Some(Weekday::Thu),
        "FR" => Some(Weekday::Fri),
        "SA" => Some(Weekday::Sat),
        "SU" => Some(Weekday::Sun),
        _ => None,
    }
}

fn parse_until(value: &str) -> Option<i64> {
    let raw = value.trim();
    if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        // UNTIL con fecha sola incluye el dia completo.
        let (start_ms, _) = parse_date_value(raw, Some("DATE"), None)?;
        let (_, day_end) = local_day_bounds(start_ms);
        return Some(day_end.saturating_sub(1));
    }
    let (ms, _) = parse_date_value(raw, None, None)?;
    Some(ms)
}

fn parse_rule(rrule: &str) -> Option<Rule> {
    let mut freq = None;
    let mut interval = 1u32;
    let mut count = None;
    let mut until_ms = None;
    let mut byday: Vec<Weekday> = Vec::new();

    for part in rrule.split(';') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_uppercase();
        let value = value.trim();
        match key.as_str() {
            "FREQ" => {
                freq = match value.to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Freq::Daily),
                    "WEEKLY" => Some(Freq::Weekly),
                    "MONTHLY" => Some(Freq::Monthly),
                    "YEARLY" => Some(Freq::Yearly),
                    _ => return None,
                };
            }
            "INTERVAL" => {
                if let Ok(parsed) = value.parse::<u32>()
                    && parsed >= 1
                {
                    interval = parsed.min(1_000_000);
                }
            }
            "COUNT" => {
                if let Ok(parsed) = value.parse::<u32>()
                    && parsed >= 1
                {
                    count = Some(parsed);
                }
            }
            "UNTIL" => until_ms = parse_until(value),
            "BYDAY" => {
                for day in value.split(',') {
                    if let Some(weekday) = parse_weekday(day.trim())
                        && !byday.contains(&weekday)
                    {
                        byday.push(weekday);
                    }
                }
                byday.sort_by_key(|day| day.num_days_from_monday());
            }
            _ => {}
        }
    }
    Some(Rule {
        freq: freq?,
        interval,
        count,
        until_ms,
        byday,
    })
}

fn stopped(rule: &Rule, dt: NaiveDateTime, range_end: i64) -> bool {
    let ms = local_to_ms(dt);
    rule.until_ms.is_some_and(|until| ms > until) || ms >= range_end
}

/// Genera inicios de ocurrencia en hora local, en orden ascendente y acotados.
fn generate(rule: &Rule, start_local: NaiveDateTime, range_end: i64) -> Vec<NaiveDateTime> {
    let limit = rule
        .count
        .map_or(MAX_ITERATIONS, |count| (count as usize).min(MAX_ITERATIONS));
    let interval = u64::from(rule.interval.max(1));
    let mut out: Vec<NaiveDateTime> = Vec::new();
    let mut iterations = 0usize;
    let orig_date = start_local.date();
    let orig_time = start_local.time();

    match rule.freq {
        Freq::Daily => {
            while iterations < MAX_ITERATIONS && out.len() < limit {
                let Some(days) = (iterations as u64).checked_mul(interval) else {
                    break;
                };
                let Some(dt) = start_local.checked_add_days(Days::new(days)) else {
                    break;
                };
                iterations += 1;
                if stopped(rule, dt, range_end) {
                    break;
                }
                out.push(dt);
            }
        }
        Freq::Weekly => {
            let weekly_days: Vec<Weekday> = if rule.byday.is_empty() {
                vec![orig_date.weekday()]
            } else {
                rule.byday.clone()
            };
            let offset = u64::from(orig_date.weekday().num_days_from_monday());
            let Some(week_start) = orig_date.checked_sub_days(Days::new(offset)) else {
                return out;
            };
            let mut week = 0u64;
            'weeks: while iterations < MAX_ITERATIONS && out.len() < limit {
                let Some(days) = week
                    .checked_mul(7)
                    .and_then(|days| days.checked_mul(interval))
                else {
                    break;
                };
                let Some(base) = week_start.checked_add_days(Days::new(days)) else {
                    break;
                };
                for weekday in &weekly_days {
                    let Some(date) =
                        base.checked_add_days(Days::new(u64::from(weekday.num_days_from_monday())))
                    else {
                        break 'weeks;
                    };
                    if date < orig_date {
                        continue;
                    }
                    if iterations >= MAX_ITERATIONS || out.len() >= limit {
                        break 'weeks;
                    }
                    iterations += 1;
                    let dt = date.and_time(orig_time);
                    if stopped(rule, dt, range_end) {
                        break 'weeks;
                    }
                    out.push(dt);
                }
                let Some(next) = week.checked_add(1) else {
                    break;
                };
                week = next;
            }
        }
        Freq::Monthly => {
            while iterations < MAX_ITERATIONS && out.len() < limit {
                let Some(months) = u32::try_from(iterations)
                    .ok()
                    .and_then(|n| n.checked_mul(rule.interval))
                else {
                    break;
                };
                let Some(dt) = start_local.checked_add_months(Months::new(months)) else {
                    break;
                };
                iterations += 1;
                if stopped(rule, dt, range_end) {
                    break;
                }
                out.push(dt);
            }
        }
        Freq::Yearly => {
            while iterations < MAX_ITERATIONS && out.len() < limit {
                let Some(months) = u32::try_from(iterations)
                    .ok()
                    .and_then(|n| n.checked_mul(rule.interval))
                    .and_then(|months| months.checked_mul(12))
                else {
                    break;
                };
                let Some(dt) = start_local.checked_add_months(Months::new(months)) else {
                    break;
                };
                iterations += 1;
                if stopped(rule, dt, range_end) {
                    break;
                }
                out.push(dt);
            }
        }
    }
    out
}

/// Expande un evento dentro de `[range_start, range_end)`. Sin `rrule` valida devuelve
/// el evento como una sola ocurrencia si se solapa con el rango.
pub fn expand_event(event: &CalendarEvent, range_start: i64, range_end: i64) -> Vec<Occurrence> {
    if range_end <= range_start {
        return Vec::new();
    }
    let parsed = event
        .rrule
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .and_then(parse_rule);
    let Some(rule) = parsed else {
        return if overlaps(event.start, event.end, range_start, range_end) {
            vec![Occurrence {
                event_id: event.id.clone(),
                start: event.start,
                end: event.end,
                all_day: event.all_day,
            }]
        } else {
            Vec::new()
        };
    };

    let duration_ms = event.duration_ms();
    // En eventos de dia completo la duracion se cuenta en dias locales.
    let all_day_days: i64 = if event.all_day {
        let start_date = ms_to_local(event.start).date();
        let end_date = ms_to_local(event.end).date();
        end_date.signed_duration_since(start_date).num_days().max(1)
    } else {
        0
    };

    let mut occurrences = Vec::new();
    for dt in generate(&rule, ms_to_local(event.start), range_end) {
        if occurrences.len() >= MAX_OCCURRENCES {
            break;
        }
        let start_ms = local_to_ms(dt);
        let end_ms = if all_day_days > 0 {
            match dt.date().checked_add_days(Days::new(all_day_days as u64)) {
                Some(date) => local_to_ms(date.and_time(dt.time())),
                None => start_ms.saturating_add(duration_ms),
            }
        } else {
            start_ms.saturating_add(duration_ms)
        };
        if overlaps(start_ms, end_ms, range_start, range_end) {
            occurrences.push(Occurrence {
                event_id: event.id.clone(),
                start: start_ms,
                end: end_ms,
                all_day: event.all_day,
            });
        }
    }
    occurrences
}

/// Expande varios eventos (sueltos y recurrentes) en el rango, ordenados por inicio,
/// fin e id, sin ocurrencias duplicadas.
pub fn expand_range(events: &[CalendarEvent], range_start: i64, range_end: i64) -> Vec<Occurrence> {
    let mut all: Vec<Occurrence> = events
        .iter()
        .flat_map(|event| expand_event(event, range_start, range_end))
        .collect();
    all.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| a.end.cmp(&b.end))
            .then_with(|| a.event_id.cmp(&b.event_id))
    });
    all.dedup();
    all
}

#[cfg(test)]
#[path = "../tests/unit/recurrence_tests.rs"]
mod tests;
