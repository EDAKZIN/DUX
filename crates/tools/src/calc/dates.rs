//! Calculadoras de fechas, edad, diferencias, duraciones, zonas horarias y formatos de hora.

use std::sync::OnceLock;

use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveDateTime, TimeZone, Weekday};
use chrono_tz::Tz;
use dux_contracts::result::{ResultView, StatItem, StatsView};
use dux_contracts::tool::{
    Choice, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;

use super::{CATEGORIES, format_rounded, hero_view};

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
            run_mode: RunMode::Live,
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
        let date_text = result.format("%Y-%m-%d").to_string();
        let weekday_text = t(weekday_key(result.weekday()));
        let output = format!(
            "{}: {date_text}\n{}: {weekday_text}",
            t("tools.calc.dates.out.date"),
            t("tools.calc.dates.out.weekday"),
        );
        // El detalle del héroe recuerda la fecha inicial y la operación aplicada.
        let operation_key = match operation {
            "add" => "tools.calc.dates.opt.add",
            _ => "tools.calc.dates.opt.sub",
        };
        let unit_key = match unit {
            "days" => "tools.calc.dates.opt.days",
            "weeks" => "tools.calc.dates.opt.weeks",
            "months" => "tools.calc.dates.opt.months",
            _ => "tools.calc.dates.opt.years",
        };
        let detail = format!(
            "{}: {} · {} {amount} {}",
            t("tools.calc.dates.field.date"),
            input.text("date").trim(),
            t(operation_key),
            t(unit_key),
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.dates.out.date"), date_text)
                    .detail(detail)
                    .hero(),
                StatItem::new(t("tools.calc.dates.out.weekday"), weekday_text),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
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
            run_mode: RunMode::Live,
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
        // El héroe indica el tramo de fechas y se añade el total de días vividos.
        let detail = format!(
            "{} → {}",
            birth.format("%Y-%m-%d"),
            today.format("%Y-%m-%d")
        );
        let total_days = (today - birth).num_days();
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.age.out.years"), years.to_string())
                    .detail(detail)
                    .hero(),
                StatItem::new(t("tools.calc.age.out.months"), months.to_string()),
                StatItem::new(t("tools.calc.age.out.days"), days.to_string()),
                StatItem::new(
                    t("tools.calc.date_diff.out.total_days"),
                    total_days.to_string(),
                ),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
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
            run_mode: RunMode::Live,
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
        let months_text = format_rounded(approximate_months, 2);
        let output = format!(
            "{}: {days}\n{}: {weeks}\n{}: {extra_days}\n{}: {months_text}",
            t("tools.calc.date_diff.out.total_days"),
            t("tools.calc.date_diff.out.weeks"),
            t("tools.calc.date_diff.out.extra_days"),
            t("tools.calc.date_diff.out.approx_months"),
        );
        let detail = format!("{} → {}", start.format("%Y-%m-%d"), end.format("%Y-%m-%d"));
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.date_diff.out.total_days"), days.to_string())
                    .detail(detail)
                    .hero(),
                StatItem::new(t("tools.calc.date_diff.out.weeks"), weeks.to_string()),
                StatItem::new(
                    t("tools.calc.date_diff.out.extra_days"),
                    extra_days.to_string(),
                ),
                StatItem::new(t("tools.calc.date_diff.out.approx_months"), months_text),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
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
                    ToolField::new(
                        "operation",
                        FieldKind::Choice(TIME_OPS),
                        "tools.calc.time.field.operation",
                    )
                    .default_value("add"),
                    ToolField::new("a", FieldKind::Text, "tools.calc.time.field.a")
                        .required()
                        .placeholder("tools.calc.time.field.a.placeholder"),
                    ToolField::new("b", FieldKind::Text, "tools.calc.time.field.b")
                        .required()
                        .placeholder("tools.calc.time.field.b.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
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
        let total_hms = format_hms(total);
        let minutes_text = format_rounded(total as f64 / 60.0, 4);
        let output = format!(
            "{}: {total_hms}\n{}: {minutes_text}\n{}: {total}",
            t("tools.calc.time.out.total"),
            t("tools.calc.time.out.minutes"),
            t("tools.calc.time.out.seconds"),
        );
        // El detalle reproduce la operación con las duraciones originales.
        let sign = if operation == "add" { "+" } else { "-" };
        let detail = format!(
            "{} {sign} {}",
            input.text("a").trim(),
            input.text("b").trim()
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.time.out.total"), total_hms)
                    .detail(detail)
                    .hero(),
                StatItem::new(t("tools.calc.time.out.minutes"), minutes_text),
                StatItem::new(t("tools.calc.time.out.seconds"), total.to_string()),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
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
            run_mode: RunMode::Live,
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
        let source_text = source.format("%Y-%m-%d %H:%M %:z").to_string();
        let target_text = target.format("%Y-%m-%d %H:%M %:z").to_string();
        let iso_text = target.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
        let output = format!(
            "{}: {source_text}\n{}: {target_text}\n{}: {iso_text}",
            t("tools.calc.timezone.out.from"),
            t("tools.calc.timezone.out.to"),
            t("tools.calc.timezone.out.to_iso"),
        );
        // Héroe: hora local de destino con su desfase; el origen y el ISO van debajo.
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(
                    t("tools.calc.timezone.out.to"),
                    target.format("%Y-%m-%d %H:%M").to_string(),
                )
                .unit(target.format("%:z").to_string())
                .detail(format!(
                    "{}: {source_text}",
                    t("tools.calc.timezone.out.from")
                ))
                .hero(),
                StatItem::new(t("tools.calc.timezone.out.to_iso"), iso_text),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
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
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = input.text("time");
        let converted = convert_time_format(raw)?;
        let upper = raw.trim().to_ascii_uppercase();
        // Si la entrada trae AM/PM el resultado es de 24 h; si no, de 12 h.
        let label_key = if upper.ends_with("AM") || upper.ends_with("PM") {
            "tools.calc.time_format.out.to_24"
        } else {
            "tools.calc.time_format.out.to_12"
        };
        let detail = format!("{} → {converted}", raw.trim());
        let view = hero_view(t(label_key), converted.clone(), None, Some(detail));
        Ok(ToolOutput::text(&converted).with_view(view))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calc_dates_tests.rs"]
mod tests;
