//! Vigila la ventana en primer plano para decidir si la isla se oculta o se reduce.
//!
//! Los hooks WinEvent fuera de contexto solo avisan con `WM_APP_FOREGROUND` a la ventana
//! de la isla; la app consulta `probe()` cuando llega el aviso.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GA_ROOT, GWL_EXSTYLE, GWL_STYLE,
    GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, OBJID_WINDOW, PostMessageW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WS_CAPTION, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_THICKFRAME,
};

/// Aviso a la ventana de la isla cuando puede haber cambiado lo que tapa el monitor.
pub const WM_APP_FOREGROUND: u32 = WM_APP + 1;
/// Aviso a la ventana de la isla cuando apareció una ventana topmost ajena.
pub const WM_APP_TOPMOST: u32 = WM_APP + 5;

/// Margen (px) bajo el borde superior en el que una ventana ajustada tapa la isla.
const TOP_SLACK: i32 = 16;
/// Frecuencia máxima de avisos mientras se mueve la ventana en primer plano.
const MOVE_EVERY_MS: u64 = 100;

/// Clases del escritorio y del shell que nunca cuentan como app en primer plano.
const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "ApplicationManager_DesktopShellWindow",
    "MultitaskingViewFrame",
];

/// Lo que tapa la isla en su monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForegroundState {
    /// La ventana en primer plano ocupa todo el monitor.
    pub fullscreen: bool,
    /// La ventana en primer plano está maximizada o tapa la franja superior central.
    pub covered: bool,
}

/// Datos ya consultados de una ventana, para clasificarla sin tocar Win32.
#[derive(Clone, Copy, Debug)]
pub struct WindowInfo {
    pub rect: RECT,
    pub zoomed: bool,
    pub framed: bool,
    pub topmost: bool,
    pub tool: bool,
    pub shell: bool,
}

fn fills_monitor(window: RECT, monitor: RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

/// La ventana toca el borde superior y cruza la franja central donde vive la isla.
fn covers_top_band(window: RECT, monitor: RECT, band_half_px: i32) -> bool {
    let center = (monitor.left + monitor.right) / 2;
    let monitor_w = (monitor.right - monitor.left).max(1);
    let window_w = (window.right - window.left).max(0);
    // Solo una ventana ancha (tres cuartos del monitor) cuenta como que tapa la isla;
    // una ventana normal que toque el borde superior no debe reducirla.
    window.top <= monitor.top + TOP_SLACK
        && window.bottom > monitor.top
        && window_w * 4 >= monitor_w * 3
        && window.left < center + band_half_px
        && window.right > center - band_half_px
}

/// Clasifica la ventana que está en primer plano del monitor de la isla.
pub fn classify(info: &WindowInfo, monitor: RECT, band_half_px: i32) -> ForegroundState {
    if info.shell {
        return ForegroundState::default();
    }
    let fills = fills_monitor(info.rect, monitor);
    // Sin marco que llene el monitor es pantalla completa; una maximizada con
    // marco nunca lo es, aunque IsZoomed sea verdadero.
    if fills && !info.framed {
        return ForegroundState {
            fullscreen: true,
            covered: true,
        };
    }
    // Ventanas flotantes pequeñas (PiP, widgets) no tapan la isla.
    if info.tool || info.topmost {
        return ForegroundState::default();
    }
    // Maximizada real con marco en este monitor, o ancha y ajustada arriba.
    let maximized = info.zoomed && info.framed && fills;
    ForegroundState {
        fullscreen: false,
        covered: maximized || covers_top_band(info.rect, monitor, band_half_px),
    }
}

/// Rectángulo del monitor primario en píxeles físicos.
pub fn primary_monitor_rect() -> Option<RECT> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info)
            .as_bool()
            .then_some(info.rcMonitor)
    }
}

/// `true` si la ventana está visible y no minimizada.
pub fn is_visible_window(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

/// `true` si la ventana en primer plano pertenece a DUX o no hay ninguna.
/// Ventana en primer plano (0 si no hay). Sirve para detectar cambios de primer plano.
pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn foreground_is_ours() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return true;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..len as usize])
}

/// Evalúa la ventana en primer plano contra `monitor` (píxeles físicos).
/// `band_half_px` es la mitad del ancho que ocupa la isla, en píxeles físicos.
pub fn probe_on(band_half_px: i32, monitor: RECT) -> ForegroundState {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() || !is_visible_window(hwnd) {
            return ForegroundState::default();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return ForegroundState::default();
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return ForegroundState::default();
        }
        let class = class_name(hwnd);
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let info = WindowInfo {
            rect,
            zoomed: IsZoomed(hwnd).as_bool(),
            framed: style & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0,
            topmost: ex & WS_EX_TOPMOST.0 != 0,
            tool: ex & WS_EX_TOOLWINDOW.0 != 0,
            shell: SHELL_CLASSES.contains(&class.as_str()),
        };
        classify(&info, monitor, band_half_px)
    }
}

/// Evalúa la ventana en primer plano del monitor primario (el de la isla).
/// `band_half_px` es la mitad del ancho que ocupa la isla, en píxeles físicos.
pub fn probe(band_half_px: i32) -> ForegroundState {
    match primary_monitor_rect() {
        Some(monitor) => probe_on(band_half_px, monitor),
        None => ForegroundState::default(),
    }
}

/// `true` como mucho una vez cada `MOVE_EVERY_MS`; evita inundar mientras se arrastra.
fn look_at_move(last: u64, now: u64) -> bool {
    now.saturating_sub(last) >= MOVE_EVERY_MS
}

thread_local! {
    static TARGET: Cell<isize> = const { Cell::new(0) };
    static FG_HOOK: Cell<isize> = const { Cell::new(0) };
    static MIN_HOOK: Cell<isize> = const { Cell::new(0) };
    static LOC_HOOK: Cell<isize> = const { Cell::new(0) };
    static SHOW_HOOK: Cell<isize> = const { Cell::new(0) };
    static LOC_PID: Cell<u32> = const { Cell::new(0) };
    static MOVED_AT: Cell<u64> = const { Cell::new(0) };
}

fn post_message(message: u32) {
    let target = TARGET.with(Cell::get);
    if target != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(target as *mut _)), message, WPARAM(0), LPARAM(0));
        }
    }
}

fn post() {
    post_message(WM_APP_FOREGROUND);
}

/// `true` si la ventana mostrada es de nivel superior, visible y topmost: solo esas pueden
/// quedar por encima de la isla sin cambiar el primer plano.
fn shown_topmost(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() || GetAncestor(hwnd, GA_ROOT) != hwnd {
            return false;
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        ex & WS_EX_TOPMOST.0 != 0
    }
}

/// Ventana de nivel superior que acaba de mostrarse (p. ej. un widget, un dock o un menú
/// topmost). El filtro descarta hijos y ventanas normales sin tocar nada más.
unsafe extern "system" fn on_show(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 {
        return;
    }
    if shown_topmost(hwnd) {
        post_message(WM_APP_TOPMOST);
    }
}

/// Limita el hook de ubicación al proceso de la ventana en primer plano.
fn rehook_location_for(hint: Option<HWND>) {
    unsafe {
        let mut foreground = GetForegroundWindow();
        if foreground.0.is_null()
            && let Some(hint) = hint
        {
            foreground = hint;
        }
        let mut pid = 0u32;
        if !foreground.0.is_null() {
            GetWindowThreadProcessId(foreground, Some(&mut pid));
        }
        if pid == LOC_PID.with(Cell::get) && LOC_HOOK.with(Cell::get) != 0 {
            return;
        }
        let old = LOC_HOOK.with(|hook| hook.replace(0));
        if old != 0 {
            let _ = UnhookWinEvent(HWINEVENTHOOK(old as *mut _));
        }
        LOC_PID.with(|cell| cell.set(pid));
        if pid == 0 {
            return;
        }
        let hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(on_event),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        LOC_HOOK.with(|cell| cell.set(hook.0 as isize));
    }
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        rehook_location_for(Some(hwnd));
        post();
        return;
    }
    if event == EVENT_SYSTEM_MINIMIZESTART || event == EVENT_SYSTEM_MINIMIZEEND {
        post();
        return;
    }
    // Ubicación: solo la ventana en primer plano, no cursores ni hijos.
    let foreground = unsafe { GetForegroundWindow() };
    if id_object == OBJID_WINDOW.0 && id_child == 0 && hwnd == foreground {
        let now = unsafe { GetTickCount64() };
        if look_at_move(MOVED_AT.with(Cell::get), now) {
            MOVED_AT.with(|cell| cell.set(now));
            post();
        }
    }
}

/// Empieza a vigilar; los avisos llegan a `hwnd` como `WM_APP_FOREGROUND`.
/// Debe llamarse en el hilo de UI que tenga el bucle de mensajes.
pub fn start(hwnd: HWND) {
    TARGET.with(|cell| cell.set(hwnd.0 as isize));
    if FG_HOOK.with(Cell::get) != 0 {
        return;
    }
    unsafe {
        let foreground = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        FG_HOOK.with(|cell| cell.set(foreground.0 as isize));
        let minimize = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        MIN_HOOK.with(|cell| cell.set(minimize.0 as isize));
        let show = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(on_show),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        SHOW_HOOK.with(|cell| cell.set(show.0 as isize));
    }
    rehook_location_for(None);
}

/// Detiene los hooks (cierre ordenado de la app).
pub fn stop() {
    for hook in [&FG_HOOK, &MIN_HOOK, &LOC_HOOK, &SHOW_HOOK] {
        let old = hook.with(|cell| cell.replace(0));
        if old != 0 {
            unsafe {
                let _ = UnhookWinEvent(HWINEVENTHOOK(old as *mut _));
            }
        }
    }
    LOC_PID.with(|cell| cell.set(0));
    TARGET.with(|cell| cell.set(0));
}

#[cfg(test)]
#[path = "../tests/unit/foreground_tests.rs"]
mod tests;
