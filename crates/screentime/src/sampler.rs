//! Muestreo real de Windows: aplicación en primer plano, inactividad del usuario,
//! superficies del sistema, apps UWP, pantalla mantenida encendida y aplicaciones que
//! reproducen audio o medios en segundo plano.

use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
use windows::Win32::Foundation::{CloseHandle, HWND, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Power::{
    CallNtPowerInformation, ES_DISPLAY_REQUIRED, SystemExecutionState,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GA_ROOTOWNER, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetWindowThreadProcessId,
};
use windows::core::{GUID, Interface, PCWSTR, PWSTR, w};

use crate::tracker::app_key;

/// CLSID del enumerador de dispositivos de audio de Windows (`MMDeviceEnumerator`).
const CLSID_MMDEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
/// Código bruto de `GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing`.
const GSMTC_PLAYING: i32 = 4;

/// Procesos de Windows que son superficies del sistema (pantalla de bloqueo, menús,
/// búsqueda, teclado táctil…): no son aplicaciones del usuario y no se cuentan.
const SYSTEM_SURFACES: &[&str] = &[
    "lockapp",
    "logonui",
    "searchhost",
    "searchapp",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "textinputhost",
    "screenclippinghost",
];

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
    /// Algo mantiene la pantalla encendida (`ES_DISPLAY_REQUIRED`): un vídeo, un juego a
    /// pantalla completa o una llamada. El intervalo no se trata como inactivo.
    pub display_required: bool,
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
            display_required: display_required(),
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

/// Verdadero si una app pide a Windows mantener la pantalla encendida: un vídeo, un
/// juego a pantalla completa o una llamada (`ES_DISPLAY_REQUIRED`). No pide administrador.
pub fn display_required() -> bool {
    let mut state = 0u32;
    let out = Some((&mut state as *mut u32).cast());
    // SAFETY: el búfer de salida es un u32 y se pasa su tamaño; no hay entrada.
    let read = unsafe {
        CallNtPowerInformation(
            SystemExecutionState,
            None,
            0,
            out,
            std::mem::size_of::<u32>() as u32,
        )
    };
    read.is_ok() && state & ES_DISPLAY_REQUIRED.0 != 0
}

/// Verdadero para procesos que son superficies de Windows y no aplicaciones del usuario.
pub fn is_system_surface(name: &str) -> bool {
    let key = app_key(name);
    SYSTEM_SURFACES.contains(&key.as_str())
}

/// Clase de ventana del Explorador que es una carpeta abierta; el escritorio y la barra de
/// tareas no cuentan como app.
pub fn is_folder_class(class_name: &str) -> bool {
    class_name.eq_ignore_ascii_case("CabinetWClass")
        || class_name.eq_ignore_ascii_case("ExploreWClass")
}

/// Nombre de clase de una ventana (vacío si Windows no lo devuelve).
fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: búfer local del tamaño máximo que escribe GetClassNameW.
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buffer[..(len as usize).min(buffer.len())])
    }
}

/// Pid del proceso dueño de la primera ventana hija de clase `class` dentro de `frame`.
fn child_window_pid(frame: HWND, class: PCWSTR) -> Option<u32> {
    // SAFETY: llamadas Win32 con el handle recibido; sin búferes propios.
    unsafe {
        let child = FindWindowExW(Some(frame), None, class, None).ok()?;
        let mut pid = 0u32;
        if GetWindowThreadProcessId(child, Some(&mut pid)) == 0 || pid == 0 {
            return None;
        }
        Some(pid)
    }
}

/// Ejecutable del marco común de las apps UWP (`ApplicationFrameHost.exe`).
fn is_application_frame_host(exe_path: &str) -> bool {
    exe_path
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|file| file.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
}

/// Proceso real de una app de la Tienda (UWP): si la ventana pertenece al marco
/// `ApplicationFrameHost.exe`, la app corre en el `Windows.UI.Core.CoreWindow` hijo y su
/// proceso es el que da nombre e icono a la app.
fn uwp_app(frame: HWND, frame_pid: u32, exe_path: &str) -> Option<(String, u32)> {
    if !is_application_frame_host(exe_path) {
        return None;
    }
    let app_pid = child_window_pid(frame, w!("Windows.UI.Core.CoreWindow"))?;
    if app_pid == frame_pid || app_pid == std::process::id() {
        return None;
    }
    process_image_info(app_pid).map(|(name, _)| (name, app_pid))
}

/// Devuelve `(nombre_exe, pid)` de la app en primer plano. El nombre no incluye ruta ni
/// `.exe` (por ejemplo `"Code"` o `"chrome"`).
///
/// - Un diálogo pertenece a la ventana de su app (`GA_ROOTOWNER`).
/// - Una app UWP se atribuye al proceso real dentro del marco de `ApplicationFrameHost`.
/// - Las superficies de Windows (bloqueo, menús, búsqueda…), el propio DUX y el escritorio
///   o la barra de tareas de `explorer` devuelven `None`; `explorer` solo cuenta cuando
///   hay una ventana de carpeta.
pub fn foreground_app() -> Option<(String, u32)> {
    // SAFETY: llamadas Win32 con búferes y handles liberados en la misma función.
    unsafe {
        let front = GetForegroundWindow();
        if front.0.is_null() {
            return None;
        }
        // Un diálogo u otra ventana con dueño pertenece a la ventana de su app.
        let owner = GetAncestor(front, GA_ROOTOWNER);
        let hwnd = if owner.0.is_null() { front } else { owner };
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0
            || pid == 0
            || pid == std::process::id()
        {
            return None;
        }
        let (name, path) = process_image_info(pid)?;
        // Apps UWP: el marco es ApplicationFrameHost; cuenta el proceso del CoreWindow.
        let (name, pid) = uwp_app(hwnd, pid, &path).unwrap_or((name, pid));
        if pid == std::process::id() || is_system_surface(&name) {
            return None;
        }
        if app_key(&name) == "explorer" && !is_folder_class(&window_class(hwnd)) {
            return None;
        }
        Some((name, pid))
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
#[path = "../tests/unit/sampler_tests.rs"]
mod tests;
