//! Calculadoras de fechas, edad, diferencias, duraciones, zonas horarias y formatos de hora.

use std::sync::OnceLock;

use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, TimeZone, Weekday};
use chrono_tz::Tz;
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;

use super::{CATEGORIES, format_rounded};

pub(super) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(DateCalc),
        Box::new(AgeCalc),
        Box::new(DateDiff),
        Box::new(DurationCalc),
        Box::new(TimezoneConvert),
        Box::new(TimeFormatConvert),
    ]
}

// ---------------------------------------------------------------------------
// Utilidades comunes
// ---------------------------------------------------------------------------

/// Fecha ISO estricta: `YYYY-MM-DD` con cuatro, dos y dos dígitos.
fn parse_iso_date(raw: &str) -> Option<NaiveDate> {
    let parts: Vec<&str> = raw.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return None;
    }
    if !parts
        .iter()
        .all(|part| part.chars().all(|ch| ch.is_ascii_digit()))
    {
        return None;
    }
    let year: i32 = parts[0].parse().ok()?;
    let month: u32 = parts[1].parse().ok()?;
    let day: u32 = parts[2].parse().ok()?;
    NaiveDate::from_ymd_opt(year, month, day)
}

fn required_date(input: &ToolInput, key: &str, label: &str) -> Result<NaiveDate, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Err(ToolError::invalid(format!("indica {label}")));
    }
    parse_iso_date(raw).ok_or_else(|| {
        ToolError::invalid(format!(
            "{label} no es una fecha válida: usa el formato YYYY-MM-DD"
        ))
    })
}

// ---------------------------------------------------------------------------
// Calculadora de fechas
// ---------------------------------------------------------------------------

const DATE_OPS: &[Choice] = &[
    Choice {
        value: "add",
        label_key: "tools.calc.dates.opt.add",
    },
    Choice {
        value: "sub",
        label_key: "tools.calc.dates.opt.sub",
    },
];

const DATE_UNITS: &[Choice] = &[
    Choice {
        value: "days",
        label_key: "tools.calc.dates.opt.days",
    },
    Choice {
        value: "weeks",
        label_key: "tools.calc.dates.opt.weeks",
    },
    Choice {
        value: "months",
        label_key: "tools.calc.dates.opt.months",
    },
    Choice {
        value: "years",
        label_key: "tools.calc.dates.opt.years",
    },
];

fn weekday_key(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "tools.calc.dates.out.weekday.monday",
        Weekday::Tue => "tools.calc.dates.out.weekday.tuesday",
        Weekday::Wed => "tools.calc.dates.out.weekday.wednesday",
        Weekday::Thu => "tools.calc.dates.out.weekday.thursday",
        Weekday::Fri => "tools.calc.dates.out.weekday.friday",
        Weekday::Sat => "tools.calc.dates.out.weekday.saturday",
        Weekday::Sun => "tools.calc.dates.out.weekday.sunday",
    }
}

struct DateCalc;

impl Tool for DateCalc {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.dates",
            name_key: "tools.calc.dates.title",
            description_key: "tools.calc.dates.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("date", FieldKind::Text, "tools.calc.dates.field.date")
                        .required()
                        .placeholder("tools.calc.dates.field.date.placeholder")
                        .hint("tools.calc.dates.hint.date"),
                    ToolField::new(
                        "operation",
                        FieldKind::Choice(DATE_OPS),
                        "tools.calc.dates.field.operation",
                    )
                    .default_value("add"),
                    ToolField::new(
                        "amount",
                        FieldKind::Integer,
                        "tools.calc.dates.field.amount",
                    )
                    .default_value("1")
                    .hint("tools.calc.dates.field.amount.hint"),
                    ToolField::new(
                        "unit",
                        FieldKind::Choice(DATE_UNITS),
                        "tools.calc.dates.field.unit",
                    )
                    .default_value("days"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let date = required_date(input, "date", "la fecha")?;
        let operation = input.choice("operation").unwrap_or("add");
        let amount = if input.text("amount").trim().is_empty() {
            1
        } else {
            input.integer("amount")?
        };
        if !(0..=100_000).contains(&amount) {
            return Err(ToolError::invalid(
                "la cantidad debe estar entre 0 y 100000",
            ));
        }
        let unit = input.choice("unit").unwrap_or("days");
        let amount = amount as u32;
        let result = match (operation, unit) {
            ("add", "days") => date.checked_add_days(Days::new(u64::from(amount))),
            ("sub", "days") => date.checked_sub_days(Days::new(u64::from(amount))),
            ("add", "weeks") => date.checked_add_days(Days::new(u64::from(amount) * 7)),
            ("sub", "weeks") => date.checked_sub_days(Days::new(u64::from(amount) * 7)),
            ("add", "months") => date.checked_add_months(Months::new(amount)),
            ("sub", "months") => date.checked_sub_months(Months::new(amount)),
            ("add", "years") => date.checked_add_months(Months::new(amount * 12)),
            ("sub", "years") => date.checked_sub_months(Months::new(amount * 12)),
            ("add" | "sub", other) => {
                return Err(ToolError::invalid(format!("unidad no válida: {other}")));
            }
            (other, _) => return Err(ToolError::invalid(format!("operación no válida: {other}"))),
        }
        .ok_or_else(|| {
            ToolError::invalid("la fecha resultante está fuera del calendario válido")
        })?;
        let output = format!(
            "{}: {}\n{}: {}",
            t("tools.calc.dates.out.date"),
            result.format("%Y-%m-%d"),
            t("tools.calc.dates.out.weekday"),
            t(weekday_key(result.weekday())),
        );
        Ok(ToolOutput::text(&output))
    }
}

// ---------------------------------------------------------------------------
// Calculadora de edad
// ---------------------------------------------------------------------------

/// Años, meses y días cumplidos; los meses se calculan con aniversarios ajustados al fin de mes.
fn age_parts(birth: NaiveDate, today: NaiveDate) -> (i32, u32, i64) {
    let mut total_months =
        (today.year() - birth.year()) * 12 + (today.month() as i32 - birth.month() as i32);
    while total_months > 0 {
        match birth.checked_add_months(Months::new(total_months as u32)) {
            Some(anchor) if anchor <= today => break,
            _ => total_months -= 1,
        }
    }
    loop {
        let next = total_months + 1;
        match birth.checked_add_months(Months::new(next as u32)) {
            Some(anchor) if anchor <= today => total_months = next,
            _ => break,
        }
    }
    let anchor = birth
        .checked_add_months(Months::new(total_months as u32))
        .unwrap_or(birth);
    let days = (today - anchor).num_days();
    (total_months / 12, (total_months % 12) as u32, days)
}

struct AgeCalc;

impl Tool for AgeCalc {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.age",
            name_key: "tools.calc.age.title",
            description_key: "tools.calc.age.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "birth_date",
                        FieldKind::Text,
                        "tools.calc.age.field.birth_date",
                    )
                    .required()
                    .placeholder("tools.calc.age.field.birth_date.placeholder"),
                    ToolField::new("today", FieldKind::Text, "tools.calc.age.field.today")
                        .placeholder("tools.calc.age.field.today.placeholder")
                        .hint("tools.calc.age.field.today.hint"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let birth = required_date(input, "birth_date", "la fecha de nacimiento")?;
        let today = if input.text("today").trim().is_empty() {
            Local::now().date_naive()
        } else {
            required_date(input, "today", "la fecha de hoy")?
        };
        if birth > today {
            return Err(ToolError::invalid(
                "la fecha de nacimiento no puede ser posterior a la fecha de hoy",
            ));
        }
        let (years, months, days) = age_parts(birth, today);
        let output = format!(
            "{}: {years}\n{}: {months}\n{}: {days}",
            t("tools.calc.age.out.years"),
            t("tools.calc.age.out.months"),
            t("tools.calc.age.out.days"),
        );
        Ok(ToolOutput::text(&output))
    }
}

// ---------------------------------------------------------------------------
// Diferencia entre fechas
// ---------------------------------------------------------------------------

struct DateDiff;

impl Tool for DateDiff {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.date_diff",
            name_key: "tools.calc.date_diff.title",
            description_key: "tools.calc.date_diff.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("start", FieldKind::Text, "tools.calc.date_diff.field.start")
                        .required()
                        .placeholder("tools.calc.date_diff.field.start.placeholder")
                        .hint("tools.calc.date_diff.hint.start"),
                    ToolField::new("end", FieldKind::Text, "tools.calc.date_diff.field.end")
                        .required()
                        .placeholder("tools.calc.date_diff.field.end.placeholder")
                        .hint("tools.calc.date_diff.hint.end"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let start = required_date(input, "start", "la fecha de inicio")?;
        let end = required_date(input, "end", "la fecha de fin")?;
        // Si la fecha final es anterior a la inicial, los resultados son negativos.
        let days = (end - start).num_days();
        let weeks = days / 7;
        let extra_days = days % 7;
        // Mes medio del calendario gregoriano (365,2425 / 12).
        let approximate_months = days as f64 / 30.4375;
        let output = format!(
            "{}: {days}\n{}: {weeks}\n{}: {extra_days}\n{}: {}",
            t("tools.calc.date_diff.out.total_days"),
            t("tools.calc.date_diff.out.weeks"),
            t("tools.calc.date_diff.out.extra_days"),
            t("tools.calc.date_diff.out.approx_months"),
            format_rounded(approximate_months, 2),
        );
        Ok(ToolOutput::text(&output))
    }
}

// ---------------------------------------------------------------------------
// Calculadora de tiempo (duraciones)
// ---------------------------------------------------------------------------

const TIME_OPS: &[Choice] = &[
    Choice {
        value: "add",
        label_key: "tools.calc.time.opt.add",
    },
    Choice {
        value: "sub",
        label_key: "tools.calc.time.opt.sub",
    },
];

fn invalid_duration(label: &str) -> ToolError {
    ToolError::invalid(format!(
        "la duración {label} no es válida: usa HH:MM:SS o H:MM"
    ))
}

/// Convierte `HH:MM:SS` o `H:MM` en segundos totales.
fn parse_duration(raw: &str, label: &str) -> Result<i64, ToolError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(ToolError::invalid(format!("indica la duración {label}")));
    }
    let parts: Vec<&str> = text.split(':').collect();
    let (hours_text, minutes_text, seconds_text) = match parts.as_slice() {
        [hours, minutes] => (*hours, *minutes, "0"),
        [hours, minutes, seconds] => (*hours, *minutes, *seconds),
        _ => return Err(invalid_duration(label)),
    };
    if hours_text.is_empty() || !hours_text.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(invalid_duration(label));
    }
    let parse_small = |part: &str, max: u32, what: &str| -> Result<i64, ToolError> {
        if part.is_empty() || part.len() > 2 || !part.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(invalid_duration(label));
        }
        let value: u32 = part.parse().map_err(|_| invalid_duration(label))?;
        if value > max {
            return Err(ToolError::invalid(format!(
                "{what} fuera de rango en la duración {label} (0 a {max})"
            )));
        }
        Ok(i64::from(value))
    };
    let hours: i64 = hours_text.parse().map_err(|_| invalid_duration(label))?;
    let minutes = parse_small(minutes_text, 59, "los minutos")?;
    let seconds = parse_small(seconds_text, 59, "los segundos")?;
    hours
        .checked_mul(3600)
        .and_then(|value| value.checked_add(minutes * 60 + seconds))
        .ok_or_else(|| ToolError::invalid("la duración es demasiado grande"))
}

fn format_hms(total_seconds: i64) -> String {
    let sign = if total_seconds < 0 { "-" } else { "" };
    let absolute = total_seconds.unsigned_abs();
    let hours = absolute / 3600;
    let minutes = (absolute % 3600) / 60;
    let seconds = absolute % 60;
    format!("{sign}{hours}:{minutes:02}:{seconds:02}")
}

struct DurationCalc;

impl Tool for DurationCalc {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.time",
            name_key: "tools.calc.time.title",
            description_key: "tools.calc.time.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("a", FieldKind::Text, "tools.calc.time.field.a")
                        .required()
                        .placeholder("tools.calc.time.field.a.placeholder"),
                    ToolField::new("b", FieldKind::Text, "tools.calc.time.field.b")
                        .required()
                        .placeholder("tools.calc.time.field.b.placeholder"),
                    ToolField::new(
                        "operation",
                        FieldKind::Choice(TIME_OPS),
                        "tools.calc.time.field.operation",
                    )
                    .default_value("add"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let a = parse_duration(input.text("a"), "A")?;
        let b = parse_duration(input.text("b"), "B")?;
        let operation = input.choice("operation").unwrap_or("add");
        let total = match operation {
            "add" => a.checked_add(b),
            "sub" => Some(a - b),
            other => return Err(ToolError::invalid(format!("operación no válida: {other}"))),
        }
        .ok_or_else(|| ToolError::invalid("el resultado está fuera de rango"))?;
        let output = format!(
            "{}: {}\n{}: {}\n{}: {total}",
            t("tools.calc.time.out.total"),
            format_hms(total),
            t("tools.calc.time.out.minutes"),
            format_rounded(total as f64 / 60.0, 4),
            t("tools.calc.time.out.seconds"),
        );
        Ok(ToolOutput::text(&output))
    }
}

// ---------------------------------------------------------------------------
// Zonas horarias
// ---------------------------------------------------------------------------

fn parse_local_datetime(raw: &str) -> Option<NaiveDateTime> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    [
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
    ]
    .iter()
    .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())
}

fn parse_timezone(raw: &str, label: &str) -> Result<Tz, ToolError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ToolError::invalid(format!(
            "indica la zona horaria de {label}"
        )));
    }
    name.parse::<Tz>().map_err(|_| {
        ToolError::invalid(format!(
            "zona horaria de {label} no válida: {name} (usa un nombre IANA, p. ej. Europe/Madrid)"
        ))
    })
}

struct TimezoneConvert;

impl Tool for TimezoneConvert {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.timezone",
            name_key: "tools.calc.timezone.title",
            description_key: "tools.calc.timezone.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "datetime",
                        FieldKind::Text,
                        "tools.calc.timezone.field.datetime",
                    )
                    .required()
                    .placeholder("tools.calc.timezone.field.datetime.placeholder"),
                    ToolField::new(
                        "from_tz",
                        FieldKind::Text,
                        "tools.calc.timezone.field.from_tz",
                    )
                    .required()
                    .placeholder("tools.calc.timezone.field.from_tz.placeholder"),
                    ToolField::new("to_tz", FieldKind::Text, "tools.calc.timezone.field.to_tz")
                        .required()
                        .placeholder("tools.calc.timezone.field.to_tz.placeholder"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let naive = parse_local_datetime(input.text("datetime"))
            .ok_or_else(|| ToolError::invalid("fecha y hora no válida: usa YYYY-MM-DD HH:MM"))?;
        let from_tz = parse_timezone(input.text("from_tz"), "origen")?;
        let to_tz = parse_timezone(input.text("to_tz"), "destino")?;
        let source = match from_tz.from_local_datetime(&naive) {
            chrono::LocalResult::Single(datetime) => datetime,
            // En el cambio de otoño se repite la hora: se toma la primera ocurrencia.
            chrono::LocalResult::Ambiguous(earliest, _) => earliest,
            chrono::LocalResult::None => {
                return Err(ToolError::invalid(
                    "la fecha y hora no existe en la zona de origen (cambio de horario)",
                ));
            }
        };
        let target = source.with_timezone(&to_tz);
        let output = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.calc.timezone.out.from"),
            source.format("%Y-%m-%d %H:%M %:z"),
            t("tools.calc.timezone.out.to"),
            target.format("%Y-%m-%d %H:%M %:z"),
            t("tools.calc.timezone.out.to_iso"),
            target.format("%Y-%m-%dT%H:%M:%S%:z"),
        );
        Ok(ToolOutput::text(&output))
    }
}

// ---------------------------------------------------------------------------
// Conversor de formatos de hora (24 h <-> 12 h)
// ---------------------------------------------------------------------------

fn invalid_time() -> ToolError {
    ToolError::invalid("hora no válida: usa HH:MM (24 h) o h:mm AM/PM")
}

fn convert_time_format(raw: &str) -> Result<String, ToolError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invalid_time());
    }
    let upper = trimmed.to_ascii_uppercase();
    let (core, suffix) = if let Some(core) = upper.strip_suffix("AM") {
        (core.trim(), Some(false))
    } else if let Some(core) = upper.strip_suffix("PM") {
        (core.trim(), Some(true))
    } else {
        (upper.as_str(), None)
    };
    let parts: Vec<&str> = core.split(':').collect();
    if parts.len() != 2 {
        return Err(invalid_time());
    }
    let parse_part = |part: &str| -> Option<u32> {
        if part.is_empty() || part.len() > 2 || !part.chars().all(|ch| ch.is_ascii_digit()) {
            None
        } else {
            part.parse().ok()
        }
    };
    let hour = parse_part(parts[0]).ok_or_else(invalid_time)?;
    let minute = parse_part(parts[1]).ok_or_else(invalid_time)?;
    if minute > 59 {
        return Err(ToolError::invalid("los minutos deben estar entre 00 y 59"));
    }
    match suffix {
        Some(is_pm) => {
            if !(1..=12).contains(&hour) {
                return Err(ToolError::invalid(
                    "en formato 12 h la hora debe estar entre 1 y 12",
                ));
            }
            let hour24 = match (is_pm, hour) {
                (false, 12) => 0,
                (true, 12) => 12,
                (true, value) => value + 12,
                (false, value) => value,
            };
            Ok(format!("{hour24:02}:{minute:02}"))
        }
        None => {
            if hour > 23 {
                return Err(ToolError::invalid(
                    "en formato 24 h la hora debe estar entre 00 y 23",
                ));
            }
            let (hour12, is_pm) = match hour {
                0 => (12, false),
                1..=11 => (hour, false),
                12 => (12, true),
                value => (value - 12, true),
            };
            Ok(format!(
                "{hour12}:{minute:02} {}",
                if is_pm { "PM" } else { "AM" }
            ))
        }
    }
}

struct TimeFormatConvert;

impl Tool for TimeFormatConvert {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.time_format",
            name_key: "tools.calc.time_format.title",
            description_key: "tools.calc.time_format.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("time", FieldKind::Text, "tools.calc.time_format.field.time")
                        .required()
                        .placeholder("tools.calc.time_format.field.time.placeholder")
                        .hint("tools.calc.time_format.hint.time"),
                ]
            }),
            custom_view: false,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::text(&convert_time_format(input.text("time"))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimpleContext;
    use dux_core::i18n::translate;

    fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        tool.run(&input, &ctx)
    }

    fn text_of(tool: &dyn Tool, input: ToolInput) -> String {
        run(tool, input).unwrap().text.unwrap()
    }

    fn es(key: &str) -> String {
        translate("es", key)
    }

    #[test]
    fn calculadora_de_fechas_suma_resta_y_ajusta_fin_de_mes() {
        let tool = DateCalc;
        let out = text_of(
            &tool,
            ToolInput::new()
                .with("date", "2026-12-24")
                .with("operation", "add")
                .with("amount", "10")
                .with("unit", "days"),
        );
        assert_eq!(
            out,
            format!(
                "{}: 2027-01-03\n{}: {}",
                es("tools.calc.dates.out.date"),
                es("tools.calc.dates.out.weekday"),
                es("tools.calc.dates.out.weekday.sunday")
            )
        );
        // 31 de enero + 1 mes se ajusta al último día de febrero (2024 es bisiesto).
        let month = text_of(
            &tool,
            ToolInput::new()
                .with("date", "2024-01-31")
                .with("operation", "add")
                .with("amount", "1")
                .with("unit", "months"),
        );
        assert!(month.contains("2024-02-29"), "{month}");
        let year = text_of(
            &tool,
            ToolInput::new()
                .with("date", "2024-02-29")
                .with("operation", "sub")
                .with("amount", "1")
                .with("unit", "years"),
        );
        assert!(year.contains("2023-02-28"), "{year}");
        let weeks = text_of(
            &tool,
            ToolInput::new()
                .with("date", "2026-12-24")
                .with("amount", "2")
                .with("unit", "weeks"),
        );
        assert!(weeks.contains("2027-01-07"), "{weeks}");
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("date", "24/12/2026")
                    .with("operation", "add")
                    .with("amount", "1")
                    .with("unit", "days")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("date", "2026-12-24")
                    .with("operation", "add")
                    .with("amount", "-1")
                    .with("unit", "days")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("date", "2026-12-24")
                    .with("operation", "multiplicar")
                    .with("amount", "1")
                    .with("unit", "days")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("date", "2026-12-24")
                    .with("amount", "1")
                    .with("unit", "siglos")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn edad_en_anos_meses_y_dias() {
        let tool = AgeCalc;
        let out = text_of(
            &tool,
            ToolInput::new()
                .with("birth_date", "1990-05-15")
                .with("today", "2026-12-24"),
        );
        assert_eq!(
            out,
            format!(
                "{}: 36\n{}: 7\n{}: 9",
                es("tools.calc.age.out.years"),
                es("tools.calc.age.out.months"),
                es("tools.calc.age.out.days")
            )
        );
        let month_end = text_of(
            &tool,
            ToolInput::new()
                .with("birth_date", "2000-01-31")
                .with("today", "2000-03-01"),
        );
        assert!(
            month_end.contains(": 1\n") && month_end.ends_with(": 1"),
            "{month_end}"
        );
        let leap = text_of(
            &tool,
            ToolInput::new()
                .with("birth_date", "2000-02-29")
                .with("today", "2026-02-28"),
        );
        assert!(
            leap.starts_with(&format!("{}: 26\n", es("tools.calc.age.out.years"))),
            "{leap}"
        );
        let same = text_of(
            &tool,
            ToolInput::new()
                .with("birth_date", "2026-12-24")
                .with("today", "2026-12-24"),
        );
        assert_eq!(
            same,
            format!(
                "{}: 0\n{}: 0\n{}: 0",
                es("tools.calc.age.out.years"),
                es("tools.calc.age.out.months"),
                es("tools.calc.age.out.days")
            )
        );
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("birth_date", "2030-01-01")
                    .with("today", "2026-12-24")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("birth_date", "1990-13-01")
                    .with("today", "2026-12-24")
            ),
            Err(ToolError::Invalid(_))
        ));
        // Sin fecha "hoy" usa la fecha del sistema (solo se comprueba que responde).
        let system = text_of(&tool, ToolInput::new().with("birth_date", "2000-01-01"));
        assert!(system.contains(&es("tools.calc.age.out.years")));
    }

    #[test]
    fn diferencia_entre_fechas_con_negativos() {
        let tool = DateDiff;
        let expected = |days: i64, weeks: i64, extra: i64, months: &str| {
            format!(
                "{}: {days}\n{}: {weeks}\n{}: {extra}\n{}: {months}",
                es("tools.calc.date_diff.out.total_days"),
                es("tools.calc.date_diff.out.weeks"),
                es("tools.calc.date_diff.out.extra_days"),
                es("tools.calc.date_diff.out.approx_months"),
            )
        };
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("start", "2026-12-01")
                    .with("end", "2026-12-31")
            ),
            expected(30, 4, 2, "0.99")
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("start", "2026-12-31")
                    .with("end", "2026-12-21")
            ),
            expected(-10, -1, -3, "-0.33")
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("start", "2026-12-24")
                    .with("end", "2026-12-24")
            ),
            expected(0, 0, 0, "0")
        );
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("start", "2026-12-31")
                    .with("end", "2026-13-01")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("start", "2026-12-31")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn calculadora_de_tiempo() {
        let tool = DurationCalc;
        let out = text_of(
            &tool,
            ToolInput::new().with("a", "1:30:00").with("b", "0:45:30"),
        );
        assert_eq!(
            out,
            format!(
                "{}: 2:15:30\n{}: 135.5\n{}: 8130",
                es("tools.calc.time.out.total"),
                es("tools.calc.time.out.minutes"),
                es("tools.calc.time.out.seconds")
            )
        );
        let short = text_of(&tool, ToolInput::new().with("a", "1:30").with("b", "0:45"));
        assert!(
            short.starts_with(&format!("{}: 2:15:00\n", es("tools.calc.time.out.total"))),
            "{short}"
        );
        let negative = text_of(
            &tool,
            ToolInput::new()
                .with("a", "1:00:00")
                .with("b", "2:30:00")
                .with("operation", "sub"),
        );
        assert!(
            negative.starts_with(&format!("{}: -1:30:00\n", es("tools.calc.time.out.total"))),
            "{negative}"
        );
        assert!(negative.contains(": -90\n"), "{negative}");
        assert!(negative.ends_with(": -5400"), "{negative}");
        for input in [
            ToolInput::new().with("a", "abc").with("b", "1:00"),
            ToolInput::new().with("a", "1:75").with("b", "1:00"),
            ToolInput::new().with("a", "1:00:75").with("b", "1:00"),
            ToolInput::new().with("a", "1:00"),
            ToolInput::new()
                .with("a", "1:00")
                .with("b", "1:00")
                .with("operation", "resto"),
        ] {
            assert!(matches!(run(&tool, input), Err(ToolError::Invalid(_))));
        }
    }

    #[test]
    fn zonas_horarias_con_horario_de_verano() {
        let tool = TimezoneConvert;
        let winter = text_of(
            &tool,
            ToolInput::new()
                .with("datetime", "2026-01-15 12:00")
                .with("from_tz", "Europe/Madrid")
                .with("to_tz", "America/New_York"),
        );
        assert_eq!(
            winter,
            format!(
                "{}: 2026-01-15 12:00 +01:00\n{}: 2026-01-15 06:00 -05:00\n{}: 2026-01-15T06:00:00-05:00",
                es("tools.calc.timezone.out.from"),
                es("tools.calc.timezone.out.to"),
                es("tools.calc.timezone.out.to_iso")
            )
        );
        let summer = text_of(
            &tool,
            ToolInput::new()
                .with("datetime", "2026-07-15T12:00")
                .with("from_tz", "Europe/Madrid")
                .with("to_tz", "America/New_York"),
        );
        assert!(summer.contains("2026-07-15 06:00 -04:00"), "{summer}");
        assert!(summer.contains("2026-07-15T06:00:00-04:00"), "{summer}");
        // Hora repetida en otoño: se elige la primera (aún con horario de verano).
        let ambiguous = text_of(
            &tool,
            ToolInput::new()
                .with("datetime", "2026-10-25 02:30")
                .with("from_tz", "Europe/Madrid")
                .with("to_tz", "UTC"),
        );
        assert!(ambiguous.contains("02:30 +02:00"), "{ambiguous}");
        assert!(ambiguous.contains("00:30 +00:00"), "{ambiguous}");
        // Hora inexistente en primavera.
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("datetime", "2026-03-29 02:30")
                    .with("from_tz", "Europe/Madrid")
                    .with("to_tz", "UTC")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("datetime", "2026-01-15 12:00")
                    .with("from_tz", "Marte/Olimpo")
                    .with("to_tz", "UTC")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("datetime", "15/01/2026 12:00")
                    .with("from_tz", "UTC")
                    .with("to_tz", "UTC")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn formatos_de_hora_24h_y_12h() {
        let tool = TimeFormatConvert;
        let cases = [
            ("18:30", "6:30 PM"),
            ("00:05", "12:05 AM"),
            ("12:00", "12:00 PM"),
            ("23:59", "11:59 PM"),
            ("6:30 PM", "18:30"),
            ("12:00 AM", "00:00"),
            ("12:15 pm", "12:15"),
            ("1:05 AM", "01:05"),
        ];
        for (input, expected) in cases {
            assert_eq!(
                text_of(&tool, ToolInput::new().with("time", input)),
                expected,
                "entrada {input}"
            );
        }
        for invalid in [
            "", "25:00", "12:60", "13:00 PM", "0:30 AM", "abc", "18", "18:30:00",
        ] {
            assert!(
                matches!(
                    run(&tool, ToolInput::new().with("time", invalid)),
                    Err(ToolError::Invalid(_))
                ),
                "debía fallar: {invalid}"
            );
        }
    }
}
