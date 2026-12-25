//! Muestreo real de Windows: aplicación en primer plano, inactividad del usuario y
//! aplicaciones que reproducen audio o medios en segundo plano.

use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{GUID, Interface, PWSTR};

use crate::tracker::app_key;

/// CLSID del enumerador de dispositivos de audio de Windows (`MMDeviceEnumerator`).
const CLSID_MMDEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
/// Código bruto de `GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing`.
const GSMTC_PLAYING: i32 = 4;

/// Muestra de un instante del sistema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Ejecutable en primer plano, sin ruta ni `.exe` (conserva mayúsculas).
    pub app: Option<String>,
    /// Segundos desde la última entrada del usuario (teclado o ratón).
    pub idle_secs: u64,
    /// Aplicaciones con audio o medios en reproducción activa además del primer plano,
    /// sin ruta ni `.exe` y sin repetir `app`.
    pub background: Vec<String>,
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
        ensure_com();
        let app = foreground_app().map(|(name, _pid)| name);
        let idle_secs = user_idle_seconds().unwrap_or(0);
        let mut found = wasapi_audio_apps();
        found.extend(gsmc_playing_apps());
        let background = merge_background(app.as_deref(), found);
        Sample {
            app,
            idle_secs,
            background,
        }
    }
}

/// Inicializa COM (MTA) una sola vez por hilo y lo libera al terminar el hilo si lo
/// inicializó este guard. Si el hilo ya tenía COM (por ejemplo STA en la interfaz),
/// no intenta cambiarlo y las llamadas WinRT/WASAPI lo reutilizan.
struct ComGuard {
    owned: bool,
}

impl ComGuard {
    fn new() -> Self {
        // SAFETY: CoInitializeEx sin punteros; se equilibra con CoUninitialize en Drop.
        let owned = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_ok();
        Self { owned }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: equilibra el CoInitializeEx correcto de este hilo.
            unsafe { CoUninitialize() };
        }
    }
}

thread_local! {
    static COM_READY: ComGuard = ComGuard::new();
}

/// Inicializa COM (MTA) en el hilo actual si aún no estaba inicializado.
fn ensure_com() {
    COM_READY.with(|_| ());
}

fn strip_exe(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

/// Nombre sin `.exe` y ruta completa del ejecutable de un proceso.
pub(crate) fn process_image_info(pid: u32) -> Option<(String, String)> {
    // SAFETY: llamadas Win32 con búferes locales y handle liberado en la misma función.
    unsafe {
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
        Some((name.to_string(), full))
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
        process_image_info(pid).map(|(name, _)| (name, pid))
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

/// Nombre de aplicación a partir del AUMID de una sesión GSMTC:
/// `"Spotify.exe"` -> `"Spotify"`, `"Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"`
/// -> `"Microsoft.ZuneMusic"`.
pub fn friendly_aumid(raw: &str) -> String {
    let trimmed = raw.trim();
    let name = trimmed.rsplit_once('!').map_or(trimmed, |(_, after)| after);
    strip_exe(name.trim()).trim().to_string()
}

/// Combina las apps con audio activo con el primer plano: quita vacías, normaliza
/// duplicados (sin distinguir mayúsculas ni `.exe`) y excluye la app en primer plano.
pub fn merge_background<I>(foreground: Option<&str>, found: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let foreground_key = foreground.map(app_key).filter(|key| !key.is_empty());
    let mut keys: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for name in found {
        let key = app_key(&name);
        if key.is_empty() || foreground_key.as_deref() == Some(key.as_str()) {
            continue;
        }
        if keys.contains(&key) {
            continue;
        }
        keys.push(key);
        out.push(name.trim().to_string());
    }
    out
}

/// Añade a `pids` los procesos con una sesión de audio activa en `device`. Descarta
/// la sesión de sonidos del sistema, el propio proceso y PIDs vacíos.
unsafe fn collect_device_pids(device: &IMMDevice, own_pid: u32, pids: &mut Vec<u32>) {
    // SAFETY: interfaces COM obtenidas de un dispositivo válido y liberadas al salir.
    unsafe {
        let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return;
        };
        let Ok(sessions) = manager.GetSessionEnumerator() else {
            return;
        };
        let count = sessions.GetCount().unwrap_or(0);
        for index in 0..count {
            let Ok(control) = sessions.GetSession(index) else {
                continue;
            };
            if control.GetState().ok() != Some(AudioSessionStateActive) {
                continue;
            }
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if control2.IsSystemSoundsSession() == S_OK {
                continue;
            }
            let Ok(pid) = control2.GetProcessId() else {
                continue;
            };
            if pid == 0 || pid == own_pid || pids.contains(&pid) {
                continue;
            }
            pids.push(pid);
        }
    }
}

/// Procesos con una sesión de audio activa (WASAPI) en cualquier salida de audio activa;
/// si no hay salidas activas, usa la salida predeterminada. No requiere permisos de admin.
fn wasapi_audio_apps() -> Vec<String> {
    let own_pid = std::process::id();
    let mut pids = Vec::new();
    // SAFETY: COM ya inicializado en el hilo por `COM_READY`; las interfaces se liberan solas.
    unsafe {
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(
            &CLSID_MMDEVICE_ENUMERATOR,
            None,
            CLSCTX_ALL,
        ) else {
            return Vec::new();
        };
        let mut devices: Vec<IMMDevice> = Vec::new();
        if let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            for index in 0..collection.GetCount().unwrap_or(0) {
                if let Ok(device) = collection.Item(index) {
                    devices.push(device);
                }
            }
        }
        if devices.is_empty()
            && let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)
        {
            devices.push(device);
        }
        for device in &devices {
            collect_device_pids(device, own_pid, &mut pids);
        }
    }
    pids.into_iter()
        .filter_map(|pid| process_image_info(pid).map(|(name, _)| name))
        .collect()
}

/// Aplicaciones con una sesión GSMTC en estado `Playing` (complementa a WASAPI en apps
/// de la Tienda, reproductores UWP y apps que registran metadatos de medios).
fn gsmc_playing_apps() -> Vec<String> {
    let mut apps = Vec::new();
    let Ok(manager) =
        GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.join())
    else {
        return apps;
    };
    let Ok(sessions) = manager.GetSessions() else {
        return apps;
    };
    for index in 0..sessions.Size().unwrap_or(0) {
        let Ok(session) = sessions.GetAt(index) else {
            continue;
        };
        let playing = session
            .GetPlaybackInfo()
            .ok()
            .and_then(|info| info.PlaybackStatus().ok())
            .is_some_and(|status| status.0 == GSMTC_PLAYING);
        if !playing {
            continue;
        }
        if let Ok(aumid) = session.SourceAppUserModelId() {
            let name = friendly_aumid(&aumid.to_string_lossy());
            if !name.is_empty() {
                apps.push(name);
            }
        }
    }
    apps
}

/// Apps que están reproduciendo audio o medios ahora mismo, sin filtrar el primer plano.
pub fn active_audio_apps() -> Vec<String> {
    ensure_com();
    let mut found = wasapi_audio_apps();
    found.extend(gsmc_playing_apps());
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn quita_la_extension_exe_sin_distinguir_mayusculas() {
        assert_eq!(strip_exe("chrome.exe"), "chrome");
        assert_eq!(strip_exe("Code.EXE"), "Code");
        assert_eq!(strip_exe("sin_extension"), "sin_extension");
        assert_eq!(strip_exe(".exe"), "");
    }

    #[test]
    fn nombres_amigables_de_aumid() {
        assert_eq!(friendly_aumid("Spotify.exe"), "Spotify");
        assert_eq!(friendly_aumid("Spotify.EXE"), "Spotify");
        assert_eq!(friendly_aumid("Chrome"), "Chrome");
        assert_eq!(
            friendly_aumid("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Microsoft.ZuneMusic"
        );
        assert_eq!(friendly_aumid("  "), "");
    }

    #[test]
    fn fondo_filtra_primer_plano_y_duplicados() {
        let found = vec![
            "Spotify.exe".to_string(),
            "chrome".to_string(),
            "SPOTIFY".to_string(),
            "  ".to_string(),
            "Discord.exe".to_string(),
            "chrome.exe".to_string(),
        ];
        let background = merge_background(Some("Chrome"), found);
        assert_eq!(
            background,
            vec!["Spotify.exe".to_string(), "Discord.exe".to_string()]
        );
        // Sin primer plano no se excluye ninguna app válida.
        assert_eq!(
            merge_background(None, vec!["Spotify".to_string(), "spotify.exe".to_string()]),
            vec!["Spotify".to_string()]
        );
        assert!(merge_background(Some("spotify"), vec!["Spotify.exe".to_string()]).is_empty());
    }

    #[test]
    fn el_sampler_real_no_falla() {
        let started = Instant::now();
        let sample = SystemSampler.sample();
        let elapsed = started.elapsed();
        // Solo comprueba que las llamadas Win32/WASAPI/GSMTC responden en esta máquina.
        assert!(sample.idle_secs < 60 * 60 * 24 * 365);
        assert!(
            elapsed.as_millis() < 500,
            "el muestreo real tardo demasiado: {elapsed:?}"
        );
        if let Some(app) = &sample.app {
            assert!(!app.is_empty());
            assert!(!app.to_lowercase().ends_with(".exe"));
            assert!(
                !sample
                    .background
                    .iter()
                    .any(|bg| app_key(bg) == app_key(app)),
                "el fondo no debe repetir el primer plano"
            );
        }
        for name in &sample.background {
            assert!(!name.is_empty());
            assert!(!name.to_lowercase().ends_with(".exe"));
        }
        // Segunda llamada: COM ya está inicializado y el coste debe seguir siendo bajo.
        let again = Instant::now();
        let _ = SystemSampler.sample();
        assert!(again.elapsed().as_millis() < 500);
        let _ = foreground_app();
        let _ = user_idle_seconds();
        let _ = active_audio_apps();
    }
}
