use super::*;
use std::thread::sleep;
use std::time::Duration;

#[test]
fn formato_mm_ss_cc_y_horas() {
    assert_eq!(format_stopwatch(0), "00:00.00");
    assert_eq!(format_stopwatch(9), "00:00.00");
    assert_eq!(format_stopwatch(10), "00:00.01");
    assert_eq!(format_stopwatch(1230), "00:01.23");
    assert_eq!(format_stopwatch(59_999), "00:59.99");
    assert_eq!(format_stopwatch(60_000), "01:00.00");
    assert_eq!(format_stopwatch(3_599_990), "59:59.99");
    assert_eq!(format_stopwatch(3_600_000), "01:00:00.00");
    assert_eq!(format_stopwatch(3_661_230), "01:01:01.23");
    assert_eq!(format_stopwatch(36_000_000), "10:00:00.00");
}

#[test]
fn iniciar_pausar_reanudar_reiniciar() {
    let mut watch = Stopwatch::new();
    assert!(!watch.is_running());
    assert_eq!(watch.elapsed_ms(), 0);
    assert!(!watch.has_progress());
    assert!(watch.lap().is_none());

    watch.start();
    assert!(watch.is_running());
    sleep(Duration::from_millis(25));
    let running = watch.elapsed_ms();
    assert!(running >= 15, "el cronómetro avanzó {running} ms");
    assert!(watch.has_progress());

    watch.pause();
    assert!(!watch.is_running());
    let paused = watch.elapsed_ms();
    sleep(Duration::from_millis(15));
    assert_eq!(watch.elapsed_ms(), paused, "en pausa no corre");

    // Reanudar continúa desde el tiempo acumulado.
    watch.toggle();
    assert!(watch.is_running());
    sleep(Duration::from_millis(15));
    watch.toggle();
    assert!(!watch.is_running());
    assert!(watch.elapsed_ms() >= paused + 10);

    watch.reset();
    assert!(!watch.is_running());
    assert_eq!(watch.elapsed_ms(), 0);
    assert!(watch.laps().is_empty());
    assert!(!watch.has_progress());
}

#[test]
fn vueltas_acumulan_total_y_diferencia() {
    let mut watch = Stopwatch::new();
    watch.start();
    sleep(Duration::from_millis(20));
    let first = watch.lap().expect("primera vuelta");
    assert!(first.total_ms >= 15);
    assert_eq!(first.split_ms, first.total_ms);

    sleep(Duration::from_millis(20));
    let second = watch.lap().expect("segunda vuelta");
    assert!(second.total_ms > first.total_ms);
    assert_eq!(second.split_ms, second.total_ms - first.total_ms);

    sleep(Duration::from_millis(10));
    let third = watch.lap().expect("tercera vuelta");
    assert_eq!(third.split_ms, third.total_ms - second.total_ms);
    assert_eq!(watch.laps().len(), 3);
    assert_eq!(watch.laps()[0], first);
    assert_eq!(watch.laps()[2], third);

    // Las vueltas sobreviven a pausa y se borran al reiniciar.
    watch.pause();
    assert_eq!(watch.laps().len(), 3);
    watch.reset();
    assert!(watch.laps().is_empty());
    // Recién reiniciado no se puede sacar vuelta a cero.
    assert!(watch.lap().is_none());
}

#[test]
fn muchas_vueltas_sin_panico() {
    let mut watch = Stopwatch::new();
    watch.start();
    sleep(Duration::from_millis(5));
    for _ in 0..50 {
        watch.lap();
    }
    assert_eq!(watch.laps().len(), 50);
    for pair in watch.laps().windows(2) {
        assert!(pair[1].total_ms >= pair[0].total_ms);
        assert_eq!(pair[1].split_ms, pair[1].total_ms - pair[0].total_ms);
    }
}
