//! Ventana overlay propia: sin borde, topmost, tool window y no activable.
//!
//! El estado de la ventana vive en `GWLP_USERDATA`; el WNDPROC solo encola
//! eventos y el bucle de mensajes los entrega al manejador fuera del WNDPROC.
//! Los clics no activan la ventana (`MA_NOACTIVATE`); el foco de teclado se
//! toma bajo demanda con `take_focus` y se devuelve con `give_back`.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionStretch, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, SetWindowRgn, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{IDropTarget, OleInitialize, OleUninitialize, RevokeDragDrop};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::{HOVER_DEFAULT, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, UnregisterHotKey,
    VK_CONTROL, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GW_HWNDPREV, GWL_EXSTYLE, GWLP_USERDATA, GetClassNameW, GetForegroundWindow, GetMessageW,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_TOPMOST, IDC_ARROW,
    IsIconic, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW,
    PostQuitMessage, RI_MOUSE_LEFT_BUTTON_DOWN, RegisterClassExW, SET_WINDOW_POS_FLAGS, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_HOTKEY, WM_INPUT, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Error, Interface, PCWSTR, Result, w};

use crate::drop::{self, DropSink, EventQueue};
use crate::foreground::{self, WM_APP_FOREGROUND, WM_APP_TOPMOST};
use crate::gfx::{Device, Surface};
use crate::tray::{self, WM_APP_TRAY};

const CLASS_NAME: PCWSTR = w!("DUX.Overlay");
const WINDOW_TITLE: PCWSTR = w!("DUX");
/// Aviso de la ventana overlay: hay eventos pendientes en algún panel flotante.
pub const WM_APP_PANEL: u32 = WM_APP + 3;
/// Aviso desde hilos de trabajo: hay tareas que revisar.
pub const WM_APP_TASKS: u32 = WM_APP + 4;
/// Margen superior por defecto entre el área de trabajo y la ventana, en DIPs.
const TOP_MARGIN: f32 = 8.0;
/// Modificadores del atajo global de DUX: Ctrl+Alt+Espacio sin repetición automática.
pub const HOTKEY_OPEN_MODIFIERS: u32 = MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0;
/// Tecla virtual del atajo global de DUX (Espacio).
pub const HOTKEY_OPEN_VK: u32 = VK_SPACE.0 as u32;

thread_local! {
    /// Modificadores observados en la última tecla entregada por una ventana de panel.
    static LAST_PANEL_KEY_MODIFIERS: Cell<u8> = const { Cell::new(0) };
}

/// Registra los modificadores de una tecla de panel para la captura de atajos.
pub(crate) fn note_panel_key_modifiers(ctrl: bool, alt: bool, shift: bool, win: bool) {
    let bits = u8::from(ctrl) | u8::from(alt) << 1 | u8::from(shift) << 2 | u8::from(win) << 3;
    LAST_PANEL_KEY_MODIFIERS.with(|slot| slot.set(bits));
}

/// Modificadores (Ctrl, Alt, Mayús, Win) de la última tecla entregada por una ventana
/// de panel. Se anotan en su WNDPROC, cuando el estado del teclado es el de la pulsación.
pub fn last_panel_key_modifiers() -> (bool, bool, bool, bool) {
    let bits = LAST_PANEL_KEY_MODIFIERS.with(|slot| slot.get());
    (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0)
}

/// Redondea una longitud en DIPs a píxeles enteros del monitor.
pub fn round_px(dip: f32, scale: f32) -> i32 {
    if dip.is_finite() && scale.is_finite() && scale > 0.0 {
        (dip * scale).round() as i32
    } else {
        0
    }
}

/// Redondea un ancho en DIPs al número par de píxeles más cercano (mínimo 2). Las regiones
/// y el contenido de ancho par se centran en la misma columna de píxeles sin medios píxeles.
pub fn even_px(dip: f32, scale: f32) -> i32 {
    let half = (round_px(dip, scale) as f32 / 2.0).round() as i32;
    (half * 2).max(2)
}

/// Posición entera (px) que centra algo de ancho `width_px` en un viewport de ancho `view_px`.
/// Con ambos anchos pares coincide exactamente con el centro y nunca hay medios píxeles.
pub fn center_in_view_px(view_px: i32, width_px: i32) -> i32 {
    (view_px - width_px).div_euclid(2)
}

/// `true` si el punto cae dentro del rectángulo (x, y, ancho, alto) ampliado `slack` px.
pub fn point_in_rect_px(rect: (i32, i32, i32, i32), x: i32, y: i32, slack: i32) -> bool {
    let (rx, ry, rw, rh) = rect;
    x >= rx - slack && x < rx + rw + slack && y >= ry - slack && y < ry + rh + slack
}

fn normalize_margin(dip: f32) -> f32 {
    if dip.is_finite() {
        dip.max(0.0)
    } else {
        TOP_MARGIN
    }
}

/// Rectángulo de pantalla del viewport fijo: centrado arriba en el monitor primario.
fn viewport_rect_for(width_px: i32, height_px: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let work = info.rcWork;
            (
                work.left + (work.right - work.left - width_px).div_euclid(2),
                work.top,
                width_px,
                height_px,
            )
        } else {
            (0, 0, width_px, height_px)
        }
    }
}

/// `true` si la ventana conserva el estilo `WS_EX_TOPMOST`.
pub(crate) fn is_topmost_window(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize & WS_EX_TOPMOST.0 as usize != 0 }
}

/// Garantiza `WS_EX_TOPMOST` y deja la ventana delante de las demás topmost, sin moverla,
/// redimensionarla ni activarla. Si el estilo se perdió, se restaura antes de reordenar.
pub(crate) fn raise_topmost(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let topmost = WS_EX_TOPMOST.0 as isize;
        if ex & topmost == 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | topmost);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// `true` si los rectángulos (x, y, ancho, alto) y `other` se solapan.
fn overlaps(rect: (i32, i32, i32, i32), other: RECT) -> bool {
    let (x, y, w, h) = rect;
    x < other.right && x + w > other.left && y < other.bottom && y + h > other.top
}

/// Estado del orden z respecto a la isla: qué puede impedir que quede delante.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AboveState {
    /// La ventana de la isla perdió `WS_EX_TOPMOST`.
    pub lost_topmost: bool,
    /// Hay una ventana topmost visible de otro proceso encima que se solapa con la isla.
    pub foreign_topmost: bool,
    /// Hay una ventana visible propia encima que se solapa con la isla.
    pub own_above: bool,
}

/// Clases de ventanas efímeras (menús y tooltips) sobre las que no se reafirma la isla.
fn is_popup_class(hwnd: HWND) -> bool {
    let mut buffer = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if len <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&buffer[..len as usize]);
    name == "#32768" || name.eq_ignore_ascii_case("tooltips_class32")
}

/// `true` si DWM mantiene oculta la ventana (apps de la Tienda en segundo plano).
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            size_of::<u32>() as u32,
        )
    }
    .is_ok();
    ok && cloaked != 0
}

/// Aplica a la ventana una región rectangular (coordenadas locales). La región recorta lo
/// que se ve y lo que recibe clics: fuera de ella la ventana es transparente y atravesable.
fn apply_region(hwnd: HWND, (x, y, w, h): (i32, i32, i32, i32)) -> Result<()> {
    unsafe {
        let region = CreateRectRgn(x, y, x + w, y + h);
        if region.is_invalid() {
            return Err(Error::from_thread());
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return Err(Error::from_thread());
        }
    }
    Ok(())
}

/// Sucesos que la ventana entrega al manejador de la app.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Toca redibujar (primer fotograma, exposición, cambio de tamaño...).
    Paint,
    /// Clic izquierdo dentro de la ventana, en DIPs relativos a su esquina.
    Click { x: f32, y: f32 },
    /// Se soltó el botón izquierdo, en DIPs relativos a la ventana (coordenadas fuera si
    /// había captura de ratón).
    MouseUp { x: f32, y: f32 },
    /// La ventana perdió la captura del ratón (arrastre interrumpido).
    CaptureLost,
    /// Pulsación de teclado (incluida `VK_ESCAPE`, 0x1B); `vk` es la clave virtual Win32.
    Key { vk: u32, ctrl: bool, shift: bool },
    /// Carácter traducido por Windows (`WM_CHAR`), incluido el retroceso 0x08.
    Char(char),
    /// Rueda del ratón con signo; 120 por muesca.
    Wheel { delta: i32 },
    /// Movimiento del puntero dentro de la ventana, en DIPs.
    MouseMove { x: f32, y: f32 },
    /// El puntero salió de la ventana.
    MouseLeave,
    /// La ventana perdió el foco de teclado.
    FocusLost,
    /// Venció un temporizador creado con `Overlay::set_timer`.
    Timer(usize),
    /// Cambió el DPI del monitor; hay que redimensionar y redibujar.
    DpiChanged,
    /// Cambió la ventana en primer plano o se movió; hay que reevaluar la presencia.
    ForegroundChanged,
    /// Apareció una ventana topmost ajena que puede quedar por encima de la isla.
    TopmostShown,
    /// Clic derecho en la isla: abrir el menú contextual.
    ContextMenu,
    /// Clic en el icono de bandeja que pide abrir el menú.
    TrayMenu,
    /// Explorer se reinició; hay que reañadir el icono de bandeja.
    TaskbarCreated,
    /// Algún panel flotante tiene eventos pendientes (`Panel::drain_events`).
    Panel,
    /// Un hilo de trabajo avisa de cambios en las tareas.
    Tasks,
    /// Cambió la apariencia del sistema (tema claro/oscuro).
    ThemeChanged,
    /// El usuario soltó archivos sobre la ventana; rutas en orden de arrastre.
    DropFiles(Vec<String>),
    /// Un arrastre de archivos acaba de entrar en la ventana (OLE `IDropTarget`).
    DragEnter,
    /// El arrastre sigue dentro de la ventana; posición en DIPs relativos a ella.
    DragOver { x: f32, y: f32 },
    /// El arrastre salió de la ventana o se canceló.
    DragLeave,
    /// Se pulsó un atajo global registrado con [`Overlay::register_hotkey`]; `id` es el
    /// identificador con el que se registró.
    GlobalHotkey { id: i32 },
    /// Pulsación del botón izquierdo en cualquier punto del escritorio (raw input): llega
    /// también cuando el clic cae sobre una ventana elevada.
    GlobalLeftDown,
}

/// Despierta la ventana overlay desde cualquier hilo.
#[derive(Clone, Copy, Debug)]
pub struct Waker(isize);

// El identificador de ventana solo se usa con PostMessageW, segura entre hilos.
unsafe impl Send for Waker {}

impl Waker {
    fn post(&self, message: u32) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.0 as *mut core::ffi::c_void)),
                message,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    /// Pide al hilo de UI que revise las tareas (`Event::Tasks`).
    pub fn wake_tasks(&self) {
        self.post(WM_APP_TASKS);
    }

    /// Pide al hilo de UI que revise los paneles flotantes (`Event::Panel`).
    pub fn wake_panel(&self) {
        self.post(WM_APP_PANEL);
    }
}

/// Carácter que se entrega a la app a partir de `WM_CHAR`: texto y retroceso.
fn char_from_wparam(code: u32) -> Option<char> {
    if code == 0x08 {
        return Some('\u{8}');
    }
    if code >= 0x20 && code != 0x7F {
        char::from_u32(code)
    } else {
        None
    }
}

/// Datos que el WNDPROC necesita; se apunta aquí desde `GWLP_USERDATA`.
struct WindowState {
    hwnd: HWND,
    /// Cola compartida con el destino OLE (`DropSink`).
    events: EventQueue,
    scale: Cell<f32>,
    /// Ventana que tenía el foco antes de `take_focus` (0 si no hay).
    prev: Cell<isize>,
}

impl WindowState {
    fn push(&self, event: Event) {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back(event);
    }

    fn take(&self) -> Option<Event> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
    }
}

/// Ventana overlay y su superficie de composición.
pub struct Overlay {
    // El orden de declaración fija el de liberación: primero lo visual, al final el dispositivo.
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    _visual: SpriteVisual,
    _brush: CompositionSurfaceBrush,
    surface: Surface,
    device: Arc<Device>,
    state: Box<WindowState>,
    /// Superficie asignada actualmente (viewport completo: solo crece).
    surface_px: (u32, u32),
    /// Tamaño lógico pedido para el viewport fijo (DIPs), p. ej. la cota máxima de la isla.
    viewport_dip: (f32, f32),
    /// Tamaño del viewport aplicado a la ventana (px).
    viewport_px: (i32, i32),
    /// Rectángulo de pantalla del viewport fijo (x, y, ancho, alto en px).
    viewport_rect: Option<(i32, i32, i32, i32)>,
    /// Región visible actual de la ventana (coordenadas locales, px): el rectángulo de la
    /// isla en cada fotograma. Recorta el dibujo y los clics.
    region: Option<(i32, i32, i32, i32)>,
    /// Último tamaño de isla y de contenido pedidos (DIPs), para reaplicar el margen.
    size_dip: (f32, f32),
    content_dip: (f32, f32),
    /// Rectángulo visible actual de la isla en píxeles.
    size_px: (i32, i32),
    /// Tamaño del contenido dibujado en la superficie, en píxeles.
    content_px: (i32, i32),
    /// Origen del contenido dentro del viewport (ventana), en píxeles.
    origin_px: (i32, i32),
    /// Clave de la última disposición aplicada para no repetir cambios innecesarios.
    layout_key: Option<(i32, i32, i32, i32, u32, u32)>,
    /// Separación superior respecto al área de trabajo del monitor primario, en DIPs.
    top_margin: f32,
    /// Referencia viva del destino OLE registrado con `RegisterDragDrop`.
    drop_target: Option<IDropTarget>,
    /// `OleInitialize` se llamó con éxito en el hilo de UI y toca `OleUninitialize`.
    ole_initialized: bool,
    /// Ids de atajos globales registrados con la ventana; se dan de baja al cerrarla.
    hotkeys: Mutex<Vec<i32>>,
}

impl Overlay {
    /// Crea la ventana (oculta) con su dispositivo y superficie. Debe llamarse en el hilo de UI.
    pub fn create() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS_NAME,
                ..Default::default()
            };
            // Un segundo registro de la misma clase falla con ERROR_CLASS_ALREADY_EXISTS; es inocuo.
            RegisterClassExW(&class);

            // OLE en el hilo de UI para registrar el destino de arrastrar y soltar.
            let ole_initialized = OleInitialize(None).is_ok();
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                CLASS_NAME,
                WINDOW_TITLE,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            // Raw input del ratón en todo el escritorio (también sin foco): los clics sobre
            // ventanas elevadas no se ven con GetAsyncKeyState desde integridad media (UIPI).
            let rid = RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x02,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };
            let _ = RegisterRawInputDevices(&[rid], size_of::<RAWINPUTDEVICE>() as u32);
            let device = Arc::new(Device::new()?);
            let overlay = match Self::attach(hwnd, device, ole_initialized) {
                Ok(overlay) => overlay,
                Err(error) => {
                    if ole_initialized {
                        OleUninitialize();
                    }
                    let _ = DestroyWindow(hwnd);
                    return Err(error);
                }
            };
            foreground::start(hwnd);
            Ok(overlay)
        }
    }

    unsafe fn attach(hwnd: HWND, device: Arc<Device>, ole_initialized: bool) -> Result<Self> {
        unsafe {
            let compositor = device.compositor();
            let interop: ICompositorDesktopInterop = compositor.cast()?;
            let target = interop.CreateDesktopWindowTarget(hwnd, true)?;

            let root = compositor.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            target.SetRoot(&root)?;

            let surface = device.create_surface(1, 1)?;
            let brush = compositor.CreateSurfaceBrushWithSurface(surface.raw())?;
            // La superficie se pinta en píxeles físicos desde la esquina superior izquierda.
            brush.SetStretch(CompositionStretch::None)?;
            brush.SetHorizontalAlignmentRatio(0.0)?;
            brush.SetVerticalAlignmentRatio(0.0)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            root.Children()?.InsertAtTop(&visual)?;

            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let events: EventQueue = Arc::new(std::sync::Mutex::new(VecDeque::new()));
            let state = Box::new(WindowState {
                hwnd,
                events: Arc::clone(&events),
                scale: Cell::new(scale),
                prev: Cell::new(0),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*state as *const WindowState as isize);
            let drop_target = drop::register(hwnd, DropSink::new(events), ole_initialized);

            Ok(Self {
                _target: target,
                _root: root,
                _visual: visual,
                _brush: brush,
                surface,
                device,
                state,
                surface_px: (1, 1),
                viewport_dip: (720.0, 420.0),
                viewport_px: (0, 0),
                viewport_rect: None,
                region: None,
                size_dip: (0.0, 0.0),
                content_dip: (0.0, 0.0),
                size_px: (1, 1),
                content_px: (1, 1),
                origin_px: (0, 0),
                layout_key: None,
                top_margin: TOP_MARGIN,
                drop_target,
                ole_initialized,
                hotkeys: Mutex::new(Vec::new()),
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.state.hwnd
    }

    /// Escala actual del monitor (1.0 = 96 DPI).
    pub fn scale(&self) -> f32 {
        self.state.scale.get()
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    pub fn dwrite(&self) -> &IDWriteFactory {
        self.device.dwrite()
    }

    /// Dispositivo gráfico compartido para paneles y pintura.
    pub fn device(&self) -> Arc<Device> {
        Arc::clone(&self.device)
    }

    /// Permite despertar la ventana desde hilos de trabajo.
    pub fn waker(&self) -> Waker {
        Waker(self.state.hwnd.0 as isize)
    }

    /// Toma el foco de teclado para escribir en un campo, guardando la ventana
    /// que lo tenía para `give_back`. No debe usarse para activar por clic.
    pub fn take_focus(&self) {
        let hwnd = self.state.hwnd;
        unsafe {
            let fg = GetForegroundWindow();
            if fg == hwnd {
                return;
            }
            self.state.prev.set(fg.0 as isize);
            if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
                return;
            }
            // Si Windows deniega el cambio, compartir la cola de entrada con la
            // ventana en primer plano lo permite.
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return;
            }
            let ui_tid = GetCurrentThreadId();
            let fg_tid = GetWindowThreadProcessId(fg, None);
            if fg_tid == 0 {
                return;
            }
            if fg_tid == ui_tid {
                let _ = SetForegroundWindow(hwnd);
                return;
            }
            if AttachThreadInput(ui_tid, fg_tid, true).as_bool() {
                let _ = SetForegroundWindow(hwnd);
                let _ = AttachThreadInput(ui_tid, fg_tid, false);
            }
        }
    }

    /// `true` si la ventana es la que tiene el foco de teclado.
    pub fn owns_focus(&self) -> bool {
        unsafe { GetForegroundWindow() == self.state.hwnd }
    }

    /// Devuelve el foco a la ventana anterior si la isla aún lo conserva.
    pub fn give_back(&self) {
        let prev = self.state.prev.replace(0);
        if prev != 0 && self.owns_focus() {
            unsafe {
                let target = HWND(prev as *mut core::ffi::c_void);
                if SetForegroundWindow(target).as_bool() {
                    return;
                }
                // Windows puede denegar el cambio directo: compartir la cola de entrada
                // con el hilo de la ventana anterior lo permite.
                let ui_tid = GetCurrentThreadId();
                let target_tid = GetWindowThreadProcessId(target, None);
                if target_tid != 0
                    && target_tid != ui_tid
                    && AttachThreadInput(ui_tid, target_tid, true).as_bool()
                {
                    let _ = SetForegroundWindow(target);
                    let _ = AttachThreadInput(ui_tid, target_tid, false);
                }
            }
        }
    }

    /// Activa o desactiva el paso de clics a las ventanas de debajo (`WS_EX_TRANSPARENT`).
    pub fn set_click_through(&self, enabled: bool) {
        unsafe {
            let hwnd = self.state.hwnd;
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let flag = WS_EX_TRANSPARENT.0 as isize;
            let new = if enabled { ex | flag } else { ex & !flag };
            if new == ex {
                return;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// Fija el tamaño del viewport fijo de la isla (DIPs), p. ej. la cota máxima de cualquier
    /// forma. La ventana mantiene siempre ese tamaño y posición (centrada arriba del monitor);
    /// lo que cambia entre fotogramas es solo su región visible, que recorta dibujo y clics
    /// sin tocar la geometría de la ventana. Así el compositor nunca presenta un tamaño de
    /// ventana desfasado del contenido.
    pub fn set_viewport(&mut self, width_dip: f32, height_dip: f32) -> Result<()> {
        if width_dip.is_finite() && height_dip.is_finite() && width_dip > 0.0 && height_dip > 0.0 {
            self.viewport_dip = (width_dip, height_dip);
            self.layout_key = None;
            if self.size_dip.0 > 0.0 {
                let (window, content, margin) = (self.size_dip, self.content_dip, self.top_margin);
                return self.set_layout(window, content, margin);
            }
        }
        Ok(())
    }

    /// Ajusta la isla con ventana y contenido iguales (azúcar sobre `set_layout`).
    pub fn set_size(&mut self, width_dip: f32, height_dip: f32) -> Result<()> {
        self.set_layout(
            (width_dip, height_dip),
            (width_dip, height_dip),
            self.top_margin,
        )
    }

    /// Prepara un fotograma: la isla visible mide `window` (DIPs), el contenido dibujado mide
    /// `content` (DIPs) y queda a `margin` DIPs del borde superior del área de trabajo. El
    /// contenido se dibuja en la esquina de la superficie y el visual se centra en el
    /// viewport en píxeles enteros; la región de la ventana (centrada arriba, del tamaño de
    /// `window`) recorta y recibe los clics. Durante un morph el contenido no cambia y solo
    /// cambia la región: si el recorte se aplica un fotograma antes o después, se ve un
    /// estado intermedio válido y nunca un salto de posición.
    pub fn set_layout(
        &mut self,
        window: (f32, f32),
        content: (f32, f32),
        margin: f32,
    ) -> Result<()> {
        let scale = self.scale().max(0.01);
        let win_w = even_px(window.0, scale).max(2);
        let win_h = round_px(window.1, scale).max(1);
        let content_w = even_px(content.0, scale).max(2);
        let content_h = round_px(content.1, scale).max(1);
        let margin = normalize_margin(margin);
        let margin_px = round_px(margin, scale).max(0);
        let key = (
            win_w,
            win_h,
            content_w,
            content_h,
            margin.to_bits(),
            scale.to_bits(),
        );
        if self.layout_key == Some(key) {
            return Ok(());
        }
        self.size_dip = window;
        self.content_dip = content;
        self.top_margin = margin;
        let (mut view_w, mut view_h) = (
            even_px(self.viewport_dip.0, scale).max(2),
            round_px(self.viewport_dip.1, scale).max(1),
        );
        // Si el contenido o la isla no caben en el viewport reservado, se amplía una vez.
        let need_w = content_w.max(win_w);
        let need_h = (content_h + margin_px).max(win_h + margin_px);
        if need_w > view_w || need_h > view_h {
            view_w = view_w.max(need_w);
            view_h = view_h.max(need_h);
            self.viewport_dip = (view_w as f32 / scale, view_h as f32 / scale);
        }
        self.apply_viewport(view_w, view_h)?;
        let (ox, oy) = (center_in_view_px(view_w, content_w), margin_px);
        self._visual.SetSize(Vector2 {
            x: content_w as f32,
            y: content_h as f32,
        })?;
        self._visual.SetOffset(Vector3 {
            x: ox as f32,
            y: oy as f32,
            z: 0.0,
        })?;
        let region = (center_in_view_px(view_w, win_w), margin_px, win_w, win_h);
        if self.region != Some(region) {
            apply_region(self.state.hwnd, region)?;
            self.region = Some(region);
        }
        self.layout_key = Some(key);
        self.size_px = (win_w, win_h);
        self.content_px = (content_w, content_h);
        self.origin_px = (ox, oy);
        Ok(())
    }

    /// Aplica el tamaño del viewport a la ventana (solo cuando cambia: arranque o DPI) y
    /// reserva la superficie para que quepa entera. No se llama en cada fotograma del morph.
    fn apply_viewport(&mut self, view_w: i32, view_h: i32) -> Result<()> {
        if self.viewport_px == (view_w, view_h) && self.viewport_rect.is_some() {
            return Ok(());
        }
        self.ensure_surface(view_w as u32, view_h as u32)?;
        let (x, y, w, h) = viewport_rect_for(view_w, view_h);
        // Si ya es topmost, el cambio de tamaño no altera su lugar entre las topmost; si
        // perdió el estilo, se restaura aquí (mismo patrón que la barra de PixelPerch).
        let order = if is_topmost_window(self.state.hwnd) {
            SWP_NOZORDER
        } else {
            SET_WINDOW_POS_FLAGS(0)
        };
        unsafe {
            let _ = SetWindowPos(
                self.state.hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | order,
            );
        }
        self.viewport_px = (view_w, view_h);
        self.viewport_rect = Some((x, y, w, h));
        // La región depende del viewport: se reaplica en `set_layout` con las coordenadas nuevas.
        self.region = None;
        Ok(())
    }

    /// Crea una superficie nueva (más grande que la actual) y la enlaza al visual. El área
    /// sobrante queda transparente y la región de la ventana nunca la deja ver.
    fn ensure_surface(&mut self, width_px: u32, height_px: u32) -> Result<()> {
        if width_px <= self.surface_px.0 && height_px <= self.surface_px.1 {
            return Ok(());
        }
        let alloc_w = width_px.max(self.surface_px.0);
        let alloc_h = height_px.max(self.surface_px.1);
        let surface = self.device.create_surface(alloc_w, alloc_h)?;
        let brush = self
            .device
            .compositor()
            .CreateSurfaceBrushWithSurface(surface.raw())?;
        // La superficie se pinta en píxeles físicos desde la esquina superior izquierda.
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        self._visual.SetBrush(&brush)?;
        self._brush = brush;
        self.surface = surface;
        self.surface_px = (alloc_w, alloc_h);
        Ok(())
    }

    /// Origen del contenido (esquina superior izquierda de la superficie) respecto a la
    /// ventana, en DIPs. Se descuenta al convertir clics y punteros a coordenadas del contenido.
    pub fn content_origin(&self) -> (f32, f32) {
        let scale = self.scale().max(0.01);
        (
            self.origin_px.0 as f32 / scale,
            self.origin_px.1 as f32 / scale,
        )
    }

    /// Rectángulo visible actual de la isla en coordenadas de pantalla, si ya hay viewport
    /// y región aplicados.
    fn visible_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let (vx, vy, vw, vh) = self.viewport_rect?;
        let (rx, ry, rw, rh) = self.region.unwrap_or((0, 0, vw, vh));
        Some((vx + rx, vy + ry, rw, rh))
    }

    /// `true` si el punto de pantalla cae en el rectángulo visible actual de la isla (su
    /// región, no el viewport fijo), con 2 px de margen. Si aún no hay región, se considera
    /// dentro para no colapsar por error.
    pub fn point_in_visible(&self, x: i32, y: i32) -> bool {
        let (Some((vx, vy, _, _)), Some((rx, ry, rw, rh))) = (self.viewport_rect, self.region)
        else {
            return true;
        };
        point_in_rect_px((vx + rx, vy + ry, rw, rh), x, y, 2)
    }

    /// Cambia el margen superior respecto al área de trabajo (DIPs) y reaplica la isla.
    /// Con 0.0 la isla queda pegada al borde superior del área de trabajo.
    pub fn set_top_margin(&mut self, dip: f32) {
        let dip = normalize_margin(dip);
        if dip == self.top_margin {
            return;
        }
        self.top_margin = dip;
        if self.size_dip.0 > 0.0 {
            self.layout_key = None;
            let (window, content) = (self.size_dip, self.content_dip);
            let _ = self.set_layout(window, content, dip);
        }
    }

    /// Arma (o rearma) un temporizador de la ventana; al vencer llega `Event::Timer(id)`.
    pub fn set_timer(&self, id: usize, ms: u32) {
        unsafe {
            let _ = SetTimer(Some(self.state.hwnd), id, ms.max(1), None);
        }
    }

    pub fn clear_timer(&self, id: usize) {
        unsafe {
            let _ = KillTimer(Some(self.state.hwnd), id);
        }
    }

    /// Registra un atajo global que Windows enviará a esta ventana como
    /// `Event::GlobalHotkey { id }`. Devuelve `false` si el sistema lo rechaza (por ejemplo
    /// porque la combinación ya está en uso por otra aplicación).
    pub fn register_hotkey(&self, id: i32, modifiers: u32, vk: u32) -> bool {
        let registered = unsafe {
            RegisterHotKey(Some(self.state.hwnd), id, HOT_KEY_MODIFIERS(modifiers), vk).is_ok()
        };
        if registered {
            let mut ids = self
                .hotkeys
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        registered
    }

    /// Da de baja un atajo global registrado con [`Self::register_hotkey`].
    pub fn unregister_hotkey(&self, id: i32) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.state.hwnd), id);
        }
        let mut ids = self
            .hotkeys
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ids.retain(|registered| *registered != id);
    }

    /// Da de baja todos los atajos globales que sigan registrados con la ventana.
    fn unregister_all_hotkeys(&self) {
        let ids = std::mem::take(
            &mut *self
                .hotkeys
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for id in ids {
            unsafe {
                let _ = UnregisterHotKey(Some(self.state.hwnd), id);
            }
        }
    }

    /// Muestra u oculta la ventana sin activarla ni robar el foco. Al pasar de oculta a
    /// visible reafirma el topmost: volver de `SW_HIDE` (p. ej. tras pantalla completa) puede
    /// dejarla detrás de otras ventanas topmost.
    pub fn set_visible(&self, visible: bool) {
        let was_visible = self.is_visible();
        unsafe {
            let _ = ShowWindow(
                self.state.hwnd,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
        if visible && !was_visible {
            self.bring_to_front();
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.state.hwnd).as_bool() }
    }

    /// `true` si la ventana conserva el estilo topmost.
    pub fn is_topmost(&self) -> bool {
        is_topmost_window(self.state.hwnd)
    }

    /// Pone la isla delante de las demás ventanas topmost sin moverla, redimensionarla ni
    /// activarla (no roba el foco). Restaura `WS_EX_TOPMOST` si se perdió.
    pub fn bring_to_front(&self) {
        raise_topmost(self.state.hwnd);
    }

    /// Comprueba de forma barata si la isla perdió el topmost o si otra ventana visible
    /// queda por encima y se solapa con su rectángulo actual. Recorre solo las ventanas
    /// anteriores en el orden z (`GW_HWNDPREV`), deteniéndose en la primera que solape.
    pub fn above_state(&self) -> AboveState {
        let mut state = AboveState {
            lost_topmost: !self.is_topmost(),
            ..Default::default()
        };
        let Some(rect) = self.visible_rect() else {
            return state;
        };
        if state.lost_topmost {
            return state;
        }
        unsafe {
            let own_pid = GetCurrentProcessId();
            let mut prev = GetWindow(self.state.hwnd, GW_HWNDPREV).unwrap_or_default();
            while !prev.0.is_null() {
                let visible = IsWindowVisible(prev).as_bool() && !IsIconic(prev).as_bool();
                let mut other = RECT::default();
                if visible
                    && GetWindowRect(prev, &mut other).is_ok()
                    && overlaps(rect, other)
                    && !is_popup_class(prev)
                    && !is_cloaked(prev)
                {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(prev, Some(&mut pid));
                    if pid == own_pid {
                        state.own_above = true;
                    } else {
                        state.foreign_topmost = true;
                    }
                    break;
                }
                prev = GetWindow(prev, GW_HWNDPREV).unwrap_or_default();
            }
        }
        state
    }

    /// Captura el ratón para seguir recibiendo movimiento y soltado fuera de la ventana
    /// (arrastres internos, como reordenar métricas).
    pub fn capture_mouse(&self) {
        unsafe {
            let _ = SetCapture(self.state.hwnd);
        }
    }

    /// Suelta la captura del ratón si la tenía esta ventana.
    pub fn release_mouse(&self) {
        unsafe {
            let _ = ReleaseCapture();
        }
    }

    /// Deja de recibir arrastres OLE, da de baja los atajos globales y cierra la ventana
    /// terminando el bucle de mensajes.
    pub fn close(&mut self) {
        if self.alive() {
            self.unregister_drop();
            self.unregister_all_hotkeys();
            unsafe {
                let _ = DestroyWindow(self.state.hwnd);
            }
        }
    }

    /// Quita el destino OLE de la ventana antes de destruirla.
    fn unregister_drop(&mut self) {
        if self.drop_target.take().is_some() {
            unsafe {
                let _ = RevokeDragDrop(self.state.hwnd);
            }
        }
    }

    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.state.hwnd)).as_bool() }
    }

    /// Muestra la ventana tras el primer dibujo y ejecuta el bucle de mensajes Win32.
    /// Devuelve el código de salida de `WM_QUIT`.
    pub fn run<F>(&mut self, mut handler: F) -> i32
    where
        F: FnMut(&mut Overlay, Event),
    {
        self.state.push(Event::Paint);
        loop {
            while let Some(event) = self.state.take() {
                if !self.alive() {
                    break;
                }
                handler(self, event);
            }

            // Si el manejador cerró la ventana, sale el WM_QUIT que dejó WM_DESTROY.
            let mut msg = MSG::default();
            let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if result.0 == 0 {
                return msg.wParam.0 as i32;
            }
            if result.0 == -1 {
                return 1;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if self.alive() {
            self.unregister_drop();
            self.unregister_all_hotkeys();
            unsafe {
                let _ = DestroyWindow(self.state.hwnd);
            }
        }
        self.drop_target = None;
        foreground::stop();
        if self.ole_initialized {
            self.ole_initialized = false;
            unsafe {
                OleUninitialize();
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let state = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowState;
    if state.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &*state };
    if msg == WM_APP_FOREGROUND {
        state.push(Event::ForegroundChanged);
        return LRESULT(0);
    }
    if msg == WM_APP_TOPMOST {
        state.push(Event::TopmostShown);
        return LRESULT(0);
    }
    if msg == WM_APP_PANEL {
        state.push(Event::Panel);
        return LRESULT(0);
    }
    if msg == WM_APP_TASKS {
        state.push(Event::Tasks);
        return LRESULT(0);
    }
    if msg == WM_SETTINGCHANGE {
        state.push(Event::ThemeChanged);
        return LRESULT(0);
    }
    if msg == WM_APP_TRAY {
        if tray::opens_menu(lparam.0 as u32) {
            state.push(Event::TrayMenu);
        }
        return LRESULT(0);
    }
    let taskbar_created = tray::taskbar_created_message();
    if taskbar_created != 0 && msg == taskbar_created {
        state.push(Event::TaskbarCreated);
        return LRESULT(0);
    }
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Con composición no hay fondo GDI que borrar; evita parpadeos.
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            state.push(Event::Paint);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let scale = state.scale.get().max(0.01);
            let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32 / scale;
            let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / scale;
            state.push(Event::Click { x, y });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let scale = state.scale.get().max(0.01);
            let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32 / scale;
            let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / scale;
            state.push(Event::MouseUp { x, y });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            state.push(Event::CaptureLost);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            state.push(Event::ContextMenu);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let scale = state.scale.get().max(0.01);
            let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32 / scale;
            let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / scale;
            state.push(Event::MouseMove { x, y });
            // Necesario para recibir WM_MOUSELEAVE al salir el puntero.
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: HOVER_DEFAULT,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.push(Event::MouseLeave);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            state.push(Event::Wheel { delta });
            LRESULT(0)
        }
        // Raw input del ratón (RIDEV_INPUTSINK): detecta clics fuera de la isla aunque el
        // destino sea una ventana elevada, donde GetAsyncKeyState devuelve 0 por UIPI.
        WM_INPUT => {
            if let Some(raw) = read_raw_input(lparam) {
                let mouse = unsafe { raw.data.mouse };
                if raw.header.dwType == RIM_TYPEMOUSE.0
                    && (unsafe { mouse.Anonymous.ulButtons } & RI_MOUSE_LEFT_BUTTON_DOWN) != 0
                {
                    state.push(Event::GlobalLeftDown);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CHAR => {
            if let Some(ch) = char_from_wparam(wparam.0 as u32) {
                state.push(Event::Char(ch));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u32;
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            state.push(Event::Key { vk, ctrl, shift });
            LRESULT(0)
        }
        // Evita el menú de sistema y los caracteres de Alt+...
        WM_SYSKEYDOWN | WM_SYSCHAR | WM_SYSKEYUP => LRESULT(0),
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            state.push(Event::FocusLost);
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            state.push(Event::FocusLost);
            LRESULT(0)
        }
        WM_TIMER => {
            state.push(Event::Timer(wparam.0));
            LRESULT(0)
        }
        WM_HOTKEY => {
            state.push(Event::GlobalHotkey {
                id: wparam.0 as i32,
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if dpi > 0 {
                state.scale.set(dpi as f32 / 96.0);
            }
            state.push(Event::DpiChanged);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Lee el `RAWINPUT` que acompaña a un `WM_INPUT`; `None` si falla o no cabe.
fn read_raw_input(lparam: LPARAM) -> Option<RAWINPUT> {
    unsafe {
        let handle = HRAWINPUT(lparam.0 as *mut core::ffi::c_void);
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let mut size = 0u32;
        if GetRawInputData(handle, RID_INPUT, None, &mut size, header) == u32::MAX
            || (size as usize) < size_of::<RAWINPUT>()
        {
            return None;
        }
        // Buffer alineado a 8 bytes para poder leerse como `RAWINPUT`.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let ptr = buffer.as_mut_ptr().cast::<core::ffi::c_void>();
        if GetRawInputData(handle, RID_INPUT, Some(ptr), &mut size, header) == u32::MAX {
            return None;
        }
        Some(*ptr.cast::<RAWINPUT>())
    }
}

#[cfg(test)]
#[path = "../tests/unit/overlay_tests.rs"]
mod tests;
