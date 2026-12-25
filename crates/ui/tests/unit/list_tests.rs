use super::*;

#[test]
fn rueda_desplaza_tres_filas_por_muesca_y_limita() {
    let mut state = ListState::new();
    // 10 filas de 30 = 300; viewport 100 -> max 200.
    state.wheel(-120, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 90.0);
    state.wheel(-120, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 180.0);
    state.wheel(-120, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 200.0);
    state.wheel(120, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 110.0);
    state.wheel(1200, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 0.0);
}

#[test]
fn rueda_sin_desbordamiento_no_mueve() {
    let mut state = ListState {
        scroll: 50.0,
        selected: None,
    };
    state.wheel(-120, 30.0, 2, 100.0);
    assert_eq!(state.scroll, 0.0);
    assert_eq!(ListState::max_scroll(30.0, 2, 100.0), 0.0);
    assert_eq!(ListState::max_scroll(0.0, 10, 100.0), 0.0);
}

#[test]
fn seleccion_y_scroll_hasta_fila() {
    let mut state = ListState::new();
    assert_eq!(state.selected, None);
    state.set_selected(7);
    assert_eq!(state.selected, Some(7));
    // Fila 7 (210..240) con viewport 100 baja el scroll a 140.
    state.scroll_to(7, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 140.0);
    assert!(state.is_visible(7, 30.0, 100.0));
    // Fila 0 sube el scroll a 0.
    state.scroll_to(0, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 0.0);
    // Fila 9 no puede bajar más allá del máximo 200.
    state.scroll_to(9, 30.0, 10, 100.0);
    assert_eq!(state.scroll, 200.0);
    assert!(state.is_visible(9, 30.0, 100.0));
    assert!(!state.is_visible(0, 30.0, 100.0));
    state.clear_selected();
    assert_eq!(state.selected, None);
}

#[test]
fn rango_visible_incluye_parciales() {
    assert_eq!(visible_range(0.0, 30.0, 100.0, 10), (0, 4));
    assert_eq!(visible_range(15.0, 30.0, 100.0, 10), (0, 4));
    assert_eq!(visible_range(30.0, 30.0, 100.0, 10), (1, 5));
    assert_eq!(visible_range(200.0, 30.0, 100.0, 10), (6, 10));
    assert_eq!(visible_range(0.0, 30.0, 100.0, 0), (0, 0));
    assert_eq!(visible_range(0.0, 30.0, 100.0, 2), (0, 2));
    assert_eq!(visible_range(f32::NAN, 30.0, 100.0, 5), (0, 4));
}
