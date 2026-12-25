use super::*;
use crate::model::MS_PER_DAY;
use chrono::{NaiveDate, NaiveTime};

fn naive(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(h, min, 0)
        .unwrap()
}

fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
    local_to_ms(naive(y, m, d, h, min))
}

fn recurring(start: NaiveDateTime, duration_ms: i64, rule: &str) -> CalendarEvent {
    let start_ms = local_to_ms(start);
    let mut event = CalendarEvent::new("Recurrente", start_ms, start_ms + duration_ms);
    event.rrule = Some(rule.into());
    event
}

fn starts(occurrences: &[Occurrence]) -> Vec<i64> {
    occurrences.iter().map(|o| o.start).collect()
}

#[test]
fn evento_suelto_se_solapa_o_no() {
    let event = CalendarEvent::new("Suelto", 1_000, 2_000);
    assert_eq!(expand_event(&event, 1_500, 1_600).len(), 1);
    assert_eq!(expand_event(&event, 2_000, 3_000).len(), 0);
    assert_eq!(expand_event(&event, 0, 1_000).len(), 0);
    assert_eq!(expand_event(&event, 1_500, 1_500).len(), 0);
    // Una regla invalida se trata como evento suelto.
    let mut invalid = event.clone();
    invalid.rrule = Some("FREQ=SECONDLY".into());
    assert_eq!(expand_event(&invalid, 1_000, 3_000).len(), 1);
}

#[test]
fn diaria_con_intervalo_y_count() {
    let event = recurring(
        naive(2026, 3, 1, 9, 0),
        30 * 60_000,
        "FREQ=DAILY;INTERVAL=2;COUNT=3",
    );
    let all = expand_event(&event, local(2026, 2, 1, 0, 0), local(2026, 4, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 3, 1, 9, 0),
            local(2026, 3, 3, 9, 0),
            local(2026, 3, 5, 9, 0),
        ]
    );
    assert!(all.iter().all(|o| o.end == o.start + 30 * 60_000));
    assert!(all.iter().all(|o| o.event_id == event.id));

    // Solo la ocurrencia del dia 3 cae en el rango.
    let subset = expand_event(&event, local(2026, 3, 2, 0, 0), local(2026, 3, 4, 0, 0));
    assert_eq!(starts(&subset), vec![local(2026, 3, 3, 9, 0)]);
}

#[test]
fn semanal_con_byday_y_count() {
    // 2026-03-02 es lunes.
    let event = recurring(
        naive(2026, 3, 2, 8, 0),
        60 * 60_000,
        "FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=5",
    );
    let all = expand_event(&event, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 3, 2, 8, 0),
            local(2026, 3, 4, 8, 0),
            local(2026, 3, 6, 8, 0),
            local(2026, 3, 9, 8, 0),
            local(2026, 3, 11, 8, 0),
        ]
    );

    // Empezando en martes, los dias anteriores de esa semana no cuentan.
    let tuesday = recurring(
        naive(2026, 3, 3, 8, 0),
        60 * 60_000,
        "FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=3",
    );
    let all = expand_event(&tuesday, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 3, 4, 8, 0),
            local(2026, 3, 6, 8, 0),
            local(2026, 3, 9, 8, 0),
        ]
    );
}

#[test]
fn semanal_sin_byday_y_con_intervalo() {
    let event = recurring(naive(2026, 3, 2, 8, 0), 0, "FREQ=WEEKLY;INTERVAL=2;COUNT=3");
    let all = expand_event(&event, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 3, 2, 8, 0),
            local(2026, 3, 16, 8, 0),
            local(2026, 3, 30, 8, 0),
        ]
    );

    let byday = recurring(
        naive(2026, 3, 2, 8, 0),
        0,
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;COUNT=4;BYDAY=FR,MO",
    );
    let all = expand_event(&byday, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 3, 2, 8, 0),
            local(2026, 3, 6, 8, 0),
            local(2026, 3, 16, 8, 0),
            local(2026, 3, 20, 8, 0),
        ]
    );
}

#[test]
fn byday_invalido_se_ignora() {
    let event = recurring(naive(2026, 3, 4, 10, 0), 0, "FREQ=WEEKLY;BYDAY=XX;COUNT=2");
    let all = expand_event(&event, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    // Mismo dia de la semana que el inicio (miercoles).
    assert_eq!(
        starts(&all),
        vec![local(2026, 3, 4, 10, 0), local(2026, 3, 11, 10, 0)]
    );
}

#[test]
fn mensual_ajusta_al_ultimo_dia_y_anual_con_bisiesto() {
    let monthly = recurring(
        naive(2026, 1, 31, 10, 0),
        15 * 60_000,
        "FREQ=MONTHLY;COUNT=3",
    );
    let all = expand_event(&monthly, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 1, 31, 10, 0),
            local(2026, 2, 28, 10, 0),
            local(2026, 3, 31, 10, 0),
        ]
    );

    let yearly = recurring(naive(2024, 2, 29, 12, 0), 0, "FREQ=YEARLY;COUNT=3");
    let all = expand_event(&yearly, local(2024, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2024, 2, 29, 12, 0),
            local(2025, 2, 28, 12, 0),
            local(2026, 2, 28, 12, 0),
        ]
    );
}

#[test]
fn until_inclusivo_y_until_con_fecha_sola() {
    let event = recurring(
        naive(2026, 3, 1, 9, 0),
        0,
        "FREQ=DAILY;UNTIL=20260303T090000Z",
    );
    // UNTIL se expresa en UTC; se calcula el texto equivalente a la hora local objetivo.
    let target = local(2026, 3, 3, 9, 0);
    let until_text = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(target)
        .unwrap()
        .format("%Y%m%dT%H%M%SZ")
        .to_string();
    let rule = format!("FREQ=DAILY;UNTIL={until_text}");
    let event = CalendarEvent {
        rrule: Some(rule),
        ..event
    };
    let all = expand_event(&event, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![
            local(2026, 3, 1, 9, 0),
            local(2026, 3, 2, 9, 0),
            local(2026, 3, 3, 9, 0),
        ]
    );

    // Todo el dia con UNTIL=YYYYMMDD incluye el dia entero.
    let start = local(2026, 3, 1, 0, 0);
    let mut all_day = CalendarEvent::new("Festivo", start, start + MS_PER_DAY);
    all_day.all_day = true;
    all_day.rrule = Some("FREQ=DAILY;UNTIL=20260303".into());
    let all = expand_event(&all_day, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(all.len(), 3);
    for (occurrence, day) in all.iter().zip(1..=3) {
        assert_eq!(occurrence.start, local(2026, 3, day, 0, 0));
        assert_eq!(occurrence.end, local(2026, 3, day + 1, 0, 0));
        assert!(occurrence.all_day);
    }
}

#[test]
fn todo_el_dia_recurrente_conserva_medianoche_local() {
    let start = local(2026, 3, 2, 0, 0);
    let mut event = CalendarEvent::new("Diario", start, local(2026, 3, 3, 0, 0));
    event.all_day = true;
    event.rrule = Some("FREQ=WEEKLY;BYDAY=MO,WE;COUNT=3".into());
    let all = expand_event(&event, local(2026, 1, 1, 0, 0), local(2027, 1, 1, 0, 0));
    assert_eq!(all.len(), 3);
    for occurrence in &all {
        let local_start = ms_to_local(occurrence.start);
        assert_eq!(local_start.time(), NaiveTime::MIN);
        assert_eq!(
            local_start.date(),
            ms_to_local(occurrence.end).date().pred_opt().unwrap()
        );
        assert_eq!(occurrence.end, local_day_bounds(occurrence.start).1);
    }
}

#[test]
fn rangos_lejanos_no_cuelgan_y_respetan_topes() {
    // Diaria desde 1970: solo se generan las del rango pedido.
    let old = recurring(naive(1970, 1, 1, 0, 0), 0, "FREQ=DAILY");
    let week = expand_event(&old, local(2026, 1, 5, 0, 0), local(2026, 1, 12, 0, 0));
    assert_eq!(week.len(), 7);

    // COUNT enorme: tope duro de ocurrencias devueltas.
    let many = recurring(naive(2026, 1, 1, 0, 0), 0, "FREQ=DAILY;COUNT=5000");
    let all = expand_event(&many, local(2026, 1, 1, 0, 0), local(2046, 1, 1, 0, 0));
    assert_eq!(all.len(), MAX_OCCURRENCES);

    // Sin COUNT ni UNTIL y con rango enorme: termina y no supera el tope.
    let endless = recurring(naive(2026, 1, 1, 0, 0), 0, "FREQ=DAILY");
    let all = expand_event(&endless, local(2026, 1, 1, 0, 0), i64::MAX);
    assert_eq!(all.len(), MAX_OCCURRENCES);

    // Intervalo cero o basura: se usa 1.
    let fixed = recurring(naive(2026, 1, 1, 0, 0), 0, "FREQ=DAILY;INTERVAL=0;COUNT=2");
    let all = expand_event(&fixed, local(2026, 1, 1, 0, 0), local(2026, 2, 1, 0, 0));
    assert_eq!(
        starts(&all),
        vec![local(2026, 1, 1, 0, 0), local(2026, 1, 2, 0, 0)]
    );
}

#[test]
fn expand_range_mezcla_sueltos_y_recurrentes_ordenados() {
    let single = CalendarEvent::new("Suelto", local(2026, 3, 3, 12, 0), local(2026, 3, 3, 13, 0));
    let weekly = recurring(
        naive(2026, 3, 2, 8, 0),
        30 * 60_000,
        "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=3",
    );
    let fuera = CalendarEvent::new("Fuera", local(2025, 1, 1, 0, 0), local(2025, 1, 1, 1, 0));

    let events = vec![weekly.clone(), single.clone(), fuera];
    let all = expand_range(&events, local(2026, 3, 1, 0, 0), local(2026, 3, 10, 0, 0));
    let order: Vec<(i64, &str)> = all.iter().map(|o| (o.start, o.event_id.as_str())).collect();
    assert_eq!(
        order,
        vec![
            (local(2026, 3, 2, 8, 0), weekly.id.as_str()),
            (local(2026, 3, 3, 12, 0), single.id.as_str()),
            (local(2026, 3, 4, 8, 0), weekly.id.as_str()),
            (local(2026, 3, 9, 8, 0), weekly.id.as_str()),
        ]
    );
}
