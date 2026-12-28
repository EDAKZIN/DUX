use super::*;

#[test]
fn wm_char_admite_texto_y_retroceso() {
    assert_eq!(char_from_wparam(b'a' as u32), Some('a'));
    assert_eq!(char_from_wparam('ñ' as u32), Some('ñ'));
    assert_eq!(char_from_wparam('😀' as u32), Some('😀'));
    assert_eq!(char_from_wparam(0x08), Some('\u{8}'));
    assert_eq!(char_from_wparam(0x07), None);
    assert_eq!(char_from_wparam(0x09), None);
    assert_eq!(char_from_wparam(0x1B), None);
    assert_eq!(char_from_wparam(0x7F), None);
    assert_eq!(char_from_wparam(0xD800), None);
    assert_eq!(char_from_wparam(0x110000), None);
}

#[test]
fn atajo_global_de_la_isla_usa_ctrl_alt_espacio_sin_repeticion() {
    // Ctrl (2) + Alt (1) + MOD_NOREPEAT (0x4000); VK_SPACE = 0x20.
    assert_eq!(HOTKEY_OPEN_MODIFIERS, 0x4003);
    assert_eq!(HOTKEY_OPEN_VK, 0x20);
    assert_eq!(WM_HOTKEY, 0x0312);
    // El evento conserva el id con el que se registró el atajo.
    assert_eq!(Event::GlobalHotkey { id: 7 }, Event::GlobalHotkey { id: 7 });
    assert_ne!(Event::GlobalHotkey { id: 7 }, Event::GlobalHotkey { id: 8 });
}

#[test]
fn atajo_global_real_se_registra_y_se_da_de_baja() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_SHIFT, VK_F12};
    // Necesita el hilo de UI y una ventana real; si el entorno no puede crearlos se omite.
    let Ok(_queue) = crate::startup::ui_thread() else {
        return;
    };
    let Ok(mut overlay) = Overlay::create() else {
        return;
    };
    let id = 0x4454;
    let mods = MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0;
    // Combinación rara (Ctrl+Alt+Mayús+F12): si otra app la ocupa, no hay nada que probar.
    if !overlay.register_hotkey(id, mods, VK_F12.0 as u32) {
        return;
    }
    assert!(overlay.hotkeys.lock().unwrap().contains(&id));
    overlay.unregister_hotkey(id);
    assert!(!overlay.hotkeys.lock().unwrap().contains(&id));
    // Ya libre se vuelve a registrar y el cierre de la ventana la da de baja.
    assert!(overlay.register_hotkey(id, mods, VK_F12.0 as u32));
    overlay.close();
    assert!(overlay.hotkeys.lock().unwrap().is_empty());
}

#[test]
fn el_solape_de_rectangulos_del_sondeo_es_exacto() {
    let other = RECT {
        left: 100,
        top: 100,
        right: 300,
        bottom: 200,
    };
    assert!(overlaps((150, 120, 50, 50), other));
    assert!(overlaps((0, 0, 101, 101), other));
    // Tocarse por un borde o estar fuera no cuenta como solape.
    assert!(!overlaps((300, 100, 50, 50), other));
    assert!(!overlaps((100, 200, 50, 50), other));
    assert!(!overlaps((0, 0, 100, 100), other));
}

/// Quita el estilo topmost como haría Windows al recordar el orden tras Win+D.
fn quitar_topmost(overlay: &Overlay) {
    use windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST;
    unsafe {
        let _ = SetWindowPos(
            overlay.hwnd(),
            Some(HWND_NOTOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
    assert!(!overlay.is_topmost());
    assert!(overlay.above_state().lost_topmost);
}

#[test]
fn traer_al_frente_restaura_topmost_sin_robar_foco() {
    // Ventana oculta (1x1): no se muestra nada al usuario.
    let Ok(_queue) = crate::startup::ui_thread() else {
        return;
    };
    let Ok(overlay) = Overlay::create() else {
        return;
    };
    assert!(overlay.is_topmost());
    quitar_topmost(&overlay);
    let fg_before = unsafe { GetForegroundWindow() };
    overlay.bring_to_front();
    assert!(overlay.is_topmost());
    assert!(!overlay.above_state().lost_topmost);
    // No se activa ni se mueve/redimensiona.
    assert_eq!(unsafe { GetForegroundWindow() }, fg_before);
    assert!(!overlay.owns_focus());
    // Llamarlo otra vez con el estilo ya presente es inocuo.
    overlay.bring_to_front();
    assert!(overlay.is_topmost());
    assert_eq!(unsafe { GetForegroundWindow() }, fg_before);
}

#[test]
fn mostrar_la_ventana_restaura_topmost_sin_robar_foco() {
    let Ok(_queue) = crate::startup::ui_thread() else {
        return;
    };
    let Ok(overlay) = Overlay::create() else {
        return;
    };
    assert!(!overlay.is_visible());
    quitar_topmost(&overlay);
    let fg_before = unsafe { GetForegroundWindow() };
    // Pasar de oculta a visible reafirma el topmost (como al volver de pantalla completa).
    overlay.set_visible(true);
    assert!(overlay.is_visible());
    assert!(overlay.is_topmost());
    assert_eq!(unsafe { GetForegroundWindow() }, fg_before);
    assert!(!overlay.owns_focus());
    // Ocultarla no deja el estilo cambiado y no la muestra al usuario.
    overlay.set_visible(false);
    assert!(!overlay.is_visible());
    assert!(overlay.is_topmost());
}
