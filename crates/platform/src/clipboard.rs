//! Portapapeles de Windows en texto Unicode (`CF_UNICODETEXT`).
//!
//! Debe llamarse desde el hilo de UI (STA). Si el portapapeles está ocupado o falla,
//! las funciones devuelven `None`/`false` sin entrar en pánico.

use core::mem::size_of;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Formato de portapapeles que usamos en todas las llamadas.
const FORMAT: u32 = CF_UNICODETEXT.0 as u32;

/// Lee el texto Unicode del portapapeles.
pub fn get_text() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = read_opened();
        let _ = CloseClipboard();
        result
    }
}

/// Sustituye el portapapeles por `text`. Devuelve si se pudo escribir.
pub fn set_text(text: &str) -> bool {
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let result = write_opened(text);
        let _ = CloseClipboard();
        result
    }
}

/// Lee el portapapeles abierto por el llamador.
unsafe fn read_opened() -> Option<String> {
    unsafe {
        let handle = GetClipboardData(FORMAT).ok()?;
        let mem = HGLOBAL(handle.0);
        let ptr = GlobalLock(mem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        // GlobalSize evita leer sin fin si el bloque llegase sin terminador.
        let max = GlobalSize(mem) / size_of::<u16>();
        let mut len = 0usize;
        while len < max && *ptr.add(len) != 0 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        let _ = GlobalUnlock(mem);
        Some(text)
    }
}

/// Escribe en el portapapeles abierto por el llamador con memoria global movible.
unsafe fn write_opened(text: &str) -> bool {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().chain(core::iter::once(0)).collect();
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>()) else {
            return false;
        };
        let ptr = GlobalLock(mem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        // GlobalUnlock devuelve error cuando el contador llega a cero; no es un fallo real.
        let _ = GlobalUnlock(mem);
        if EmptyClipboard().is_err() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        // Si SetClipboardData tiene éxito, el sistema pasa a ser dueño de la memoria.
        if SetClipboardData(FORMAT, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        true
    }
}
