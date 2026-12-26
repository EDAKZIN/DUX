use super::*;
use std::sync::atomic::AtomicUsize;

#[test]
fn extrapolacion_del_timeline() {
    // A velocidad normal avanza con el reloj local y se satura en la duración.
    assert_eq!(extrapolate_rate(30_000, 500, 1.0, 120_000, true), 30_500);
    assert_eq!(extrapolate_rate(119_800, 500, 1.0, 120_000, true), 120_000);
    // Con velocidad ajustada avanza solo esa fracción del tiempo.
    assert_eq!(extrapolate_rate(30_000, 1_000, 0.9, 120_000, true), 30_900);
    assert_eq!(extrapolate_rate(30_000, 1_000, 1.1, 120_000, true), 31_100);
    // Redondeo al milisegundo más cercano.
    assert_eq!(extrapolate_rate(30_000, 333, 0.9, 0, true), 30_300);
    assert_eq!(extrapolate_rate(30_000, 5, 0.5, 0, true), 30_003);
    // Sin duración conocida no hay tope.
    assert_eq!(extrapolate_rate(30_000, 500, 1.0, 0, true), 30_500);
    // En pausa o detenido devuelve la base sin avanzar.
    assert_eq!(extrapolate_rate(30_000, 5_000, 1.1, 120_000, false), 30_000);
    assert_eq!(extrapolate_rate(0, 1_000, 1.0, 0, false), 0);
    // El tiempo cero no cambia la posición y la suma no desborda.
    assert_eq!(extrapolate_rate(30_000, 0, 1.0, 0, true), 30_000);
    assert_eq!(extrapolate_rate(u64::MAX, 10, 1.0, 0, true), u64::MAX);
    assert_eq!(extrapolate_rate(u64::MAX, 10, 1.0, 60_000, true), 60_000);
    // La saturación en la duración también aplica con velocidad acelerada.
    assert_eq!(
        extrapolate_rate(119_950, 1_000, 1.1, 120_000, true),
        120_000
    );
}

#[test]
fn reanclaje_suave_por_desfase_de_lectura() {
    // Lectura 300 ms por delante: no salta, acelera al máximo (+10 %).
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 31_300, true);
    assert_eq!(base, 31_000);
    assert!((rate - 1.10).abs() < 1e-9);
    // Lectura 400 ms por detrás: no retrocede, frena al mínimo (-10 %).
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 30_600, true);
    assert_eq!(base, 31_000);
    assert!((rate - 0.90).abs() < 1e-9);
    // Desfase intermedio: el ajuste es diff / 2000 sin tocar los topes.
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 31_100, true);
    assert_eq!(base, 31_000);
    assert!((rate - 1.05).abs() < 1e-9);
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 30_900, true);
    assert_eq!(base, 31_000);
    assert!((rate - 0.95).abs() < 1e-9);
    // Desfase dentro de la banda muerta: mantiene velocidad para no oscilar.
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 31_030, true);
    assert_eq!(base, 31_000);
    assert_eq!(rate, 1.0);
}

#[test]
fn reanclaje_exacto_en_saltos_pausa_y_redondeo() {
    // Más de 1200 ms por delante: salto real (seek hacia delante).
    assert_eq!(reanchor(30_000, 1_000, 1.0, 32_500, true), (32_500, 1.0));
    // Más de 1200 ms por detrás: salto real (seek hacia atrás).
    assert_eq!(reanchor(30_000, 1_000, 1.0, 20_000, true), (20_000, 1.0));
    // Justo en el umbral todavía no es salto: corrige con la velocidad limitada.
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 32_200, true);
    assert_eq!(base, 31_000);
    assert!((rate - 1.10).abs() < 1e-9);
    let (base, rate) = reanchor(30_000, 1_000, 1.0, 29_800, true);
    assert_eq!(base, 31_000);
    assert!((rate - 0.90).abs() < 1e-9);
    // En pausa la posición es la real, sin extrapolar ni suavizar.
    assert_eq!(reanchor(30_000, 1_000, 1.1, 29_000, false), (29_000, 1.0));
    assert_eq!(reanchor(30_000, 1_000, 0.9, 31_000, false), (31_000, 1.0));
    // Redondeo del nuevo anclaje al milisegundo más cercano.
    let (base, rate) = reanchor(30_000, 333, 0.9, 30_300, true);
    assert_eq!(base, 30_300);
    assert_eq!(rate, 1.0);
    // Valores extremos sin desbordar.
    assert_eq!(reanchor(u64::MAX, 10, 1.0, 0, true), (0, 1.0));
    let (base, _) = reanchor(u64::MAX, 10, 1.0, u64::MAX, true);
    assert_eq!(base, u64::MAX);
}

/// Época UTC falsa para las pruebas (2023-11-14).
const T0: u64 = 1_700_000_000_000;

fn reading(
    position_ms: u64,
    duration_ms: u64,
    last_updated_ms: u64,
    state: TransportState,
) -> TimelineReading {
    TimelineReading {
        position_ms,
        duration_ms,
        last_updated_ms,
        state,
    }
}

/// Simula la barra mientras un reproductor publica timeline cada `period_ms` con
/// `Position` y `LastUpdatedTime` estancados entre publicaciones; las lecturas del
/// worker llegan cada ~1 s con desfase. Devuelve el error máximo respecto al reloj.
fn simulate_publisher(period_ms: u64, total_ms: u64, read_offset_ms: u64) -> u64 {
    let mut core = TimelineCore::new();
    assert!(core.apply(0, T0, reading(0, 240_000, T0, TransportState::Playing)));
    let mut next_read = if read_offset_ms == 0 {
        1_000
    } else {
        read_offset_ms
    };
    let mut last = 0u64;
    let mut max_error = 0u64;
    for t in (55..=total_ms).step_by(55) {
        if t >= next_read {
            next_read += 1_000;
            let updated = (t / period_ms) * period_ms;
            core.apply(
                t,
                T0 + t,
                reading(updated, 240_000, T0 + updated, TransportState::Playing),
            );
        }
        let shown = core.position(t);
        assert!(shown >= last, "retroceso en t={t}: {shown} < {last}");
        max_error = max_error.max(shown.abs_diff(t));
        last = shown;
    }
    max_error
}

#[test]
fn posicion_efectiva_desde_last_updated_time() {
    // Sonando: Position es la posición en LastUpdatedTime; se suma el tiempo desde entonces.
    assert_eq!(
        effective_position(T0 + 5_000, 30_000, T0 + 2_500, 120_000, true),
        32_500
    );
    // En pausa se devuelve Position tal cual, sin extrapolar.
    assert_eq!(
        effective_position(T0 + 5_000, 30_000, T0 + 2_500, 120_000, false),
        30_000
    );
    // Marca en el futuro o ausente: no se suma nada.
    assert_eq!(
        effective_position(T0 + 5_000, 30_000, T0 + 6_000, 120_000, true),
        30_000
    );
    assert_eq!(
        effective_position(T0 + 5_000, 30_000, 0, 120_000, true),
        30_000
    );
    // Se acota a la duración conocida y satura sin desbordar.
    assert_eq!(
        effective_position(T0 + 50_000, 119_000, T0, 120_000, true),
        120_000
    );
    assert_eq!(effective_position(u64::MAX, u64::MAX, 1, 0, true), u64::MAX);
    // Sin duración conocida no hay tope.
    assert_eq!(
        effective_position(T0 + 5_000, 30_000, T0 + 2_500, 0, true),
        32_500
    );
    assert_eq!(
        effective_position(T0 + 5_000, 30_000, T0 + 2_500, 0, false),
        30_000
    );
}

#[test]
fn simulacion_spotify_timeline_estancado_sin_saltos() {
    // Publica timeline cada 4 s con Position estancado entre publicaciones.
    assert!(simulate_publisher(4_000, 20_000, 0) <= 2);
    // Publicaciones cada 5 s y lecturas con desfase respecto al segundo exacto.
    assert!(simulate_publisher(5_000, 20_000, 700) <= 2);
    assert!(simulate_publisher(4_000, 20_000, 2_300) <= 2);
}

#[test]
fn lectura_estancada_no_mueve_la_barra() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    core.apply(
        1_000,
        T0 + 1_000,
        reading(1_000, 200_000, T0 + 1_000, TransportState::Playing),
    );
    // Misma marca de tiempo repetida: se ignora y sigue el reloj local.
    core.apply(
        2_000,
        T0 + 2_000,
        reading(500, 200_000, T0 + 1_000, TransportState::Playing),
    );
    core.apply(
        3_000,
        T0 + 3_000,
        reading(500, 200_000, T0 + 1_000, TransportState::Playing),
    );
    assert_eq!(core.position(3_000), 3_000);
    // Marca más antigua que la última vista: también se ignora.
    core.apply(
        4_000,
        T0 + 4_000,
        reading(500, 200_000, T0, TransportState::Playing),
    );
    assert_eq!(core.position(4_000), 4_000);
    // Una marca nueva con la posición efectiva correcta mantiene velocidad normal.
    core.apply(
        4_000,
        T0 + 4_000,
        reading(4_000, 200_000, T0 + 4_000, TransportState::Playing),
    );
    assert_eq!(core.rate, 1.0);
    assert_eq!(core.position(5_000), 5_000);
}

#[test]
fn pausa_y_reanudacion() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    assert_eq!(core.position(5_000), 5_000);
    // Pausa con timeline actualizado: la barra se congela en la posición leída.
    assert!(core.apply(
        5_000,
        T0 + 5_000,
        reading(5_000, 200_000, T0 + 5_000, TransportState::Paused)
    ));
    assert_eq!(core.position(8_000), 5_000);
    // Reanuda con marca nueva: sigue desde la posición de pausa.
    assert!(core.apply(
        10_000,
        T0 + 10_000,
        reading(5_000, 200_000, T0 + 10_000, TransportState::Playing)
    ));
    assert_eq!(core.position(10_000), 5_000);
    assert_eq!(core.position(11_500), 6_500);
    // Pausa y reanudación sin marca nueva (sigue la de la pausa): no cuenta la pausa.
    assert!(core.apply(
        12_000,
        T0 + 12_000,
        reading(7_000, 200_000, T0 + 12_000, TransportState::Paused)
    ));
    assert_eq!(core.position(20_000), 7_000);
    assert!(core.apply(
        30_000,
        T0 + 30_000,
        reading(7_000, 200_000, T0 + 12_000, TransportState::Playing)
    ));
    assert_eq!(core.position(30_000), 7_000);
    assert_eq!(core.position(31_000), 8_000);
}

#[test]
fn pausa_con_timeline_estancado_no_retrocede() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    // Llega el aviso de pausa antes de que el reproductor publique el timeline.
    core.apply(
        5_000,
        T0 + 5_000,
        reading(0, 200_000, T0, TransportState::Paused),
    );
    assert_eq!(core.position(6_000), 5_000);
    assert_eq!(core.position(9_000), 5_000);
    // Después llega el timeline de pausa y se ajusta a la posición real.
    core.apply(
        9_100,
        T0 + 9_100,
        reading(5_000, 200_000, T0 + 5_000, TransportState::Paused),
    );
    assert_eq!(core.position(12_000), 5_000);
    // Una lectura nueva en pausa (por ejemplo, seek) se acepta tal cual.
    core.apply(
        12_100,
        T0 + 12_100,
        reading(5_200, 200_000, T0 + 12_000, TransportState::Paused),
    );
    assert_eq!(core.position(13_000), 5_200);
}

#[test]
fn pausar_no_retrocede_por_desfase_pequeno_pero_si_acepta_seek_grande() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    // 100 ms por detrás de lo mostrado al pausar: se queda donde estaba la barra.
    core.apply(
        5_000,
        T0 + 5_000,
        reading(4_900, 200_000, T0 + 5_000, TransportState::Paused),
    );
    assert_eq!(core.position(6_000), 5_000);
    // Seek atrás confirmado (> 1200 ms) justo antes de pausar: se acepta.
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    core.apply(
        5_000,
        T0 + 5_000,
        reading(3_000, 200_000, T0 + 5_000, TransportState::Paused),
    );
    assert_eq!(core.position(6_000), 3_000);
}

#[test]
fn seek_real_y_correccion_suave() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 300_000, T0, TransportState::Playing));
    // Seek hacia delante: marca nueva y salto > 1200 ms, se acepta.
    core.apply(
        2_000,
        T0 + 2_000,
        reading(90_000, 300_000, T0 + 2_000, TransportState::Playing),
    );
    assert_eq!(core.position(2_000), 90_000);
    // Desfase pequeño (+700 ms): no salta; acelera al +10 % sin retroceder.
    core.apply(
        3_000,
        T0 + 3_000,
        reading(91_700, 300_000, T0 + 3_000, TransportState::Playing),
    );
    assert_eq!(core.position(3_000), 91_000);
    assert!((core.rate - MAX_RATE).abs() < 1e-9);
    // Desfase pequeño (-200 ms): frena al -10 % sin retroceder.
    core.apply(
        4_000,
        T0 + 4_000,
        reading(91_900, 300_000, T0 + 4_000, TransportState::Playing),
    );
    assert_eq!(core.position(4_000), 92_100);
    assert!((core.rate - MIN_RATE).abs() < 1e-9);
    // Vuelve a coincidir: velocidad normal.
    core.apply(
        5_000,
        T0 + 5_000,
        reading(93_000, 300_000, T0 + 5_000, TransportState::Playing),
    );
    assert_eq!(core.position(5_000), 93_000);
    assert_eq!(core.rate, 1.0);
    // Seek hacia atrás: salto > 1200 ms, se acepta el retroceso.
    core.apply(
        6_000,
        T0 + 6_000,
        reading(1_000, 300_000, T0 + 6_000, TransportState::Playing),
    );
    assert_eq!(core.position(6_000), 1_000);
    assert_eq!(core.rate, 1.0);
}

#[test]
fn la_correccion_de_velocidad_termina_a_los_dos_segundos() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    // Lectura efectiva 500 ms por delante: acelera al +10 % durante 2 s.
    core.apply(
        1_000,
        T0 + 1_000,
        reading(1_500, 200_000, T0 + 1_000, TransportState::Playing),
    );
    assert_eq!(core.position(1_000), 1_000);
    assert!((core.rate - MAX_RATE).abs() < 1e-9);
    // A los 2 s de corrección (t=3000) la velocidad vuelve a 1.0.
    assert_eq!(core.position(3_000), 3_200);
    assert_eq!(core.position(4_000), 4_200);
}

#[test]
fn estados_transitorios_y_cambio_de_pista() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    // Changing con timeline nuevo: no reancla ni cambia la velocidad.
    core.apply(
        2_000,
        T0 + 2_000,
        reading(0, 200_000, T0 + 2_000, TransportState::Transient),
    );
    assert_eq!(core.position(2_000), 2_000);
    assert_eq!(core.position(2_500), 2_500);
    // Al volver a Playing con marca nueva se aplica la posición efectiva.
    core.apply(
        3_000,
        T0 + 3_000,
        reading(3_000, 200_000, T0 + 3_000, TransportState::Playing),
    );
    assert_eq!(core.position(3_000), 3_000);
    // Empezar en Opened/Changing no mueve la barra.
    let mut opened = TimelineCore::new();
    opened.force_apply(
        1_000,
        T0 + 1_000,
        reading(0, 200_000, T0 + 1_000, TransportState::Transient),
    );
    opened.apply(
        2_000,
        T0 + 2_000,
        reading(50_000, 200_000, T0 + 2_000, TransportState::Transient),
    );
    assert_eq!(opened.position(2_000), 0);
    // Cambio de pista real: ancla en seco a la posición efectiva nueva.
    core.force_apply(
        4_000,
        T0 + 4_000,
        reading(0, 180_000, T0 + 4_000, TransportState::Playing),
    );
    assert_eq!(core.position(5_000), 1_000);
    assert_eq!(core.duration_ms, 180_000);
    // En pausa, un cambio de pista ancla a la posición leída sin avanzar.
    core.force_apply(
        6_000,
        T0 + 6_000,
        reading(10_000, 180_000, T0 + 6_000, TransportState::Paused),
    );
    assert_eq!(core.position(7_000), 10_000);
}

#[test]
fn sin_marca_de_tiempo_se_usa_position_y_se_ignoran_lecturas_estancadas() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, 0, TransportState::Playing));
    assert_eq!(core.position(1_000), 1_000);
    core.apply(
        1_000,
        T0 + 1_000,
        reading(1_000, 200_000, 0, TransportState::Playing),
    );
    assert_eq!(core.position(1_000), 1_000);
    core.apply(
        2_000,
        T0 + 2_000,
        reading(2_000, 200_000, 0, TransportState::Playing),
    );
    assert_eq!(core.position(2_000), 2_000);
    // Position estancada sin marca: sigue el reloj local.
    core.apply(
        3_000,
        T0 + 3_000,
        reading(2_000, 200_000, 0, TransportState::Playing),
    );
    core.apply(
        4_000,
        T0 + 4_000,
        reading(2_000, 200_000, 0, TransportState::Playing),
    );
    assert_eq!(core.position(4_000), 4_000);
    // Una fecha anterior a 1970 se trata como marca ausente.
    assert_eq!(effective_position(T0, 5_000, 0, 0, true), 5_000);
}

#[test]
fn duracion_desconocida_y_cero() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(100, 0, T0, TransportState::Playing));
    // Sin duración no hay tope.
    assert_eq!(core.position(1_000), 1_100);
    // Cuando llega la duración se acota la posición mostrada.
    core.apply(
        1_000,
        T0 + 1_000,
        reading(100, 1_000, T0, TransportState::Playing),
    );
    assert_eq!(core.position(1_000), 1_000);
    // Duración 0 en pausa no altera la posición.
    let mut paused = TimelineCore::new();
    paused.apply(0, T0 + 1_000, reading(500, 0, T0, TransportState::Paused));
    assert_eq!(paused.position(2_000), 500);
}

#[test]
fn reiniciar_limpia_el_estado() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 200_000, T0, TransportState::Playing));
    core.apply(
        3_000,
        T0 + 3_000,
        reading(3_000, 200_000, T0 + 3_000, TransportState::Playing),
    );
    core.reset(4_000);
    assert_eq!(core.position(10_000), 0);
    // Tras reiniciar, una lectura con marca antigua se acepta como primera.
    core.apply(
        4_000,
        T0 + 4_000,
        reading(500, 200_000, T0 + 1_000, TransportState::Paused),
    );
    assert_eq!(core.position(5_000), 500);
}

#[test]
fn arranca_sin_sesion_y_se_detiene_ordenadamente() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let media = match SystemMedia::start(Box::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })) {
        Ok(media) => media,
        Err(error) => panic!("start no debe fallar: {error}"),
    };
    // Sin sesión activa la instantánea es válida (normalmente Closed).
    let snapshot = media.snapshot();
    assert!(snapshot.duration_ms == 0 || snapshot.position_ms <= snapshot.duration_ms);

    // Los controles no bloquean ni fallan aunque no haya sesión.
    media.play_pause();
    media.previous();
    media.next();
    // Un seek, aleatorio o repetición sin sesión se rechazan sin bloquear.
    assert!(!media.seek(1_000));
    assert!(!media.set_shuffle(true));
    assert!(!media.cycle_repeat());

    let started = Instant::now();
    media.stop();
    assert!(media.is_stopped());
    assert!(started.elapsed() < Duration::from_secs(3));
    // Tras detenerse, las peticiones nuevas se rechazan.
    assert!(!media.seek(1_000));
    assert!(!media.set_shuffle(true));
    assert!(!media.cycle_repeat());
    // stop es idempotente y Drop no vuelve a bloquear.
    media.stop();
    drop(media);
}

#[test]
fn seek_propio_ancla_y_ignora_lecturas_anteriores() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 300_000, T0, TransportState::Playing));
    // A los 10 s se busca a 100 s: la barra salta al destino y sigue avanzando.
    core.seek_to(10_000, 100_000, true);
    assert_eq!(core.position(10_000), 100_000);
    assert_eq!(core.position(11_000), 101_000);
    // Una lectura fresca que aún refleja la posición anterior se descarta.
    assert!(!core.apply(
        10_500,
        T0 + 10_500,
        reading(10_500, 300_000, T0 + 10_500, TransportState::Playing)
    ));
    assert_eq!(core.position(10_500), 100_500);
    // Llega la lectura nueva del reproductor: coincide y se vuelve a aplicar.
    assert!(core.apply(
        11_000,
        T0 + 11_000,
        reading(101_000, 300_000, T0 + 11_000, TransportState::Playing)
    ));
    assert_eq!(core.position(11_000), 101_000);
    assert_eq!(core.rate, 1.0);
    assert_eq!(core.seek_guard_until_ms, 0);
    // El destino se limita a la duración conocida.
    core.seek_to(12_000, 500_000, true);
    assert_eq!(core.position(12_000), 300_000);
}

#[test]
fn seek_en_pausa_conserva_el_destino_hasta_lectura_nueva() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(20_000, 200_000, T0, TransportState::Paused));
    core.seek_to(1_000, 90_000, false);
    assert_eq!(core.position(2_000), 90_000);
    // Lectura fresca con la posición vieja (anterior al seek): se descarta.
    assert!(!core.apply(
        1_200,
        T0 + 1_200,
        reading(21_000, 200_000, T0 + 1_200, TransportState::Paused)
    ));
    assert_eq!(core.position(1_300), 90_000);
    // El reproductor publica el destino: se acepta y se limpia la guarda.
    assert!(core.apply(
        1_500,
        T0 + 1_500,
        reading(90_000, 200_000, T0 + 1_500, TransportState::Paused)
    ));
    assert_eq!(core.position(1_600), 90_000);
    assert_eq!(core.seek_guard_until_ms, 0);
}

#[test]
fn guarda_de_seek_vence_y_acepta_saltos_posteriores() {
    let mut core = TimelineCore::new();
    core.apply(0, T0, reading(0, 300_000, T0, TransportState::Playing));
    core.seek_to(10_000, 200_000, true);
    // Dentro de la guarda se ignora una lectura que contradice el seek.
    assert!(!core.apply(
        10_200,
        T0 + 10_200,
        reading(10_200, 300_000, T0 + 10_200, TransportState::Playing)
    ));
    // Pasada la ventana de guarda (1,5 s), un salto desde otra app se acepta.
    assert!(core.apply(
        12_000,
        T0 + 12_000,
        reading(5_000, 300_000, T0 + 12_000, TransportState::Playing)
    ));
    assert_eq!(core.position(12_000), 5_000);
    // Un cambio de pista real limpia la guarda y ancla en seco.
    core.seek_to(13_000, 150_000, true);
    core.force_apply(
        14_000,
        T0 + 14_000,
        reading(0, 180_000, T0 + 14_000, TransportState::Playing),
    );
    assert_eq!(core.seek_guard_until_ms, 0);
    assert_eq!(core.position(15_000), 1_000);
}

/// Sonda manual contra la sesión GSMTC real del sistema (útil para comprobar seek,
/// aleatorio y repetir con un reproductor abierto). Sin `DUX_MUSIC_PROBE=1` solo imprime
/// la instantánea; con `DUX_MUSIC_PROBE=1` además prueba los controles y los restaura.
#[test]
#[ignore = "sonda manual con DUX_MUSIC_PROBE=1 (usa la sesión real del sistema)"]
fn sondeo_real_gsmtc() {
    let media = SystemMedia::start(Box::new(|| {})).expect("start");
    thread::sleep(Duration::from_millis(1200));
    let snapshot = media.snapshot();
    println!("snapshot: {snapshot:?}");
    // Listado de solo lectura de todas las sesiones GSMTC y sus capacidades.
    {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls as Controls;
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Ok(manager) = SessionManager::RequestAsync().and_then(|operation| operation.join())
            && let Ok(sessions) = manager.GetSessions()
        {
            for index in 0..sessions.Size().unwrap_or(0) {
                let Ok(session) = sessions.GetAt(index) else {
                    continue;
                };
                let source = session
                    .SourceAppUserModelId()
                    .map(|id| id.to_string_lossy())
                    .unwrap_or_default();
                let info = session.GetPlaybackInfo().ok();
                let flag = |f: fn(&Controls) -> windows::core::Result<bool>| {
                    info.as_ref()
                        .and_then(|info| info.Controls().ok())
                        .and_then(|controls| f(&controls).ok())
                        .unwrap_or(false)
                };
                let status = info
                    .as_ref()
                    .and_then(|info| info.PlaybackStatus().ok())
                    .map(|status| status.0)
                    .unwrap_or(-1);
                let shuffle = info.as_ref().and_then(|info| info.IsShuffleActive().ok());
                let shuffle = shuffle.and_then(|value| value.Value().ok());
                let repeat = info.as_ref().and_then(|info| info.AutoRepeatMode().ok());
                let repeat = repeat.and_then(|value| value.Value().ok());
                println!(
                    "session[{index}] source={source} status={status} play={} pause={} next={} prev={} seek={} shuffle_ctrl={} shuffle={shuffle:?} repeat_ctrl={} repeat={repeat:?}",
                    flag(|c| c.IsPlayEnabled()),
                    flag(|c| c.IsPauseEnabled()),
                    flag(|c| c.IsNextEnabled()),
                    flag(|c| c.IsPreviousEnabled()),
                    flag(|c| c.IsPlaybackPositionEnabled()),
                    flag(|c| c.IsShuffleEnabled()),
                    flag(|c| c.IsRepeatEnabled()),
                );
            }
        }
    }
    if std::env::var("DUX_MUSIC_PROBE").as_deref() != Ok("1") {
        media.stop();
        return;
    }
    let original = snapshot.position_ms;
    if snapshot.can_seek && snapshot.duration_ms > 0 {
        let target = (original + 10_000).min(snapshot.duration_ms.saturating_sub(2_000));
        let accepted = media.seek(target);
        thread::sleep(Duration::from_millis(900));
        println!(
            "seek({target}) accepted={accepted} -> {:?}",
            media.snapshot()
        );
        let back = media.seek(original);
        thread::sleep(Duration::from_millis(700));
        println!("seek({original}) accepted={back} -> {:?}", media.snapshot());
    }
    if snapshot.can_shuffle {
        let on = !snapshot.shuffle.unwrap_or(false);
        let accepted = media.set_shuffle(on);
        thread::sleep(Duration::from_millis(700));
        println!(
            "set_shuffle({on}) accepted={accepted} -> {:?}",
            media.snapshot().shuffle
        );
        let back = media.set_shuffle(!on);
        thread::sleep(Duration::from_millis(500));
        println!(
            "set_shuffle({}) accepted={back} -> {:?}",
            !on,
            media.snapshot().shuffle
        );
    }
    if snapshot.can_repeat {
        for step in 1..=3 {
            let accepted = media.cycle_repeat();
            thread::sleep(Duration::from_millis(700));
            println!(
                "cycle_repeat #{step} accepted={accepted} -> {:?}",
                media.snapshot().repeat
            );
        }
    }
    // Opcional: prueba aleatorio/repetir sobre cualquier sesión que los anuncie (p. ej.
    // Spotify en segundo plano) y restaura su estado original.
    if std::env::var("DUX_MUSIC_PROBE_ALL").as_deref() == Ok("1")
        && let Ok(manager) = SessionManager::RequestAsync().and_then(|operation| operation.join())
        && let Ok(sessions) = manager.GetSessions()
    {
        for index in 0..sessions.Size().unwrap_or(0) {
            let Ok(session) = sessions.GetAt(index) else {
                continue;
            };
            let source = session
                .SourceAppUserModelId()
                .map(|id| id.to_string_lossy())
                .unwrap_or_default();
            let Ok(info) = session.GetPlaybackInfo() else {
                continue;
            };
            let Ok(controls) = info.Controls() else {
                continue;
            };
            if controls.IsShuffleEnabled().unwrap_or(false) {
                let initial = info
                    .IsShuffleActive()
                    .ok()
                    .and_then(|value| value.Value().ok());
                let target = !initial.unwrap_or(false);
                let accepted = session
                    .TryChangeShuffleActiveAsync(target)
                    .and_then(|operation| operation.join())
                    .unwrap_or(false);
                thread::sleep(Duration::from_millis(1500));
                let after = session
                    .GetPlaybackInfo()
                    .and_then(|info| info.IsShuffleActive())
                    .and_then(|value| value.Value())
                    .ok();
                println!(
                    "[{source}] aleatorio {initial:?} -> set({target}) accepted={accepted} -> {after:?}"
                );
                if let Some(initial) = initial {
                    let restored = session
                        .TryChangeShuffleActiveAsync(initial)
                        .and_then(|operation| operation.join())
                        .unwrap_or(false);
                    thread::sleep(Duration::from_millis(400));
                    let after = session
                        .GetPlaybackInfo()
                        .and_then(|info| info.IsShuffleActive())
                        .and_then(|value| value.Value())
                        .ok();
                    println!(
                        "[{source}] restaurar aleatorio a {initial} accepted={restored} -> {after:?}"
                    );
                }
            }
            if controls.IsRepeatEnabled().unwrap_or(false) {
                let initial = session
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|info| info.AutoRepeatMode().ok())
                    .and_then(|value| value.Value().ok());
                let target = if initial == Some(MediaPlaybackAutoRepeatMode(2)) {
                    MediaPlaybackAutoRepeatMode(1)
                } else {
                    MediaPlaybackAutoRepeatMode(2)
                };
                let accepted = session
                    .TryChangeAutoRepeatModeAsync(target)
                    .and_then(|operation| operation.join())
                    .unwrap_or(false);
                thread::sleep(Duration::from_millis(1500));
                let after = session
                    .GetPlaybackInfo()
                    .and_then(|info| info.AutoRepeatMode())
                    .and_then(|value| value.Value())
                    .ok();
                println!(
                    "[{source}] repetir {initial:?} -> set({target:?}) accepted={accepted} -> {after:?}"
                );
                if let Some(initial) = initial {
                    let restored = session
                        .TryChangeAutoRepeatModeAsync(initial)
                        .and_then(|operation| operation.join())
                        .unwrap_or(false);
                    thread::sleep(Duration::from_millis(400));
                    let after = session
                        .GetPlaybackInfo()
                        .and_then(|info| info.AutoRepeatMode())
                        .and_then(|value| value.Value())
                        .ok();
                    println!(
                        "[{source}] restaurar repetir a {initial:?} accepted={restored} -> {after:?}"
                    );
                }
            }
        }
    }
    media.stop();
}
