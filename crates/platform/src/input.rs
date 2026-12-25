//! Consulta del ratón: botón izquierdo pulsado, posición del cursor y su ventana.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

/// `true` si el botón izquierdo del ratón está pulsado en este instante.
pub fn left_button_down() -> bool {
    // El bit alto indica que la tecla virtual está pulsada ahora mismo.
    unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
}

/// Posición del cursor en píxeles físicos de pantalla.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point).ok().map(|()| (point.x, point.y)) }
}

/// `true` si el punto cae dentro de `rect` ampliado `slack` píxeles por cada lado.
fn point_in_rect(rect: RECT, x: i32, y: i32, slack: i32) -> bool {
    x >= rect.left - slack
        && x < rect.right + slack
        && y >= rect.top - slack
        && y < rect.bottom + slack
}

/// `true` si el punto de pantalla cae dentro de la ventana (con 2 px de margen).
/// Si no se puede leer el rectángulo se considera dentro para no colapsar por error.
pub fn point_in_window(hwnd: HWND, x: i32, y: i32) -> bool {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return true;
    }
    point_in_rect(rect, x, y, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_margen_amplia_el_rectangulo_dos_pixeles() {
        let rect = RECT {
            left: 100,
            top: 20,
            right: 200,
            bottom: 60,
        };
        assert!(point_in_rect(rect, 150, 40, 2));
        assert!(point_in_rect(rect, 98, 18, 2));
        assert!(point_in_rect(rect, 201, 61, 2));
        assert!(!point_in_rect(rect, 97, 40, 2));
        assert!(!point_in_rect(rect, 202, 40, 2));
        assert!(!point_in_rect(rect, 150, 17, 2));
        assert!(!point_in_rect(rect, 150, 62, 2));
    }
}
