//! Ajustes de apariencia e inicio del sistema: tema claro/oscuro y arranque con Windows.

use std::ffi::c_void;
use std::slice;

use windows::Win32::Foundation::{E_FAIL, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW,
    RegOpenKeyExW, RegSetValueExW,
};
use windows::core::{Error, PCWSTR, Result, w};

const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_USE_LIGHT_THEME: PCWSTR = w!("AppsUseLightTheme");
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("DUX");

/// `true` si el sistema usa aplicaciones en tema claro (`AppsUseLightTheme != 0`).
pub fn system_uses_light_theme() -> bool {
    let mut value: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE_KEY,
            APPS_USE_LIGHT_THEME,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && value != 0
}

/// `true` si DUX está registrado para iniciar con Windows.
pub fn start_with_windows() -> bool {
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS
}

/// Registra o quita la entrada `DUX` de `HKCU\...\CurrentVersion\Run`.
/// Al activarlo se guarda la ruta del ejecutable actual entrecomillada.
pub fn set_start_with_windows(enabled: bool) -> Result<()> {
    if !enabled {
        return remove_run_value();
    }
    let mut buffer = [0u16; 32768];
    let len = unsafe { GetModuleFileNameW(None, &mut buffer) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(Error::from_hresult(E_FAIL));
    }
    let exe = String::from_utf16_lossy(&buffer[..len]);
    let quoted: Vec<u16> = format!("\"{exe}\"").encode_utf16().chain(Some(0)).collect();
    let bytes = unsafe { slice::from_raw_parts(quoted.as_ptr().cast::<u8>(), quoted.len() * 2) };
    unsafe {
        let mut key = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if status != ERROR_SUCCESS {
            return status.ok();
        }
        let status = RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
        if status != ERROR_SUCCESS {
            return status.ok();
        }
        Ok(())
    }
}

fn remove_run_value() -> Result<()> {
    unsafe {
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key);
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if status != ERROR_SUCCESS {
            return status.ok();
        }
        let status = RegDeleteValueW(key, RUN_VALUE);
        let _ = RegCloseKey(key);
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            status.ok()
        }
    }
}
