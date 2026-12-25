//! Muestreo real de Windows: aplicación en primer plano e inactividad del usuario.

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PWSTR;

/// Muestra de un instante del sistema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Ejecutable en primer plano, sin ruta ni `.exe` (conserva mayúsculas).
    pub app: Option<String>,
    /// Segundos desde la última entrada del usuario (teclado o ratón).
    pub idle_secs: u64,
}

/// Fuente de muestras; se inyecta en `ScreenTimeService` para pruebas sin Windows real.
pub trait Sampler: Send + 'static {
    fn sample(&self) -> Sample;
}

/// Sampler real basado en Win32.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemSampler;

impl Sampler for SystemSampler {
    fn sample(&self) -> Sample {
        Sample {
            app: foreground_app().map(|(name, _pid)| name),
            idle_secs: user_idle_seconds().unwrap_or(0),
        }
    }
}

fn strip_exe(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

/// Devuelve `(nombre_exe, pid)` de la ventana en primer plano. El nombre no incluye ruta
/// ni la extensión `.exe` (por ejemplo `"Code"` o `"chrome"`).
pub fn foreground_app() -> Option<(String, u32)> {
    // SAFETY: llamadas Win32 con búferes y handles liberados en la misma función.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let full = String::from_utf16_lossy(&buffer[..len as usize]);
        let exe = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        let name = strip_exe(exe).trim();
        if name.is_empty() {
            return None;
        }
        Some((name.to_string(), pid))
    }
}

/// Segundos desde la última entrada del usuario según `GetLastInputInfo`.
pub fn user_idle_seconds() -> Option<u64> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: estructura inicializada con su tamaño; GetTickCount no recibe punteros.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if !ok.as_bool() {
        return None;
    }
    let ticks = unsafe { GetTickCount() };
    let elapsed_ms = ticks.wrapping_sub(info.dwTime);
    Some((elapsed_ms / 1000) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quita_la_extension_exe_sin_distinguir_mayusculas() {
        assert_eq!(strip_exe("chrome.exe"), "chrome");
        assert_eq!(strip_exe("Code.EXE"), "Code");
        assert_eq!(strip_exe("sin_extension"), "sin_extension");
        assert_eq!(strip_exe(".exe"), "");
    }

    #[test]
    fn el_sampler_real_no_falla() {
        let sample = SystemSampler.sample();
        // Solo comprueba que las llamadas Win32 responden en esta máquina.
        assert!(sample.idle_secs < 60 * 60 * 24 * 365);
        if let Some(app) = sample.app {
            assert!(!app.is_empty());
            assert!(!app.to_lowercase().ends_with(".exe"));
        }
        let _ = foreground_app();
        let _ = user_idle_seconds();
    }
}
