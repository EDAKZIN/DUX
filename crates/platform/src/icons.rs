//! Icono de la aplicación incrustado como recurso Win32 con ID 1 (`resources/dux.rc`).

use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadIconW, LoadImageW,
};
use windows::core::PCWSTR;

/// ID del icono dentro del ejecutable (`1 ICON "dux.ico"`).
const APP_ICON_ID: usize = 1;

/// Icono de DUX del módulo actual; si el recurso no está, el icono genérico de Windows.
/// El HICON es compartido: no debe destruirse con `DestroyIcon`.
pub fn app_icon() -> Option<HICON> {
    unsafe {
        if let Ok(module) = GetModuleHandleW(None) {
            let icon = LoadImageW(
                Some(module.into()),
                PCWSTR(APP_ICON_ID as *const u16),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            );
            if let Ok(handle) = icon {
                return Some(HICON(handle.0));
            }
        }
        LoadIconW(None, IDI_APPLICATION).ok()
    }
}
