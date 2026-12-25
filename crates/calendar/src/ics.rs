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
mod tests {
    use super::*;
    use crate::time::local_day_bounds;
    use chrono::{NaiveDate, NaiveDateTime};

    fn utc_ms(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, s)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }

    fn local_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        let naive: NaiveDateTime = NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap();
        local_to_ms(naive)
    }

    const SAMPLE_ICS: &str = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "PRODID:-//Ejemplo//Calendario//ES\r\n",
        "BEGIN:VTIMEZONE\r\n",
        "TZID:Europe/Madrid\r\n",
        "BEGIN:STANDARD\r\n",
        "DTSTART:19701025T030000\r\n",
        "END:STANDARD\r\n",
        "END:VTIMEZONE\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:reunion-semanal@ejemplo\r\n",
        "DTSTART:20260105T090000Z\r\n",
        "DTEND:20260105T100000Z\r\n",
        "RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR;COUNT=4\r\n",
        "SUMMARY:Reunion semanal\\, equipo de\r\n",
        "  desarrollo\r\n",
        "DESCRIPTION:Linea uno\\nLinea dos\\; con punto y coma\r\n",
        "LOCATION:Sala A\r\n",
        "BEGIN:VALARM\r\n",
        "ACTION:DISPLAY\r\n",
        "TRIGGER:-PT15M\r\n",
        "END:VALARM\r\n",
        "END:VEVENT\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:festivo-2026\r\n",
        "DTSTART;VALUE=DATE:20261225\r\n",
        "DTEND;VALUE=DATE:20261226\r\n",
        "SUMMARY:Navidad\r\n",
        "END:VEVENT\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:curso-2026\r\n",
        "DTSTART:20260210T150000Z\r\n",
        "DURATION:PT1H30M\r\n",
        "SUMMARY:Curso de Rust\r\n",
        "LOCATION:Aula 2\r\n",
        "BEGIN:VALARM\r\n",
        "ACTION:DISPLAY\r\n",
        "TRIGGER:-PT60M\r\n",
        "END:VALARM\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n",
    );

    #[test]
    fn ejemplo_con_tres_eventos_y_recurrencia_semanal() {
        let events = parse_ics(SAMPLE_ICS);
        assert_eq!(events.len(), 3);

        let first = &events[0];
        assert_eq!(first.id, "reunion-semanal@ejemplo");
        assert_eq!(first.title, "Reunion semanal, equipo de desarrollo");
        assert_eq!(first.description, "Linea uno\nLinea dos; con punto y coma");
        assert_eq!(first.location, "Sala A");
        assert_eq!(first.start, utc_ms(2026, 1, 5, 9, 0, 0));
        assert_eq!(first.end, utc_ms(2026, 1, 5, 10, 0, 0));
        assert!(!first.all_day);
        assert_eq!(
            first.rrule.as_deref(),
            Some("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR;COUNT=4")
        );
        assert_eq!(first.reminder_minutes_before, Some(15));
        assert_eq!(first.source, EventSource::Ics);
        assert_eq!(first.color, None);

        let second = &events[1];
        assert_eq!(second.id, "festivo-2026");
        assert_eq!(second.title, "Navidad");
        assert!(second.all_day);
        let start = local_midnight_ms(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
        let end = local_midnight_ms(NaiveDate::from_ymd_opt(2026, 12, 26).unwrap());
        assert_eq!(second.start, start);
        assert_eq!(second.end, end);
        assert_eq!(second.reminder_minutes_before, None);

        let third = &events[2];
        assert_eq!(third.id, "curso-2026");
        assert_eq!(third.start, utc_ms(2026, 2, 10, 15, 0, 0));
        assert_eq!(third.end, utc_ms(2026, 2, 10, 16, 30, 0));
        assert_eq!(third.reminder_minutes_before, Some(60));
        assert!(!third.all_day);
        assert_eq!(third.rrule, None);
    }

    #[test]
    fn fechas_locales_tzid_y_todo_el_dia_sin_fin() {
        let ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART;TZID=America/New_York:20260301T080000\r\n",
            "DTEND;TZID=America/New_York:20260301T090000\r\n",
            "SUMMARY:Local\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART;TZID=UTC:20260301T080000\r\n",
            "DTEND:20260301T090000Z\r\n",
            "SUMMARY:Utc\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART;VALUE=DATE:20260401\r\n",
            "SUMMARY:Un dia\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        );
        let events = parse_ics(ics);
        assert_eq!(events.len(), 3);
        // Sin base de zonas, TZID se interpreta como hora local del sistema.
        assert_eq!(events[0].start, local_ms(2026, 3, 1, 8, 0));
        assert_eq!(events[0].end, local_ms(2026, 3, 1, 9, 0));
        assert_eq!(events[1].start, utc_ms(2026, 3, 1, 8, 0, 0));
        assert_eq!(events[1].end, utc_ms(2026, 3, 1, 9, 0, 0));
        assert!(events[2].all_day);
        let start = local_midnight_ms(NaiveDate::from_ymd_opt(2026, 4, 1).unwrap());
        assert_eq!(events[2].start, start);
        assert_eq!(events[2].end, local_day_bounds(start).1);
    }

    #[test]
    fn entrada_rara_no_entra_en_panico() {
        let weird = [
            "",
            "\r\n\r\n",
            "sin dos puntos\r\n",
            "BEGIN:VEVENT\r\nEND:VEVENT\r\n",
            "END:VEVENT\r\nBEGIN:VALARM\r\nEND:VALARM\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20261340T250000Z\r\nSUMMARY:Mala fecha\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nDTSTART:áéíóúT123456Z\r\nDTEND:-\r\nDURATION:P\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nDURATION:PT\r\nRRULE:\r\nSUMMARY:\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nBEGIN:VALARM\r\nTRIGGER:+PT5M\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nBEGIN:VALARM\r\nTRIGGER:-PT30M\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nBEGIN:VALARM\r\nTRIGGER;RELATED=END:-PT10M\r\n",
            "BEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nBEGIN:VALARM\r\nTRIGGER:-P1DT2H\r\n",
        ];
        // Ninguna de estas entradas debe provocar panico; el resultado es arbitrario pero valido.
        for text in weird {
            let events = parse_ics(text);
            for event in events {
                assert!(event.end >= event.start);
            }
        }
        // El VEVENT sin cerrar se rescata al llegar al final.
        let salvaged = parse_ics("BEGIN:VEVENT\r\nDTSTART:20260101T100000Z\r\nSUMMARY:Abierto\r\n");
        assert_eq!(salvaged.len(), 1);
        assert_eq!(salvaged[0].title, "Abierto");
        // TRIGGER positivo o relativo al fin se ignoran; el negativo vale.
        assert_eq!(parse_ics(weird[8])[0].reminder_minutes_before, None);
        assert_eq!(parse_ics(weird[9])[0].reminder_minutes_before, Some(30));
        assert_eq!(parse_ics(weird[10])[0].reminder_minutes_before, None);
        // TRIGGER:-P1DT2H = 26 horas = 1560 minutos.
        assert_eq!(parse_ics(weird[11])[0].reminder_minutes_before, Some(1560));

        // Un aviso al inicio (-PT0M) se conserva y sobrevive a la ida y vuelta.
        let mut instant = CalendarEvent::new("Ya", 1_000, 2_000);
        instant.reminder_minutes_before = Some(0);
        let back = parse_ics(&to_ics(&[instant]));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].reminder_minutes_before, Some(0));
    }

    #[test]
    fn uids_repetidos_o_ausentes_generan_ids_unicos() {
        let ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:repetido\r\n",
            "DTSTART:20260101T100000Z\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:repetido\r\n",
            "DTSTART:20260102T100000Z\r\n",
            "END:VEVENT\r\n",
            "BEGIN:VEVENT\r\n",
            "DTSTART:20260103T100000Z\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n",
        );
        let events = parse_ics(ics);
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].id, "repetido");
        assert_ne!(events[1].id, "repetido");
        assert!(events[2].id.starts_with('e'));
        let unique: HashSet<&String> = events.iter().map(|event| &event.id).collect();
        assert_eq!(unique.len(), 3);
    }

    #[test]
    fn duraciones_y_plegado() {
        assert_eq!(parse_duration_ms("PT15M"), Some(15 * 60_000));
        assert_eq!(parse_duration_ms("-PT15M"), Some(-15 * 60_000));
        assert_eq!(parse_duration_ms("PT1H30M"), Some(90 * 60_000));
        assert_eq!(parse_duration_ms("P1D"), Some(86_400_000));
        assert_eq!(parse_duration_ms("P1W"), Some(7 * 86_400_000));
        assert_eq!(
            parse_duration_ms("P1DT2H3M4S"),
            Some(86_400_000 + 2 * 3_600_000 + 3 * 60_000 + 4_000)
        );
        assert_eq!(parse_duration_ms("PT0S"), Some(0));
        assert_eq!(parse_duration_ms(""), None);
        assert_eq!(parse_duration_ms("P"), None);
        assert_eq!(parse_duration_ms("PT"), None);
        assert_eq!(parse_duration_ms("P1M"), None);
        assert_eq!(parse_duration_ms("15M"), None);

        let folded = "SUMMARY:hola\r\n\tmundo\r\nLOCATION:a \r\n b\r\n";
        let lines = unfold_lines(folded);
        assert_eq!(lines[0], "SUMMARY:holamundo");
        assert_eq!(lines[1], "LOCATION:a b");
    }

    #[test]
    fn ida_y_vuelta_con_plegado_y_escapes() {
        let mut timed = CalendarEvent::new(
            "Revision, cita; importante",
            utc_ms(2026, 5, 4, 12, 0, 0),
            utc_ms(2026, 5, 4, 12, 45, 0),
        );
        timed.description = "Primera linea\nSegunda con \\ barra y ; punto".into();
        timed.location = "Sala 1, piso 2".into();
        timed.reminder_minutes_before = Some(30);
        timed.rrule = Some("freq=weekly;byday=MO,WE;count=6".into());

        let all_start = local_midnight_ms(NaiveDate::from_ymd_opt(2026, 7, 1).unwrap());
        let all_end = local_midnight_ms(NaiveDate::from_ymd_opt(2026, 7, 5).unwrap());
        let mut all_day = CalendarEvent::new("Vacaciones, playa", all_start, all_end);
        all_day.all_day = true;
        all_day.description = "x".repeat(200);

        let ics = to_ics(&[timed.clone(), all_day.clone()]);
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        for physical in ics.trim_end_matches("\r\n").split("\r\n") {
            assert!(physical.len() <= 75, "linea demasiado larga: {physical}");
        }

        let parsed = parse_ics(&ics);
        assert_eq!(parsed.len(), 2);
        let back = &parsed[0];
        assert_eq!(back.id, timed.id);
        assert_eq!(back.title, timed.title);
        assert_eq!(back.description, timed.description);
        assert_eq!(back.location, timed.location);
        assert_eq!(back.start, timed.start);
        assert_eq!(back.end, timed.end);
        assert!(!back.all_day);
        assert_eq!(back.reminder_minutes_before, Some(30));
        assert_eq!(
            back.rrule.as_deref(),
            Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=6")
        );

        let back_all = &parsed[1];
        assert_eq!(back_all.id, all_day.id);
        assert_eq!(back_all.title, all_day.title);
        assert_eq!(back_all.description, all_day.description);
        assert_eq!(back_all.start, all_day.start);
        assert_eq!(back_all.end, all_day.end);
        assert!(back_all.all_day);
        assert_eq!(back_all.reminder_minutes_before, None);
        assert_eq!(back_all.source, EventSource::Ics);
    }
}
