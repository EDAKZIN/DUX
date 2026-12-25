//! Parser de fechas y horas naturales en español e inglés.
//!
//! Reglas de resolución (sin zona horaria, sobre `NaiveDateTime`):
//! - Una fecha sin hora resuelve a medianoche (00:00:00).
//! - Una hora sin fecha usa hoy si aún no ha pasado (o coincide con `now`); si ya pasó, mañana.
//! - `DD/MM` y `25 de diciembre` sin año usan la próxima ocurrencia a partir de hoy (hoy incluido).
//! - Un día de la semana sin modificador es el próximo con ese día (hoy incluido); con hora, si es
//!   hoy y la hora ya pasó, pasa a la semana siguiente. `next`/`próximo` fuerza la semana siguiente
//!   cuando coincide con hoy; `este`/`this` mantiene hoy aunque la hora haya pasado.
//! - `en N minutos/horas` suma exacto a `now`; `en N días/semanas/meses/años` conserva la hora de
//!   `now` salvo que se indique una hora explícita.
//! - Cualquier texto no reconocido (residuo) hace que `parse` devuelva `None`.

use chrono::{Datelike, Days, Duration, Months, NaiveDate, NaiveDateTime, NaiveTime};

const FILLER: &[&str] = &[
    "a", "al", "el", "la", "las", "los", "de", "del", "on", "the", "at", "y", "and",
];

/// Interpreta `text` como fecha/hora relativa a `now`.
pub fn parse(text: &str, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let tokens: Vec<String> = normalize(text)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let mut used = vec![false; tokens.len()];
    let time = scan_time(&tokens, &mut used).ok()?;
    let date = scan_date(&tokens, &mut used, now).ok()?;
    for (index, token) in tokens.iter().enumerate() {
        if !used[index] && !FILLER.contains(&token.as_str()) {
            return None;
        }
    }
    resolve(date, time, now)
}

/// Pasa a minúsculas, quita tildes/diéresis (la ñ pasa a n) y separa signos de puntuación.
fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let mapped = match lower {
            'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            ',' | ';' | '.' | '?' | '!' | '¿' | '¡' => ' ',
            other => other,
        };
        out.push(mapped);
    }
    out
}

fn digits(token: &str) -> Option<u32> {
    if token.is_empty() || token.len() > 9 || !token.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    token.parse().ok()
}

fn strip_ampm(word: &str) -> (&str, Option<bool>) {
    if let Some(core) = word.strip_suffix("am")
        && !core.is_empty()
        && core.starts_with(|c: char| c.is_ascii_digit())
    {
        return (core, Some(false));
    }
    if let Some(core) = word.strip_suffix("pm")
        && !core.is_empty()
        && core.starts_with(|c: char| c.is_ascii_digit())
    {
        return (core, Some(true));
    }
    (word, None)
}

fn ampm_word(token: &str) -> Option<bool> {
    match token {
        "am" => Some(false),
        "pm" => Some(true),
        _ => None,
    }
}

/// Parsea `HH`, `HH:MM`, `HH:MM:SS` (con sufijo `h` opcional) en formato de 24 horas.
fn parse_clock(core: &str) -> Option<(u32, u32, u32)> {
    let core = core.strip_suffix('h').unwrap_or(core);
    let parts: Vec<&str> = core.split(':').collect();
    let (hour, minute, second) = match parts.as_slice() {
        [h] => {
            if h.len() > 2 {
                return None;
            }
            (digits(h)?, 0, 0)
        }
        [h, m] => {
            if h.len() > 2 || m.is_empty() || m.len() > 2 {
                return None;
            }
            (digits(h)?, digits(m)?, 0)
        }
        [h, m, s] => {
            if h.len() > 2 || m.is_empty() || m.len() > 2 || s.is_empty() || s.len() > 2 {
                return None;
            }
            (digits(h)?, digits(m)?, digits(s)?)
        }
        _ => return None,
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

fn apply_ampm(hour: u32, pm: bool) -> Option<u32> {
    if !(1..=12).contains(&hour) {
        return None;
    }
    Some(match (pm, hour) {
        (true, 12) => 12,
        (true, h) => h + 12,
        (false, 12) => 0,
        (false, h) => h,
    })
}

fn clock_value(token: &str, next_ampm: Option<bool>) -> Option<NaiveTime> {
    let (core, attached) = strip_ampm(token);
    let (hour, minute, second) = parse_clock(core)?;
    let hour = match attached.or(next_ampm) {
        Some(pm) => apply_ampm(hour, pm)?,
        None => hour,
    };
    NaiveTime::from_hms_opt(hour, minute, second)
}

fn looks_like_clock(token: &str) -> bool {
    if token.contains(':') {
        return true;
    }
    if let Some(core) = token
        .strip_suffix("am")
        .or_else(|| token.strip_suffix("pm"))
    {
        return !core.is_empty() && core.chars().all(|c| c.is_ascii_digit());
    }
    if let Some(core) = token.strip_suffix('h') {
        return !core.is_empty() && core.chars().all(|c| c.is_ascii_digit() || c == ':');
    }
    false
}

fn next_ampm(tokens: &[String], used: &[bool], index: usize) -> Option<bool> {
    if index < tokens.len() && !used[index] {
        ampm_word(&tokens[index])
    } else {
        None
    }
}

/// Busca una hora en los tokens. Devuelve `Err` si hay más de una.
fn scan_time(tokens: &[String], used: &mut [bool]) -> Result<Option<NaiveTime>, ()> {
    let n = tokens.len();
    let mut found: Option<NaiveTime> = None;
    let mut i = 0;
    while i < n {
        if used[i] {
            i += 1;
            continue;
        }
        let token = tokens[i].as_str();
        let mut parsed: Option<NaiveTime> = None;
        let mut prefix: Option<usize> = None;
        let mut consumed_end = i + 1;

        if token == "mediodia" || token == "noon" {
            parsed = NaiveTime::from_hms_opt(12, 0, 0);
        } else if token == "medianoche" || token == "midnight" {
            parsed = NaiveTime::from_hms_opt(0, 0, 0);
        } else if looks_like_clock(token) {
            let (_, attached) = strip_ampm(token);
            let follower = if attached.is_none() {
                next_ampm(tokens, used, i + 1)
            } else {
                None
            };
            parsed = clock_value(token, follower);
            if parsed.is_some() && attached.is_none() && follower.is_some() {
                consumed_end = i + 2;
            }
        } else if digits(token).is_some_and(|value| value <= 23 && token.len() <= 2) {
            let follower = next_ampm(tokens, used, i + 1);
            let prefixed = if i >= 2
                && !used[i - 2]
                && !used[i - 1]
                && tokens[i - 2] == "a"
                && (tokens[i - 1] == "las" || tokens[i - 1] == "la")
            {
                Some(i - 2)
            } else if i >= 1 && !used[i - 1] && tokens[i - 1] == "at" {
                Some(i - 1)
            } else {
                None
            };
            if prefixed.is_some() || follower.is_some() {
                parsed = clock_value(token, follower);
                if parsed.is_some() {
                    prefix = prefixed;
                    if follower.is_some() {
                        consumed_end = i + 2;
                    }
                }
            }
        }

        if let Some(value) = parsed {
            if found.is_some() {
                return Err(());
            }
            // Consume también el prefijo "a las"/"a la"/"at" de una hora explícita.
            if let Some(start) = prefix {
                for item in used.iter_mut().take(i).skip(start) {
                    *item = true;
                }
            }
            for item in used.iter_mut().take(consumed_end).skip(i) {
                *item = true;
            }
            found = Some(value);
            i = consumed_end;
        } else {
            i += 1;
        }
    }
    Ok(found)
}

fn month_of(token: &str) -> Option<u32> {
    match token {
        "enero" | "ene" | "january" | "jan" => Some(1),
        "febrero" | "feb" | "february" => Some(2),
        "marzo" | "mar" | "march" => Some(3),
        "abril" | "abr" | "april" | "apr" => Some(4),
        "mayo" | "may" => Some(5),
        "junio" | "jun" | "june" => Some(6),
        "julio" | "jul" | "july" => Some(7),
        "agosto" | "ago" | "august" | "aug" => Some(8),
        "septiembre" | "setiembre" | "sep" | "sept" | "september" => Some(9),
        "octubre" | "oct" | "october" => Some(10),
        "noviembre" | "nov" | "november" => Some(11),
        "diciembre" | "dic" | "dec" | "december" => Some(12),
        _ => None,
    }
}

/// Día de la semana como índice desde el lunes (0 = lunes).
fn weekday_of(token: &str) -> Option<u32> {
    match token {
        "lunes" | "monday" | "mon" => Some(0),
        "martes" | "tuesday" | "tue" | "tues" => Some(1),
        "miercoles" | "wednesday" | "wed" => Some(2),
        "jueves" | "thursday" | "thu" | "thur" | "thurs" => Some(3),
        "viernes" | "friday" | "fri" => Some(4),
        "sabado" | "saturday" | "sat" => Some(5),
        "domingo" | "sunday" | "sun" => Some(6),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeltaUnit {
    Minutes,
    Hours,
    Days,
    Weeks,
    Months,
    Years,
}

fn unit_of(token: &str) -> Option<DeltaUnit> {
    match token {
        "minuto" | "minutos" | "minute" | "minutes" | "min" | "mins" => Some(DeltaUnit::Minutes),
        "hora" | "horas" | "hour" | "hours" | "h" | "hr" | "hrs" => Some(DeltaUnit::Hours),
        "dia" | "dias" | "day" | "days" => Some(DeltaUnit::Days),
        "semana" | "semanas" | "week" | "weeks" | "sem" => Some(DeltaUnit::Weeks),
        "mes" | "meses" | "month" | "months" => Some(DeltaUnit::Months),
        "ano" | "anos" | "year" | "years" => Some(DeltaUnit::Years),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum DateSpec {
    Day(NaiveDate),
    Weekday {
        target: u32,
        force_next: bool,
        keep_today: bool,
    },
    ExactOffset(Duration),
    CalendarOffset {
        months: u32,
        days: i64,
    },
}

fn parse_year(token: &str) -> Option<i32> {
    if token.len() != 4 {
        return None;
    }
    let year = digits(token)? as i32;
    (1000..=9999).contains(&year).then_some(year)
}

/// Sin año, elige la primera fecha válida a partir de hoy (contempla 29/02).
fn month_day(day: u32, month: u32, year: Option<i32>, today: NaiveDate) -> Option<NaiveDate> {
    if let Some(year) = year {
        return NaiveDate::from_ymd_opt(year, month, day);
    }
    for offset in 0..=8 {
        let candidate_year = today.year() + offset;
        if let Some(date) = NaiveDate::from_ymd_opt(candidate_year, month, day)
            && date >= today
        {
            return Some(date);
        }
    }
    None
}

fn parse_iso(token: &str) -> Option<NaiveDate> {
    let parts: Vec<&str> = token.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 {
        return None;
    }
    NaiveDate::from_ymd_opt(
        digits(parts[0])? as i32,
        digits(parts[1])?,
        digits(parts[2])?,
    )
}

fn parse_slash(token: &str, today: NaiveDate) -> Option<NaiveDate> {
    let parts: Vec<&str> = token.split('/').collect();
    let (day, month, year) = match parts.as_slice() {
        [d, m] => (digits(d)?, digits(m)?, None),
        [d, m, y] => {
            let year = digits(y)?;
            if !(1000..=9999).contains(&year) {
                return None;
            }
            (digits(d)?, digits(m)?, Some(year as i32))
        }
        _ => return None,
    };
    month_day(day, month, year, today)
}

/// Busca una fecha o un desplazamiento relativo. Devuelve `Err` si hay más de una fecha.
fn scan_date(
    tokens: &[String],
    used: &mut [bool],
    now: NaiveDateTime,
) -> Result<Option<DateSpec>, ()> {
    let n = tokens.len();
    let today = now.date();
    let mut found: Option<DateSpec> = None;
    let mut i = 0;

    while i < n {
        if used[i] {
            i += 1;
            continue;
        }
        let token = tokens[i].as_str();
        let mut spec: Option<DateSpec> = None;
        let mut taken: Vec<usize> = Vec::new();

        if token == "pasado" && i + 1 < n && !used[i + 1] && tokens[i + 1] == "manana" {
            spec = today
                .checked_add_signed(Duration::days(2))
                .map(DateSpec::Day);
            taken = vec![i, i + 1];
        } else if token == "day"
            && i + 2 < n
            && !used[i + 1]
            && !used[i + 2]
            && tokens[i + 1] == "after"
            && tokens[i + 2] == "tomorrow"
        {
            spec = today
                .checked_add_signed(Duration::days(2))
                .map(DateSpec::Day);
            taken = vec![i, i + 1, i + 2];
        } else if token == "hoy" || token == "today" {
            spec = Some(DateSpec::Day(today));
            taken = vec![i];
        } else if token == "manana" || token == "tomorrow" {
            // "de la manana" es una parte del dia, no el dia de manana.
            let after_de_la = i >= 2 && tokens[i - 2] == "de" && tokens[i - 1] == "la";
            if !after_de_la {
                spec = today
                    .checked_add_signed(Duration::days(1))
                    .map(DateSpec::Day);
                taken = vec![i];
            }
        } else if token == "ayer" || token == "yesterday" {
            spec = today
                .checked_sub_signed(Duration::days(1))
                .map(DateSpec::Day);
            taken = vec![i];
        } else if token.contains('-') {
            if let Some(date) = parse_iso(token) {
                spec = Some(DateSpec::Day(date));
                taken = vec![i];
            }
        } else if token.contains('/') {
            if let Some(date) = parse_slash(token, today) {
                spec = Some(DateSpec::Day(date));
                taken = vec![i];
            }
        } else if token == "en" || token == "in" || token == "dentro" {
            let start = if token == "dentro" {
                if i + 1 < n && !used[i + 1] && tokens[i + 1] == "de" {
                    i + 2
                } else {
                    n
                }
            } else {
                i + 1
            };
            if start + 1 < n && !used[start] && !used[start + 1] {
                let number_token = &tokens[start];
                let unit_token = &tokens[start + 1];
                if let (Some(amount), Some(unit)) = (digits(number_token), unit_of(unit_token))
                    && (1..=1_000_000).contains(&amount)
                {
                    spec = match unit {
                        DeltaUnit::Minutes => {
                            Some(DateSpec::ExactOffset(Duration::minutes(amount as i64)))
                        }
                        DeltaUnit::Hours => {
                            Some(DateSpec::ExactOffset(Duration::hours(amount as i64)))
                        }
                        DeltaUnit::Days => Some(DateSpec::CalendarOffset {
                            months: 0,
                            days: amount as i64,
                        }),
                        DeltaUnit::Weeks => Some(DateSpec::CalendarOffset {
                            months: 0,
                            days: amount as i64 * 7,
                        }),
                        DeltaUnit::Months => Some(DateSpec::CalendarOffset {
                            months: amount,
                            days: 0,
                        }),
                        DeltaUnit::Years => Some(DateSpec::CalendarOffset {
                            months: amount * 12,
                            days: 0,
                        }),
                    };
                    taken = (i..start + 2).collect();
                }
            }
        } else if let Some(day) = digits(token) {
            if (1..=31).contains(&day) {
                // "25 de diciembre [de YYYY]"
                if spec.is_none()
                    && i + 2 < n
                    && !used[i + 1]
                    && !used[i + 2]
                    && tokens[i + 1] == "de"
                    && let Some(month) = month_of(&tokens[i + 2])
                {
                    let mut end = i + 3;
                    let mut year = None;
                    if end < n
                        && !used[end]
                        && (tokens[end] == "de" || tokens[end] == "del")
                        && end + 1 < n
                        && !used[end + 1]
                        && let Some(parsed) = parse_year(&tokens[end + 1])
                    {
                        year = Some(parsed);
                        end += 2;
                    } else if end < n
                        && !used[end]
                        && let Some(parsed) = parse_year(&tokens[end])
                    {
                        year = Some(parsed);
                        end += 1;
                    }
                    if let Some(date) = month_day(day, month, year, today) {
                        spec = Some(DateSpec::Day(date));
                        taken = (i..end).collect();
                    }
                }
                // "25 dic [YYYY]"
                if spec.is_none()
                    && i + 1 < n
                    && !used[i + 1]
                    && let Some(month) = month_of(&tokens[i + 1])
                {
                    let mut end = i + 2;
                    let mut year = None;
                    if end < n
                        && !used[end]
                        && let Some(parsed) = parse_year(&tokens[end])
                    {
                        year = Some(parsed);
                        end += 1;
                    }
                    if let Some(date) = month_day(day, month, year, today) {
                        spec = Some(DateSpec::Day(date));
                        taken = (i..end).collect();
                    }
                }
            }
        } else if let Some(month) = month_of(token) {
            // "dic 25 [YYYY]"
            if i + 1 < n
                && !used[i + 1]
                && let Some(day) = digits(&tokens[i + 1])
                && (1..=31).contains(&day)
            {
                let mut end = i + 2;
                let mut year = None;
                if end < n
                    && !used[end]
                    && let Some(parsed) = parse_year(&tokens[end])
                {
                    year = Some(parsed);
                    end += 1;
                }
                if let Some(date) = month_day(day, month, year, today) {
                    spec = Some(DateSpec::Day(date));
                    taken = (i..end).collect();
                }
            }
        } else if let Some(target) = weekday_of(token) {
            let mut force_next = false;
            let mut keep_today = false;
            let mut start = i;
            let mut end = i + 1;
            if i >= 1 && !used[i - 1] {
                match tokens[i - 1].as_str() {
                    "next" | "proximo" | "proxima" => {
                        force_next = true;
                        start = i - 1;
                    }
                    "este" | "esta" | "this" => {
                        keep_today = true;
                        start = i - 1;
                    }
                    _ => {}
                }
            }
            if i + 1 < n && !used[i + 1] {
                match tokens[i + 1].as_str() {
                    "next" | "proximo" | "proxima" => {
                        force_next = true;
                        end = i + 2;
                    }
                    "que" if i + 2 < n && !used[i + 2] && tokens[i + 2] == "viene" => {
                        force_next = true;
                        end = i + 3;
                    }
                    _ => {}
                }
            }
            spec = Some(DateSpec::Weekday {
                target,
                force_next,
                keep_today,
            });
            taken = (start..end).collect();
        }

        if let Some(value) = spec {
            if found.is_some() {
                return Err(());
            }
            found = Some(value);
            for index in taken {
                used[index] = true;
            }
        }
        i += 1;
    }

    Ok(found)
}

fn resolve(
    date: Option<DateSpec>,
    time: Option<NaiveTime>,
    now: NaiveDateTime,
) -> Option<NaiveDateTime> {
    let today = now.date();
    let midnight = NaiveTime::from_hms_opt(0, 0, 0)?;
    match date {
        None => {
            let time = time?;
            let candidate = today.and_time(time);
            if candidate < now {
                let tomorrow = today.checked_add_days(Days::new(1))?;
                Some(tomorrow.and_time(time))
            } else {
                Some(candidate)
            }
        }
        Some(DateSpec::Day(date)) => Some(date.and_time(time.unwrap_or(midnight))),
        Some(DateSpec::Weekday {
            target,
            force_next,
            keep_today,
        }) => {
            let current = today.weekday().num_days_from_monday();
            let mut delta = (target + 7 - current) % 7;
            if delta == 0 {
                if force_next {
                    delta = 7;
                } else if !keep_today
                    && let Some(value) = time
                    && today.and_time(value) < now
                {
                    delta = 7;
                }
            }
            let day = today.checked_add_days(Days::new(u64::from(delta)))?;
            Some(day.and_time(time.unwrap_or(midnight)))
        }
        Some(DateSpec::ExactOffset(duration)) => {
            if time.is_some() {
                return None;
            }
            now.checked_add_signed(duration)
        }
        Some(DateSpec::CalendarOffset { months, days }) => {
            let mut base = now.checked_add_months(Months::new(months))?;
            if days != 0 {
                base = base.checked_add_signed(Duration::days(days))?;
            }
            if let Some(value) = time {
                Some(base.date().and_time(value))
            } else {
                Some(base)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> NaiveDateTime {
        // Jueves 24 de diciembre de 2026, 15:30.
        NaiveDate::from_ymd_opt(2026, 12, 24)
            .unwrap()
            .and_hms_opt(15, 30, 0)
            .unwrap()
    }

    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    fn check(text: &str, expected: NaiveDateTime) {
        assert_eq!(parse(text, now()), Some(expected), "texto: {text:?}");
    }

    #[test]
    fn dias_relativos() {
        check("hoy", at(2026, 12, 24, 0, 0));
        check("mañana", at(2026, 12, 25, 0, 0));
        check("ayer", at(2026, 12, 23, 0, 0));
        check("today", at(2026, 12, 24, 0, 0));
        check("tomorrow", at(2026, 12, 25, 0, 0));
        check("yesterday", at(2026, 12, 23, 0, 0));
        check("pasado mañana", at(2026, 12, 26, 0, 0));
        check("MAÑANA", at(2026, 12, 25, 0, 0));
        check("hoy a las 10:00", at(2026, 12, 24, 10, 0));
    }

    #[test]
    fn dias_de_la_semana() {
        check("el viernes", at(2026, 12, 25, 0, 0));
        check("viernes", at(2026, 12, 25, 0, 0));
        check("friday", at(2026, 12, 25, 0, 0));
        check("lunes", at(2026, 12, 28, 0, 0));
        check("sábado", at(2026, 12, 26, 0, 0));
        check("domingo", at(2026, 12, 27, 0, 0));
        check("miércoles", at(2026, 12, 30, 0, 0));
        check("jueves", at(2026, 12, 24, 0, 0));
        check("next monday", at(2026, 12, 28, 0, 0));
        check("next thursday", at(2026, 12, 31, 0, 0));
        check("próximo viernes", at(2026, 12, 25, 0, 0));
        check("el viernes que viene", at(2026, 12, 25, 0, 0));
        check("viernes 10:00", at(2026, 12, 25, 10, 0));
        check("viernes a las 10", at(2026, 12, 25, 10, 0));
        check("friday at 10am", at(2026, 12, 25, 10, 0));
        // Hoy es jueves: a las 10:00 ya pasó, así que salta a la semana siguiente.
        check("jueves a las 10:00", at(2026, 12, 31, 10, 0));
        check("jueves a las 18:00", at(2026, 12, 24, 18, 0));
        check("este jueves a las 10:00", at(2026, 12, 24, 10, 0));
        check("this thursday at 10:00", at(2026, 12, 24, 10, 0));
        check("next monday at 9am", at(2026, 12, 28, 9, 0));
    }

    #[test]
    fn desplazamientos_relativos() {
        check("en 30 minutos", at(2026, 12, 24, 16, 0));
        check("in 5 minutes", at(2026, 12, 24, 15, 35));
        check("en 2 horas", at(2026, 12, 24, 17, 30));
        check("en 1 hora", at(2026, 12, 24, 16, 30));
        check("en 2 días", at(2026, 12, 26, 15, 30));
        check("in 3 days", at(2026, 12, 27, 15, 30));
        check("en 2 semanas", at(2027, 1, 7, 15, 30));
        check("en 1 mes", at(2027, 1, 24, 15, 30));
        check("en 1 año", at(2027, 12, 24, 15, 30));
        check("en 2 días a las 18:30", at(2026, 12, 26, 18, 30));
        check("dentro de 3 horas", at(2026, 12, 24, 18, 30));
    }

    #[test]
    fn horas_sueltas() {
        check("18:30", at(2026, 12, 24, 18, 30));
        check("a las 18:30", at(2026, 12, 24, 18, 30));
        check("a las 20", at(2026, 12, 24, 20, 0));
        check("a las 15:30", at(2026, 12, 24, 15, 30));
        check("a las 10", at(2026, 12, 25, 10, 0));
        check("10pm", at(2026, 12, 24, 22, 0));
        check("10 pm", at(2026, 12, 24, 22, 0));
        check("10am", at(2026, 12, 25, 10, 0));
        check("12pm", at(2026, 12, 25, 12, 0));
        check("12am", at(2026, 12, 25, 0, 0));
        check("a la 1", at(2026, 12, 25, 1, 0));
        check("at 9:15pm", at(2026, 12, 24, 21, 15));
        check("9:05", at(2026, 12, 25, 9, 5));
        check("18h", at(2026, 12, 24, 18, 0));
    }

    #[test]
    fn fechas_explicitas() {
        check("25/12", at(2026, 12, 25, 0, 0));
        check("24/12", at(2026, 12, 24, 0, 0));
        check("25/12/2027", at(2027, 12, 25, 0, 0));
        check("1/12", at(2027, 12, 1, 0, 0));
        check("2027-01-05", at(2027, 1, 5, 0, 0));
        check("2026-01-05", at(2026, 1, 5, 0, 0));
        check("25 de diciembre", at(2026, 12, 25, 0, 0));
        check("5 de enero", at(2027, 1, 5, 0, 0));
        check("25 dic", at(2026, 12, 25, 0, 0));
        check("25 dec", at(2026, 12, 25, 0, 0));
        check("dec 25", at(2026, 12, 25, 0, 0));
        check("1 de enero de 2027", at(2027, 1, 1, 0, 0));
        check(
            "25 de diciembre de 2027 a las 10:15",
            at(2027, 12, 25, 10, 15),
        );
        check("25/12/2027 a las 20:00", at(2027, 12, 25, 20, 0));
        check("29/02", at(2028, 2, 29, 0, 0));
    }

    #[test]
    fn combinaciones() {
        check("mañana a las 18:30", at(2026, 12, 25, 18, 30));
        check("tomorrow at 10:30 pm", at(2026, 12, 25, 22, 30));
        check("el 25 de diciembre a las 20:00", at(2026, 12, 25, 20, 0));
        check("el viernes a las 18:30", at(2026, 12, 25, 18, 30));
        check("a las 18:30 mañana", at(2026, 12, 25, 18, 30));
        check("25 de diciembre, 2026 a las 09:00", at(2026, 12, 25, 9, 0));
    }

    #[test]
    fn entradas_no_reconocidas_devuelven_none() {
        assert_eq!(parse("", now()), None);
        assert_eq!(parse("   ", now()), None);
        assert_eq!(parse("hola", now()), None);
        assert_eq!(parse("mañana por la tarde", now()), None);
        assert_eq!(parse("a las 9 de la mañana", now()), None);
        assert_eq!(parse("31/02", now()), None);
        assert_eq!(parse("25:99", now()), None);
        assert_eq!(parse("a las 25", now()), None);
        assert_eq!(parse("13pm", now()), None);
        assert_eq!(parse("25 de diciembre 25 de diciembre", now()), None);
        assert_eq!(parse("10:00 18:00", now()), None);
        assert_eq!(parse("25/12/99", now()), None);
        assert_eq!(parse("el 123456", now()), None);
    }
}
