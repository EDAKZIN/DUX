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
