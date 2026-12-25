//! Apertura de archivos, carpetas y URLs con el shell de Windows.

use std::path::Path;

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

/// Abre `target` (archivo, carpeta o URL) con la aplicación asociada del sistema.
pub fn open(target: &str) -> bool {
    let wide: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    result.0 as isize > 32
}

/// Abre una carpeta (o la carpeta que contiene la ruta) en el Explorador.
pub fn open_folder(path: &Path) -> bool {
    let folder = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    open(&folder.to_string_lossy())
}
