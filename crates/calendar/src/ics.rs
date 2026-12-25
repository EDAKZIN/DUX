//! ICS basico (RFC 5545): lectura tolerante y escritura de VEVENT con VALARM.
//!
//! Limitaciones conocidas:
//! - `TZID` distinto de UTC/GMT se interpreta como hora local del sistema (no hay base de zonas).
//! - Las recurrencias se guardan como texto en `rrule` y se interpretan en `recurrence`.
//! - Las fechas con `Z` se escriben en UTC; los eventos de dia completo, como fecha local.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};

use crate::model::{CalendarEvent, EventSource, MS_PER_DAY, MS_PER_MINUTE};
use crate::next_id;
use crate::time::{
    local_day_bounds, local_midnight_ms, local_to_ms, ms_to_local, ms_to_utc, utc_to_ms,
};

/// Parsea un ICS y devuelve sus VEVENT con `DTSTART` valido. Nunca entra en panico:
/// las lineas o eventos invalidos se ignoran.
pub fn parse_ics(text: &str) -> Vec<CalendarEvent> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines = unfold_lines(text);
    let mut events = Vec::new();
    let mut used_ids = HashSet::new();
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<Builder> = None;

    for line in &lines {
        let Some((name, params, value)) = parse_content_line(line) else {
            continue;
        };
        let top = stack.last().map(String::as_str);
        match name.as_str() {
            "BEGIN" => {
                let component = value.trim().to_ascii_uppercase();
                if component.is_empty() {
                    continue;
                }
                if component == "VEVENT" && current.is_none() {
                    current = Some(Builder::default());
                }
                stack.push(component);
            }
            "END" => {
                let component = value.trim().to_ascii_uppercase();
                let Some(position) = stack.iter().rposition(|open| *open == component) else {
                    continue;
                };
                let closes_event = stack[position] == "VEVENT";
                stack.truncate(position);
                if closes_event
                    && let Some(builder) = current.take()
                    && let Some(event) = builder.finish(&mut used_ids)
                {
                    events.push(event);
                }
            }
            _ => {
                let Some(builder) = current.as_mut() else {
                    continue;
                };
                if top == Some("VEVENT") {
                    apply_event_property(builder, &name, &params, &value);
                } else if top == Some("VALARM") && name == "TRIGGER" {
                    apply_trigger(builder, &params, &value);
                }
            }
        }
    }
    // Un VEVENT sin END:VEVENT al final del archivo se rescata igualmente.
    if let Some(builder) = current
        && let Some(event) = builder.finish(&mut used_ids)
    {
        events.push(event);
    }
    events
}

#[derive(Default)]
struct Builder {
    uid: Option<String>,
    title: String,
    description: String,
    location: String,
    start: Option<(i64, bool)>,
    end: Option<(i64, bool)>,
    duration_ms: Option<i64>,
    rrule: Option<String>,
    reminder_minutes_before: Option<u32>,
}

impl Builder {
    fn finish(self, used_ids: &mut HashSet<String>) -> Option<CalendarEvent> {
        let (start_ms, start_all_day) = self.start?;
        let all_day = start_all_day || self.end.is_some_and(|(_, date_only)| date_only);
        let end_ms = if let Some((end, _)) = self.end {
            end
        } else if let Some(duration) = self.duration_ms {
            start_ms.saturating_add(duration)
        } else if all_day {
            local_day_bounds(start_ms).1
        } else {
            start_ms
        };
        let end_ms = end_ms.max(start_ms);
        let uuid = self
            .uid
            .map(|uid| uid.trim().to_string())
            .filter(|uid| !uid.is_empty());
        let id = match uuid {
            Some(uid) if !used_ids.contains(&uid) => uid,
            _ => next_id('e', start_ms, |candidate| used_ids.contains(candidate)),
        };
        used_ids.insert(id.clone());
        Some(CalendarEvent {
            id,
            title: self.title,
            description: self.description,
            location: self.location,
            start: start_ms,
            end: end_ms,
            all_day,
            color: None,
            reminder_minutes_before: self.reminder_minutes_before,
            rrule: self.rrule,
            source: EventSource::Ics,
        })
    }
}

fn apply_event_property(
    builder: &mut Builder,
    name: &str,
    params: &[(String, String)],
    value: &str,
) {
    match name {
        "DTSTART" => {
            if let Some(parsed) =
                parse_date_value(value, param(params, "VALUE"), param(params, "TZID"))
            {
                builder.start = Some(parsed);
            }
        }
        "DTEND" => {
            if let Some(parsed) =
                parse_date_value(value, param(params, "VALUE"), param(params, "TZID"))
            {
                builder.end = Some(parsed);
            }
        }
        "DURATION" => {
            builder.duration_ms = parse_duration_ms(value).filter(|ms| *ms >= 0);
        }
        "SUMMARY" => builder.title = unescape_text(value),
        "DESCRIPTION" => builder.description = unescape_text(value),
        "LOCATION" => builder.location = unescape_text(value),
        "UID" => builder.uid = Some(unescape_text(value.trim())),
        "RRULE" => {
            let rule = value.trim();
            if builder.rrule.is_none() && !rule.is_empty() {
                builder.rrule = Some(rule.to_ascii_uppercase());
            }
        }
        _ => {}
    }
}

fn apply_trigger(builder: &mut Builder, params: &[(String, String)], value: &str) {
    // Solo se admiten avisos relativos al inicio y anteriores al evento.
    if param(params, "RELATED").is_some_and(|v| v.eq_ignore_ascii_case("END")) {
        return;
    }
    if builder.reminder_minutes_before.is_some() {
        return;
    }
    let Some(ms) = parse_duration_ms(value) else {
        return;
    };
    // Se exige el signo menos explicito, de modo que `-PT0M` (aviso al inicio) tambien vale.
    if !value.trim().starts_with('-') {
        return;
    }
    let per_minute = MS_PER_MINUTE as u64;
    let minutes = (ms.unsigned_abs().saturating_add(per_minute - 1)) / per_minute;
    builder.reminder_minutes_before = Some(u32::try_from(minutes).unwrap_or(u32::MAX));
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// Despliega lineas plegadas (CRLF/LF/CR seguido de espacio o tabulador).
fn unfold_lines(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw in normalized.split('\n') {
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t'))
            && let Some(last) = lines.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        lines.push(raw.to_string());
    }
    lines
}

type Params = Vec<(String, String)>;

/// Separa `NOMBRE;PARAM=VALOR:valor` respetando comillas en los parametros.
fn parse_content_line(line: &str) -> Option<(String, Params, String)> {
    let mut in_quotes = false;
    let mut colon = None;
    for (index, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon = Some(index);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let head = &line[..colon];
    let value = &line[colon + 1..];
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let mut params = Vec::new();
    for part in parts {
        let Some((key, raw)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_uppercase();
        if key.is_empty() {
            continue;
        }
        let value = raw.trim().trim_matches('"').to_string();
        params.push((key, value));
    }
    Some((name, params, value.to_string()))
}

/// Interpreta una fecha/hora ICS: `YYYYMMDD` (todo el dia), `YYYYMMDDTHHMMSS` local
/// o `YYYYMMDDTHHMMSSZ` UTC. Devuelve `(ms, es_todo_el_dia)`.
pub(crate) fn parse_date_value(
    raw: &str,
    value_param: Option<&str>,
    tzid: Option<&str>,
) -> Option<(i64, bool)> {
    let raw = raw.trim();
    let force_date = value_param.is_some_and(|value| value.trim().eq_ignore_ascii_case("DATE"));
    if force_date || (raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit())) {
        let date = parse_compact_date(raw)?;
        return Some((local_midnight_ms(date), true));
    }
    let (core, has_z) = match raw.strip_suffix(['Z', 'z']) {
        Some(rest) => (rest, true),
        None => (raw, false),
    };
    if core.len() != 15 || !core.is_ascii() {
        return None;
    }
    if !core.as_bytes()[8].eq_ignore_ascii_case(&b'T') {
        return None;
    }
    let date = parse_compact_date(&core[..8])?;
    let time = parse_compact_time(&core[9..])?;
    let naive = date.and_time(time);
    let is_utc = has_z
        || tzid.is_some_and(|tz| {
            tz.trim().eq_ignore_ascii_case("UTC") || tz.trim().eq_ignore_ascii_case("GMT")
        });
    let ms = if is_utc {
        utc_to_ms(naive)
    } else {
        local_to_ms(naive)
    };
    Some((ms, false))
}

fn parse_compact_date(text: &str) -> Option<NaiveDate> {
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u32 = text[4..6].parse().ok()?;
    let day: u32 = text[6..8].parse().ok()?;
    NaiveDate::from_ymd_opt(year, month, day)
}

fn parse_compact_time(text: &str) -> Option<NaiveTime> {
    if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hour: u32 = text[0..2].parse().ok()?;
    let minute: u32 = text[2..4].parse().ok()?;
    // Se acepta el segundo 60 (intercalar) como 59.
    let second: u32 = text[4..6].parse().ok()?;
    NaiveTime::from_hms_opt(hour, minute, second.min(59))
}

/// Duracion ICS con signo (`-PT15M`, `P1D`, `PT1H30M`...) en milisegundos.
pub(crate) fn parse_duration_ms(value: &str) -> Option<i64> {
    let mut text = value.trim();
    if text.is_empty() {
        return None;
    }
    let mut sign: i64 = 1;
    if let Some(rest) = text.strip_prefix('-') {
        sign = -1;
        text = rest;
    } else if let Some(rest) = text.strip_prefix('+') {
        text = rest;
    }
    let upper = text.to_ascii_uppercase();
    let body = upper.strip_prefix('P')?;
    if body.is_empty() {
        return None;
    }
    let mut total: i64 = 0;
    let mut in_time = false;
    let mut number: i64 = 0;
    let mut has_number = false;
    let mut units = 0u32;
    for ch in body.chars() {
        if ch == 'T' {
            if has_number || in_time {
                return None;
            }
            in_time = true;
            continue;
        }
        if let Some(digit) = ch.to_digit(10) {
            number = number.checked_mul(10)?.checked_add(i64::from(digit))?;
            has_number = true;
            continue;
        }
        if !has_number {
            return None;
        }
        let unit_ms: i64 = match (ch, in_time) {
            ('W', _) => 7 * MS_PER_DAY,
            ('D', _) => MS_PER_DAY,
            ('H', true) => 3_600_000,
            ('M', true) => MS_PER_MINUTE,
            ('S', true) => 1_000,
            _ => return None,
        };
        total = total.checked_add(number.checked_mul(unit_ms)?)?;
        number = 0;
        has_number = false;
        units += 1;
    }
    if has_number || units == 0 {
        return None;
    }
    if sign < 0 {
        total.checked_neg()
    } else {
        Some(total)
    }
}

fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(',') => out.push(','),
            Some(';') => out.push(';'),
            Some('\\') => out.push('\\'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn escape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '\n' => out.push_str("\\n"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Genera un VCALENDAR con todos los eventos. Las lineas se pliegan a 75 octetos y
/// terminan en CRLF. `DTSTAMP` usa el inicio del evento (funcion pura y determinista).
pub fn to_ics(events: &[CalendarEvent]) -> String {
    let mut out = String::new();
    push_line(&mut out, "BEGIN:VCALENDAR");
    push_line(&mut out, "VERSION:2.0");
    push_line(&mut out, "PRODID:-//DUX//Calendar//ES");
    push_line(&mut out, "CALSCALE:GREGORIAN");
    for event in events {
        write_event(&mut out, event);
    }
    push_line(&mut out, "END:VCALENDAR");
    out
}

fn write_event(out: &mut String, event: &CalendarEvent) {
    let (start_line, end_line) = if event.all_day {
        let start_date = ms_to_local(event.start).date();
        let mut end_date = ms_to_local(event.end).date();
        if event.end <= event.start || end_date <= start_date {
            end_date = start_date.succ_opt().unwrap_or(start_date);
        }
        (
            format!("DTSTART;VALUE=DATE:{}", format_date(start_date)),
            format!("DTEND;VALUE=DATE:{}", format_date(end_date)),
        )
    } else {
        (
            format!("DTSTART:{}", format_utc(event.start)),
            format!("DTEND:{}", format_utc(event.end.max(event.start))),
        )
    };
    push_line(out, "BEGIN:VEVENT");
    push_line(out, &format!("UID:{}", escape_text(&event.id)));
    push_line(out, &format!("DTSTAMP:{}", format_utc(event.start)));
    push_line(out, &start_line);
    push_line(out, &end_line);
    push_line(out, &format!("SUMMARY:{}", escape_text(&event.title)));
    if !event.description.is_empty() {
        push_line(
            out,
            &format!("DESCRIPTION:{}", escape_text(&event.description)),
        );
    }
    if !event.location.is_empty() {
        push_line(out, &format!("LOCATION:{}", escape_text(&event.location)));
    }
    if let Some(rule) = &event.rrule {
        let rule = rule
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if !rule.is_empty() {
            push_line(out, &format!("RRULE:{rule}"));
        }
    }
    if let Some(minutes) = event.reminder_minutes_before {
        push_line(out, "BEGIN:VALARM");
        push_line(out, "ACTION:DISPLAY");
        let label = if event.title.trim().is_empty() {
            "DUX"
        } else {
            event.title.trim()
        };
        push_line(out, &format!("DESCRIPTION:{}", escape_text(label)));
        push_line(out, &format!("TRIGGER:-PT{minutes}M"));
        push_line(out, "END:VALARM");
    }
    push_line(out, "END:VEVENT");
}

fn format_date(date: NaiveDate) -> String {
    date.format("%Y%m%d").to_string()
}

fn format_utc(ms: i64) -> String {
    let naive = ms_to_utc(ms).unwrap_or_else(|| DateTime::<Utc>::UNIX_EPOCH.naive_utc());
    naive.format("%Y%m%dT%H%M%SZ").to_string()
}

/// Anade una linea CRLF plegada a 75 octetos como maximo sin partir caracteres UTF-8.
fn push_line(out: &mut String, line: &str) {
    if line.is_empty() {
        out.push_str("\r\n");
        return;
    }
    let mut rest = line;
    let mut first = true;
    while !rest.is_empty() {
        let limit = if first { 75 } else { 74 };
        let mut take = rest.len().min(limit);
        while take < rest.len() && !rest.is_char_boundary(take) {
            take -= 1;
        }
        if !first {
            out.push(' ');
        }
        out.push_str(&rest[..take]);
        out.push_str("\r\n");
        rest = &rest[take..];
        first = false;
    }
}

#[cfg(test)]
#[path = "../tests/unit/ics_tests.rs"]
mod tests;
