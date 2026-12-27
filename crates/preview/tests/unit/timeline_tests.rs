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
    assert_eq!(state.range_drag, None);
    assert_eq!((state.start_ms, state.end_ms), (1_000, 5_000));

    // Pulsar el otro tirador también lo activa sin mover el rango.
    assert!(state.press(200.0 - 6.0, track));
    assert_eq!(state.active, Handle::Start);
    assert_eq!(state.drag, Some(Handle::Start));
    assert_eq!((state.start_ms, state.end_ms), (1_000, 5_000));
}

#[test]
fn press_fuera_de_la_seleccion_coloca_el_activo() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((1_000, 5_000)));
    state.active = Handle::End;
    // 900 está a la derecha de la selección (x fin = 600): mueve el Fin a 8000 ms.
    assert!(state.press(900.0, track));
    assert_eq!(state.start_ms, 1_000);
    assert_eq!(state.end_ms, 8_000);
    assert_eq!(state.drag, Some(Handle::End));
    assert_eq!(state.range_drag, None);
    // A la izquierda de la selección (x inicio = 200): click en 80 → 0 ms, pero el mínimo
    // deja el Fin en Inicio + 50 ms.
    let mut left = TimeRangeState::new(10_000, Some((1_000, 5_000)));
    left.active = Handle::End;
    assert!(left.press(80.0, track));
    assert_eq!(left.end_ms, 1_050);
    assert_eq!(left.start_ms, 1_000);
    assert_eq!(left.drag, Some(Handle::End));
}

#[test]
fn press_en_seleccion_completa_coloca_el_activo() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, None);
    assert!(state.is_full());
    state.active = Handle::End;
    assert!(state.press(400.0, track));
    assert_eq!(state.end_ms, 3_000);
    assert_eq!(state.start_ms, 0);
    assert_eq!(state.drag, Some(Handle::End));
    assert_eq!(state.range_drag, None);
    state.active = Handle::Start;
    assert!(state.press(100.0, track));
    assert_eq!(state.start_ms, 0);
    assert_eq!(state.end_ms, 3_000);
    let mut full = TimeRangeState::new(10_000, None);
    full.active = Handle::Start;
    assert!(full.press(700.0, track));
    assert_eq!(full.start_ms, 6_000);
    assert_eq!(full.end_ms, 10_000);
    assert_eq!(full.drag, Some(Handle::Start));
}

#[test]
fn press_dentro_de_la_seleccion_inicia_el_arrastre_del_rango() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((2_000, 6_000)));
    // x inicio = 300, x fin = 700; 500 cae en el interior lejos de ambos tiradores.
    assert!(state.press(500.0, track));
    assert_eq!(
        state.range_drag.map(|r| (r.origin_start, r.origin_end)),
        Some((2_000, 6_000))
    );
    assert_eq!(state.drag, None);
    assert_eq!((state.start_ms, state.end_ms), (2_000, 6_000));
    // Cerca de un tirador siempre gana el tirador, aunque caiga dentro de la selección.
    assert!(state.press(690.0, track));
    assert_eq!(state.drag, Some(Handle::End));
    assert_eq!(state.range_drag, None);
    assert_eq!(state.active, Handle::End);
}

#[test]
fn arrastrar_seleccion_completa_conserva_duracion_y_respeta_limites() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((2_000, 6_000)));
    // Pulsar a 4000 ms (x = 500) y arrastrar a 6000 ms (x = 700): +2000 ms al rango.
    assert!(state.press(500.0, track));
    assert!(state.drag_to(700.0, true, track));
    assert_eq!((state.start_ms, state.end_ms), (4_000, 8_000));
    assert_eq!(state.selected_ms(), 4_000);
    // Más allá del final: se limita a [6000, 10000] conservando 4 s.
    assert!(state.drag_to(5_000.0, true, track));
    assert_eq!((state.start_ms, state.end_ms), (6_000, 10_000));
    // Más allá del inicio: se limita a [0, 4000].
    assert!(state.drag_to(-5_000.0, true, track));
    assert_eq!((state.start_ms, state.end_ms), (0, 4_000));
    // El desplazamiento es directo respecto al punto de agarre (sin saltos acumulados):
    // x = 600 son 5000 ms, +1000 ms sobre los 4000 ms de la pulsación → [3000, 7000].
    assert!(state.drag_to(600.0, true, track));
    assert_eq!((state.start_ms, state.end_ms), (3_000, 7_000));
    // Soltar termina el arrastre y no mueve nada más.
    assert!(state.drag_to(800.0, false, track));
    assert_eq!(state.range_drag, None);
    assert!(!state.drag_to(800.0, true, track));
    assert_eq!((state.start_ms, state.end_ms), (3_000, 7_000));
}

#[test]
fn release_cancela_el_arrastre_de_rango() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((2_000, 6_000)));
    assert!(state.press(500.0, track));
    assert!(state.release());
    assert_eq!(state.range_drag, None);
    assert!(!state.release());
}

#[test]
fn hover_detecta_tiradores_y_centro_de_la_seleccion() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((2_000, 6_000)));
    assert!(state.update_hover(700.0, track));
    assert_eq!(state.hover_handle, Some(Handle::End));
    assert!(!state.hover_range);
    assert!(state.update_hover(500.0, track));
    assert_eq!(state.hover_handle, None);
    assert!(state.hover_range);
    assert!(state.clear_hover());
    assert!(!state.clear_hover());
    assert!(!state.update_hover(50.0, track));
    assert_eq!(state.hover_handle, None);
    assert!(!state.hover_range);
}

#[test]
fn arrastre_con_boton_pulsado_y_suelte() {
    let track = track();
    let mut state = TimeRangeState::new(10_000, Some((2_000, 6_000)));
    // 150 cae fuera de la selección (x inicio = 300): coloca y arrastra el activo (Inicio).
    assert!(state.press(150.0, track));
    assert_eq!(state.start_ms, 500);
    assert_eq!(state.drag, Some(Handle::Start));
    assert!(state.drag_to(250.0, true, track));
    assert_eq!(state.start_ms, 1_500);
    // Cerca del fin no puede pasar de Fin − mínimo.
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
    assert!(state.press(200.0, track));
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
    let card = Rect::new(10.0, 20.0, 500.0, 180.0);
    let track = track_rect(card);
    assert_eq!(track.x, 24.0);
    assert_eq!(track.y, 20.0 + TRACK_TOP_OFFSET);
    assert_eq!(track.w, 500.0 - TRACK_PAD_H * 2.0);
    assert_eq!(track.h, 180.0 - TRACK_TOP_OFFSET - TRACK_BOTTOM);
    // La regla de scrub queda encima de la pista, dentro de la tarjeta.
    let scrub = scrub_rect(card);
    assert_eq!(scrub.x, track.x);
    assert_eq!(scrub.w, track.w);
    assert!(scrub.y >= card.y && scrub.y + scrub.h <= track.y);
}
