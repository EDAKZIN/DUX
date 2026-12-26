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
