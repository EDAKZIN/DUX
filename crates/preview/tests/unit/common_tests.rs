use super::*;

#[test]
fn format_time_ms_rellena_horas_minutos_segundos_y_milisegundos() {
    assert_eq!(format_time_ms(0), "00:00:00.000");
    assert_eq!(format_time_ms(999), "00:00:00.999");
    assert_eq!(format_time_ms(59_999), "00:00:59.999");
    assert_eq!(format_time_ms(3_723_456), "01:02:03.456");
    assert_eq!(format_time_ms(36_000_000), "10:00:00.000");
}

#[test]
fn tr_usa_el_respaldo_si_la_clave_no_existe() {
    assert_eq!(
        tr("preview.clave.que.no.existe.en.locales", "Respaldo"),
        "Respaldo"
    );
}

#[test]
fn tr_args_sustituye_todos_los_marcadores() {
    let text = tr_args(
        "preview.clave.que.no.existe.args",
        "{a} de {b} ({a})",
        &[("a", "3"), ("b", "7")],
    );
    assert_eq!(text, "3 de 7 (3)");
}

#[test]
fn nombre_de_archivo_y_extension() {
    use std::path::Path;
    assert_eq!(file_name(Path::new("C:\\datos\\foto.png")), "foto.png");
    assert_eq!(file_name(Path::new("sin_nombre")), "sin_nombre");
}
