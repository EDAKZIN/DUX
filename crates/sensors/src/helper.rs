//! Localización y lanzamiento del helper elevado de temperatura de CPU (`vendor/bin/lhm`).
//!
//! DUX nunca lanza el helper automáticamente: la app debe ofrecer una acción explícita
//! ("Activar temperatura de CPU") y llamar a `start_cpu_temp_helper()` solo cuando el
//! usuario lo pida. El helper es portable y no instala nada; si el driver PawnIO no está
//! instalado o el usuario cancela el UAC, no se escribe temperatura y DUX muestra N/D.

use std::fs;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::PCWSTR;

use crate::thermal;

/// Subcarpeta de sidecars que contiene el helper portable.
pub const CPU_TEMP_HELPER_DIR: &str = "lhm";
/// Nombre del ejecutable del helper.
pub const CPU_TEMP_HELPER_EXE: &str = "cpu-temp.exe";
/// Clave del registro donde PawnIO registra su instalación (la misma que usa LHM).
const PAWNIO_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Ruta del helper en `vendor/bin/lhm` (desarrollo) o `bin/lhm` (instalado), si existe.
///
/// Usa la misma resolución de sidecars que el resto del proyecto (`DUX_SIDECARS`,
/// `bin` junto al ejecutable o `vendor/bin` en ancestros; nunca el PATH).
pub fn cpu_temp_helper_path() -> Option<PathBuf> {
    let dir = dux_core::sidecars::sidecar_dir()?;
    let path = dir.join(CPU_TEMP_HELPER_DIR).join(CPU_TEMP_HELPER_EXE);
    path.is_file().then_some(path)
}

/// `true` si el helper está activo: archivo de salida fresco (< 10 s) y valor plausible.
pub fn cpu_temp_helper_running() -> bool {
    thermal::read_helper_celsius().is_some()
}

/// `true` si el driver PawnIO está instalado en el sistema (`DisplayVersion` en la clave
/// de desinstalación). Es el requisito del helper para leer la CPU; DUX no lo instala.
pub fn cpu_temp_driver_available() -> bool {
    let subkey = wide(PAWNIO_KEY);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }
    let value = wide("DisplayVersion");
    let mut buffer = [0u16; 64];
    let mut size = (buffer.len() * size_of::<u16>()) as u32;
    let query = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    query == ERROR_SUCCESS && size > 2
}

/// Argumentos del helper: PID de DUX y ruta de salida, ambos entrecomillados.
fn helper_arguments(pid: u32, output: &Path) -> String {
    format!("\"{pid}\" \"{}\"", output.display())
}

/// Lanza el helper elevado (UAC) al servicio de este proceso DUX.
///
/// Llamar **solo** desde una acción explícita del usuario y desde un hilo de trabajo:
/// `ShellExecuteExW` con el verbo `runas` bloquea hasta que el usuario acepta o cancela
/// el diálogo de UAC (medido entre ~2 y ~15 s en esta máquina) y no debe congelar la UI.
/// Si el helper ya está activo devuelve `Ok(())` sin pedir UAC.
///
/// Errores (sin lanzar nada): falta el helper, falta el driver PawnIO o el usuario
/// cancela el UAC; también si falla `ShellExecuteExW`.
pub fn start_cpu_temp_helper() -> Result<(), String> {
    if cpu_temp_helper_running() {
        return Ok(());
    }
    let helper = cpu_temp_helper_path().ok_or_else(|| {
        "no se encontró el helper de temperatura de CPU (vendor/bin/lhm/cpu-temp.exe); ejecuta scripts/fetch-lhm.ps1 o revisa la instalación".to_string()
    })?;
    if !cpu_temp_driver_available() {
        return Err(
            "la temperatura real de CPU requiere el driver PawnIO 2.2.0 instalado aparte (https://pawnio.eu/); sin él se muestra N/D".to_string(),
        );
    }
    let data_dir = dux_core::paths::Paths::from_env().data_dir();
    let _ = fs::create_dir_all(&data_dir);
    let output = data_dir.join(thermal::HELPER_TEMP_FILE);
    let pid = unsafe { GetCurrentProcessId() };
    let arguments = helper_arguments(pid, &output);

    // Los buffers UTF-16 viven hasta que termina ShellExecuteExW.
    let verb = wide("runas");
    let file = wide(&helper.to_string_lossy());
    let parameters = wide(&arguments);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let result = unsafe { ShellExecuteExW(&mut info) };
    if !info.hProcess.is_invalid() {
        let _ = unsafe { CloseHandle(info.hProcess) };
    }
    result.map_err(|error| {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            "el usuario canceló la solicitud de permisos de administrador (UAC)".to_string()
        } else {
            format!("no se pudo iniciar el helper de temperatura de CPU: {error}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argumentos_entrecomillados_con_pid_y_ruta() {
        let args = helper_arguments(
            4321,
            Path::new(r"C:\Users\Alguien Con Espacios\AppData\Local\DUX\data\cpu_temp.txt"),
        );
        assert_eq!(
            args,
            r#""4321" "C:\Users\Alguien Con Espacios\AppData\Local\DUX\data\cpu_temp.txt""#
        );
    }

    #[test]
    fn path_del_helper_en_desarrollo_o_instalado() {
        // En el repo (cargo test) debe resolver vendor/bin/lhm/cpu-temp.exe; si no existe
        // (por ejemplo en un entorno sin vendor) simplemente no debe entrar en pánico.
        if let Some(path) = cpu_temp_helper_path() {
            assert!(path.is_file());
            assert_eq!(
                path.file_name().and_then(|n| n.to_str()),
                Some(CPU_TEMP_HELPER_EXE)
            );
            assert_eq!(
                path.parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str()),
                Some(CPU_TEMP_HELPER_DIR)
            );
        }
    }
}
