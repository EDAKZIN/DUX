use super::*;
use dux_ui::form::{VK_END, VK_HOME, VK_LEFT, VK_RIGHT};

fn track() -> Rect {
    Rect::new(100.0, 50.0, 1000.0, 100.0)
}

#[test]
fn nuevo_normaliza_el_rango_inicial() {
    let none = TimeRangeState::new(10_000, None);
    assert_eq!((none.start_ms, none.end_ms), (0, 10_000));
    assert_eq!(none.active, Handle::Start);
    assert_eq!(none.drag, None);

    let valido = TimeRangeState::new(10_000, Some((2_000, 5_000)));
    assert_eq!((valido.start_ms, valido.end_ms), (2_000, 5_000));

    // Fin 0 o mayor que la duración equivale a terminar en la duración.
    let fin_cero = TimeRangeState::new(10_000, Some((1_000, 0)));
    assert_eq!((fin_cero.start_ms, fin_cero.end_ms), (1_000, 10_000));
    let fin_largo = TimeRangeState::new(10_000, Some((1_000, 99_000)));
    assert_eq!((fin_largo.start_ms, fin_largo.end_ms), (1_000, 10_000));

    // Un inicio posterior al fin se limita para dejar el mínimo de separación.
    let invertido = TimeRangeState::new(10_000, Some((9_000, 3_000)));
    assert_eq!(invertido.end_ms, 3_000);
    assert_eq!(invertido.start_ms, 3_000 - MIN_RANGE_MS);

    // Archivos más cortos que el mínimo: el rango ocupa toda la duración.
    let corto = TimeRangeState::new(20, Some((5, 20)));
    assert_eq!((corto.start_ms, corto.end_ms), (0, 20));
}

#[test]
fn mover_tiradores_respeta_limites_y_separacion_minima() {
    let mut state = TimeRangeState::new(10_000, Some((2_000, 5_000)));
    assert!(state.move_handle(Handle::Start, 9_000));
    assert_eq!(state.start_ms, 5_000 - MIN_RANGE_MS);
    assert!(!state.move_handle(Handle::Start, 9_900));

    assert!(state.move_handle(Handle::End, 6_000));
    assert_eq!(state.end_ms, 6_000);
    assert!(state.move_handle(Handle::End, 100));
    assert_eq!(state.end_ms, state.start_ms + MIN_RANGE_MS);
    assert!(!state.move_handle(Handle::End, 10));

    assert!(state.move_handle(Handle::End, 99_000));
    assert_eq!(state.end_ms, 10_000);
    assert!(!state.move_handle(Handle::End, 99_999));
}

#[test]
fn nudge_suma_y_satura_en_cero() {
    let mut state = TimeRangeState::new(5_000, Some((100, 4_000)));
    assert!(state.nudge(Handle::Start, -500));
    assert_eq!(state.start_ms, 0);
    assert!(!state.nudge(Handle::Start, -500));
    assert!(state.nudge(Handle::Start, 250));
    assert_eq!(state.start_ms, 250);
    assert!(state.nudge(Handle::End, 1_000));
    assert_eq!(state.end_ms, 5_000);
}

#[test]
fn rango_completo_y_valores_aplicables() {
    let mut state = TimeRangeState::new(4_000, Some((500, 3_000)));
    assert!(state.set_full());
    assert_eq!((state.start_ms, state.end_ms), (0, 4_000));
    assert!(!state.set_full());
    assert_eq!(
        state.values(),
        crate::PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 4_000
        }
    );
}

#[test]
fn conversion_entre_tiempo_y_x() {
    let track = track();
    let state = TimeRangeState::new(10_000, None);
    assert!((state.x_at_ms(0, track) - 100.0).abs() < 0.01);
    assert!((state.x_at_ms(5_000, track) - 600.0).abs() < 0.01);
    assert!((state.x_at_ms(10_000, track) - 1_100.0).abs() < 0.01);
    assert_eq!(state.ms_at_x(100.0, track), 0);
    assert_eq!(state.ms_at_x(600.0, track), 5_000);
    assert_eq!(state.ms_at_x(1_100.0, track), 10_000);
    // Fuera de la pista se limita.
    assert_eq!(state.ms_at_x(-500.0, track), 0);
    assert_eq!(state.ms_at_x(99_999.0, track), 10_000);
    // Pista vacía no divide entre cero.
    assert_eq!(state.ms_at_x(50.0, Rect::new(0.0, 0.0, 0.0, 10.0)), 0);
    assert_eq!(state.ms_at_x(f32::NAN, track), 0);
}

#[test]
fn press_en_tirador_lo_activa_sin_moverlo_y_prepara_arrastre() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((1_000, 5_000)));
    // x del inicio = 100 + 100 = 200; x del fin = 100 + 500 = 600.
    assert!(state.press(600.0 + 4.0, track));
    assert_eq!(state.active, Handle::End);
    assert_eq!(state.drag, Some(Handle::End));
    assert_eq!((state.start_ms, state.end_ms), (1_000, 5_000));

    // Con el fin activo, pulsar en mitad de la pista mueve el fin y lo deja arrastrable.
    assert!(state.press(550.0, track));
    assert_eq!(state.end_ms, 4_500);
    assert_eq!(state.drag, Some(Handle::End));
}

#[test]
fn press_lejos_de_tiradores_coloca_el_activo() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((1_000, 5_000)));
    state.active = Handle::End;
    assert!(state.press(400.0, track));
    assert_eq!(state.start_ms, 1_000);
    assert_eq!(state.end_ms, 3_000);
    assert_eq!(state.drag, Some(Handle::End));
    // El fin no puede quedar a menos del mínimo del inicio.
    assert!(state.press(100.0, track));
    assert_eq!(state.end_ms, state.start_ms + MIN_RANGE_MS);
}

#[test]
fn arrastre_con_boton_pulsado_y_suelte() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((2_000, 6_000)));
    assert!(state.press(650.0, track)); // coloca el activo (Inicio) en 5500 y arrastra Inicio
    // En realidad 650 está a 50 px del fin (600) y fuera del radio 10: mueve el activo (Inicio) a 5500.
    assert_eq!(state.start_ms, 5_500);
    assert!(state.drag_to(800.0, true, track));
    assert_eq!(state.start_ms, 6_000 - MIN_RANGE_MS);
    // Fuera de la pista por la derecha: se limita.
    state.drag_to(5_000.0, true, track);
    assert_eq!(state.start_ms, 6_000 - MIN_RANGE_MS);
    // Soltar termina el arrastre y avisa para repintar.
    assert!(state.drag_to(800.0, false, track));
    assert_eq!(state.drag, None);
    // Sin arrastre no hace nada.
    assert!(!state.drag_to(800.0, true, track));
}

#[test]
fn release_cancela_el_arrastre() {
    let track = track();
    let mut state = TimeRangeState::new(1_000, None);
    assert!(!state.release());
    state.press(200.0, track);
    assert_eq!(state.drag, Some(Handle::Start));
    assert!(state.release());
    assert_eq!(state.drag, None);
    assert!(!state.release());
}

#[test]
fn teclado_mueve_el_tirador_activo() {
    let mut state = TimeRangeState::new(10_000, Some((2_000, 8_000)));
    state.active = Handle::Start;
    assert!(state.key(VK_RIGHT, false));
    assert_eq!(state.start_ms, 2_100);
    assert!(state.key(VK_RIGHT, true));
    assert_eq!(state.start_ms, 3_100);
    assert!(state.key(VK_LEFT, false));
    assert_eq!(state.start_ms, 3_000);
    assert!(state.key(VK_HOME, false));
    assert_eq!(state.start_ms, 0);
    assert!(!state.key(VK_HOME, false));

    state.active = Handle::End;
    assert!(state.key(VK_HOME, false));
    assert_eq!(state.end_ms, state.start_ms + MIN_RANGE_MS);
    assert!(state.key(VK_END, false));
    assert_eq!(state.end_ms, 10_000);

    state.active = Handle::Start;
    assert!(state.key(VK_END, false));
    assert_eq!(state.start_ms, 10_000 - MIN_RANGE_MS);
    // Tecla ajena: sin cambios.
    assert!(!state.key(0x41, false));
}

#[test]
fn track_rect_descuenta_margenes() {
    let card = Rect::new(10.0, 20.0, 500.0, 174.0);
    let track = track_rect(card);
    assert_eq!(track.x, 22.0);
    assert_eq!(track.y, 38.0);
    assert_eq!(track.w, 500.0 - TRACK_PAD_H * 2.0);
    assert_eq!(track.h, 174.0 - TRACK_PAD_V * 2.0);
}
