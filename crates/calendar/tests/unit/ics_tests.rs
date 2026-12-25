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
