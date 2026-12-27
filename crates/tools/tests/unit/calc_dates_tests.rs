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

#[test]
fn vistas_de_fechas_edad_diferencia_duracion_zonas_y_hora() {
    // Calculadora de fechas: fecha resultante héroe + día de la semana compacto.
    let dates = run(
        &DateCalc,
        ToolInput::new()
            .with("date", "2026-12-24")
            .with("operation", "add")
            .with("amount", "10")
            .with("unit", "days"),
    )
    .unwrap();
    let expected_dates = format!(
        "{}: 2027-01-03\n{}: {}",
        es("tools.calc.dates.out.date"),
        es("tools.calc.dates.out.weekday"),
        es("tools.calc.dates.out.weekday.sunday")
    );
    assert_eq!(dates.text.as_deref(), Some(expected_dates.as_str()));
    let Some(ResultView::Stats(stats)) = &dates.view else {
        panic!("calc.dates debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 2);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.dates.out.date"));
    assert_eq!(stats.items[0].value, "2027-01-03");
    let expected_dates_detail = format!(
        "{}: 2026-12-24 · {} 10 {}",
        es("tools.calc.dates.field.date"),
        es("tools.calc.dates.opt.add"),
        es("tools.calc.dates.opt.days")
    );
    assert_eq!(
        stats.items[0].detail.as_deref(),
        Some(expected_dates_detail.as_str())
    );
    assert!(!stats.items[1].hero);
    assert_eq!(stats.items[1].label, es("tools.calc.dates.out.weekday"));
    assert_eq!(
        stats.items[1].value,
        es("tools.calc.dates.out.weekday.sunday")
    );

    // Edad: años héroe y meses/días compactos.
    let age = run(
        &AgeCalc,
        ToolInput::new()
            .with("birth_date", "1990-05-15")
            .with("today", "2026-12-24"),
    )
    .unwrap();
    let expected_age = format!(
        "{}: 36\n{}: 7\n{}: 9",
        es("tools.calc.age.out.years"),
        es("tools.calc.age.out.months"),
        es("tools.calc.age.out.days")
    );
    assert_eq!(age.text.as_deref(), Some(expected_age.as_str()));
    let Some(ResultView::Stats(stats)) = &age.view else {
        panic!("calc.age debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 4);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.age.out.years"));
    assert_eq!(stats.items[0].value, "36");
    assert_eq!(
        stats.items[0].detail.as_deref(),
        Some("1990-05-15 → 2026-12-24")
    );
    assert_eq!(stats.items[1].label, es("tools.calc.age.out.months"));
    assert_eq!(stats.items[1].value, "7");
    assert_eq!(stats.items[2].label, es("tools.calc.age.out.days"));
    assert_eq!(stats.items[2].value, "9");
    assert_eq!(
        stats.items[3].label,
        es("tools.calc.date_diff.out.total_days")
    );
    let birth = NaiveDate::from_ymd_opt(1990, 5, 15).unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
    assert_eq!(stats.items[3].value, (today - birth).num_days().to_string());
    assert!(!stats.items[3].hero);

    // Diferencia entre fechas: días totales héroe + resto de métricas.
    let diff = run(
        &DateDiff,
        ToolInput::new()
            .with("start", "2026-12-01")
            .with("end", "2026-12-31"),
    )
    .unwrap();
    let expected_diff = format!(
        "{}: 30\n{}: 4\n{}: 2\n{}: 0.99",
        es("tools.calc.date_diff.out.total_days"),
        es("tools.calc.date_diff.out.weeks"),
        es("tools.calc.date_diff.out.extra_days"),
        es("tools.calc.date_diff.out.approx_months")
    );
    assert_eq!(diff.text.as_deref(), Some(expected_diff.as_str()));
    let Some(ResultView::Stats(stats)) = &diff.view else {
        panic!("calc.date_diff debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 4);
    assert!(stats.items[0].hero);
    assert_eq!(
        stats.items[0].label,
        es("tools.calc.date_diff.out.total_days")
    );
    assert_eq!(stats.items[0].value, "30");
    assert_eq!(
        stats.items[0].detail.as_deref(),
        Some("2026-12-01 → 2026-12-31")
    );
    assert_eq!(stats.items[1].label, es("tools.calc.date_diff.out.weeks"));
    assert_eq!(stats.items[1].value, "4");
    assert_eq!(
        stats.items[2].label,
        es("tools.calc.date_diff.out.extra_days")
    );
    assert_eq!(stats.items[2].value, "2");
    assert_eq!(
        stats.items[3].label,
        es("tools.calc.date_diff.out.approx_months")
    );
    assert_eq!(stats.items[3].value, "0.99");

    // Duración: total héroe + minutos y segundos compactos.
    let duration = run(
        &DurationCalc,
        ToolInput::new().with("a", "1:30:00").with("b", "0:45:30"),
    )
    .unwrap();
    let expected_duration = format!(
        "{}: 2:15:30\n{}: 135.5\n{}: 8130",
        es("tools.calc.time.out.total"),
        es("tools.calc.time.out.minutes"),
        es("tools.calc.time.out.seconds")
    );
    assert_eq!(duration.text.as_deref(), Some(expected_duration.as_str()));
    let Some(ResultView::Stats(stats)) = &duration.view else {
        panic!("calc.time debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 3);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.time.out.total"));
    assert_eq!(stats.items[0].value, "2:15:30");
    assert_eq!(stats.items[0].detail.as_deref(), Some("1:30:00 + 0:45:30"));
    assert_eq!(stats.items[1].label, es("tools.calc.time.out.minutes"));
    assert_eq!(stats.items[1].value, "135.5");
    assert_eq!(stats.items[2].label, es("tools.calc.time.out.seconds"));
    assert_eq!(stats.items[2].value, "8130");

    // Zonas horarias: héroe con la hora de destino y su desfase; origen e ISO debajo.
    let zone = run(
        &TimezoneConvert,
        ToolInput::new()
            .with("datetime", "2026-01-15 12:00")
            .with("from_tz", "Europe/Madrid")
            .with("to_tz", "America/New_York"),
    )
    .unwrap();
    let expected_zone = format!(
        "{}: 2026-01-15 12:00 +01:00\n{}: 2026-01-15 06:00 -05:00\n{}: 2026-01-15T06:00:00-05:00",
        es("tools.calc.timezone.out.from"),
        es("tools.calc.timezone.out.to"),
        es("tools.calc.timezone.out.to_iso"),
    );
    assert_eq!(zone.text.as_deref(), Some(expected_zone.as_str()));
    let Some(ResultView::Stats(stats)) = &zone.view else {
        panic!("calc.timezone debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 2);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.timezone.out.to"));
    assert_eq!(stats.items[0].value, "2026-01-15 06:00");
    assert_eq!(stats.items[0].unit.as_deref(), Some("-05:00"));
    let expected_origin = format!(
        "{}: 2026-01-15 12:00 +01:00",
        es("tools.calc.timezone.out.from")
    );
    assert_eq!(
        stats.items[0].detail.as_deref(),
        Some(expected_origin.as_str())
    );
    assert!(!stats.items[1].hero);
    assert_eq!(stats.items[1].label, es("tools.calc.timezone.out.to_iso"));
    assert_eq!(stats.items[1].value, "2026-01-15T06:00:00-05:00");

    // Formatos de hora: héroe con el formato de salida y detalle con la conversión.
    let to_12 = run(&TimeFormatConvert, ToolInput::new().with("time", "18:30")).unwrap();
    assert_eq!(to_12.text.as_deref(), Some("6:30 PM"));
    let Some(ResultView::Stats(stats)) = &to_12.view else {
        panic!("calc.time_format debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 1);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.time_format.out.to_12"));
    assert_eq!(stats.items[0].value, "6:30 PM");
    assert_eq!(stats.items[0].detail.as_deref(), Some("18:30 → 6:30 PM"));
    let to_24 = run(&TimeFormatConvert, ToolInput::new().with("time", "6:30 PM")).unwrap();
    assert_eq!(to_24.text.as_deref(), Some("18:30"));
    let Some(ResultView::Stats(stats)) = &to_24.view else {
        panic!("calc.time_format debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 1);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.time_format.out.to_24"));
    assert_eq!(stats.items[0].value, "18:30");
    assert_eq!(stats.items[0].detail.as_deref(), Some("6:30 PM → 18:30"));
}
