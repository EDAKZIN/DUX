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
