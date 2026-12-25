//! Ventana overlay propia: sin borde, topmost, tool window y no activable.
//!
//! El estado de la ventana vive en `GWLP_USERDATA`; el WNDPROC solo encola
//! eventos y el bucle de mensajes los entrega al manejador fuera del WNDPROC.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Arc;

use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionStretch, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, HWND_TOPMOST, IDC_ARROW, IsWindow,
    IsWindowVisible, KillTimer, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Interface, PCWSTR, Result, w};

use crate::foreground::{self, WM_APP_FOREGROUND};
use crate::gfx::{Device, Surface};
use crate::tray::{self, WM_APP_TRAY};

const CLASS_NAME: PCWSTR = w!("DUX.Overlay");
const WINDOW_TITLE: PCWSTR = w!("DUX");
/// Aviso de la ventana overlay: hay eventos pendientes en algún panel flotante.
pub const WM_APP_PANEL: u32 = WM_APP + 3;
/// Aviso desde hilos de trabajo: hay tareas que revisar.
pub const WM_APP_TASKS: u32 = WM_APP + 4;
/// Margen entre el borde superior del área de trabajo y la ventana, en DIPs.
const TOP_MARGIN: f32 = 8.0;

/// Sucesos que la ventana entrega al manejador de la app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Toca redibujar (primer fotograma, exposición, cambio de tamaño...).
    Paint,
    /// Clic izquierdo dentro de la ventana, en DIPs relativos a su esquina.
    Click { x: f32, y: f32 },
    /// Venció un temporizador creado con `Overlay::set_timer`.
    Timer(usize),
    /// Se pulsó Escape con el foco en la ventana.
    Escape,
    /// Cambió el DPI del monitor; hay que redimensionar y redibujar.
    DpiChanged,
    /// Cambió la ventana en primer plano o se movió; hay que reevaluar la presencia.
    ForegroundChanged,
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
}

/// Despierta la ventana overlay desde cualquier hilo.
#[derive(Clone, Copy, Debug)]
pub struct Waker(isize);

// El identificador de ventana solo se usa con PostMessageW, segura entre hilos.
unsafe impl Send for Waker {}

impl Waker {
    /// Pide al hilo de UI que revise las tareas (`Event::Tasks`).
    pub fn wake_tasks(&self) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.0 as *mut core::ffi::c_void)),
                WM_APP_TASKS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Datos que el WNDPROC necesita; se apunta aquí desde `GWLP_USERDATA`.
struct WindowState {
    hwnd: HWND,
    events: RefCell<VecDeque<Event>>,
    scale: Cell<f32>,
}

impl WindowState {
    fn push(&self, event: Event) {
        self.events.borrow_mut().push_back(event);
    }

    fn take(&self) -> Option<Event> {
        self.events.borrow_mut().pop_front()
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
    size_px: (u32, u32),
    size_dip: (f32, f32),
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
            let device = Arc::new(Device::new()?);
            let overlay = match Self::attach(hwnd, device) {
                Ok(overlay) => overlay,
                Err(error) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(error);
                }
            };
            foreground::start(hwnd);
            Ok(overlay)
        }
    }

    unsafe fn attach(hwnd: HWND, device: Arc<Device>) -> Result<Self> {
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
            let state = Box::new(WindowState {
                hwnd,
                events: RefCell::new(VecDeque::new()),
                scale: Cell::new(scale),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*state as *const WindowState as isize);

            Ok(Self {
                _target: target,
                _root: root,
                _visual: visual,
                _brush: brush,
                surface,
                device,
                state,
                size_px: (1, 1),
                size_dip: (0.0, 0.0),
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

    /// Ajusta ventana y superficie al tamaño lógico (DIPs) y recentra arriba del monitor principal.
    pub fn set_size(&mut self, width_dip: f32, height_dip: f32) -> Result<()> {
        let scale = self.scale();
        let width_px = (width_dip * scale).round().max(1.0) as u32;
        let height_px = (height_dip * scale).round().max(1.0) as u32;
        if (width_px, height_px) == self.size_px && (width_dip, height_dip) == self.size_dip {
            return Ok(());
        }
        // Superficie nueva en cada tamaño: es el patrón estable del compositor para redimensionar.
        let surface = self.device.create_surface(width_px, height_px)?;
        let brush = self
            .device
            .compositor()
            .CreateSurfaceBrushWithSurface(surface.raw())?;
        // La superficie se pinta en píxeles físicos desde la esquina superior izquierda.
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        self._visual.SetBrush(&brush)?;
        self._visual.SetSize(Vector2 {
            x: width_px as f32,
            y: height_px as f32,
        })?;
        self._brush = brush;
        self.surface = surface;
        self.place(width_px as i32, height_px as i32);
        self.size_px = (width_px, height_px);
        self.size_dip = (width_dip, height_dip);
        Ok(())
    }

    fn place(&self, width_px: i32, height_px: i32) {
        unsafe {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let (x, y) = if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let work = info.rcWork;
                let margin = (TOP_MARGIN * self.scale()).round() as i32;
                (
                    work.left + (work.right - work.left - width_px) / 2,
                    work.top + margin,
                )
            } else {
                (0, (TOP_MARGIN * self.scale()).round() as i32)
            };
            let _ = SetWindowPos(
                self.state.hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width_px,
                height_px,
                SWP_NOACTIVATE,
            );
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

    /// Muestra u oculta la ventana sin activarla ni robar el foco.
    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(
                self.state.hwnd,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.state.hwnd).as_bool() }
    }

    /// Cierra la ventana y termina el bucle de mensajes.
    pub fn close(&mut self) {
        if self.alive() {
            unsafe {
                let _ = DestroyWindow(self.state.hwnd);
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
            unsafe {
                let _ = DestroyWindow(self.state.hwnd);
            }
        }
        foreground::stop();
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
            let scale = state.scale.get();
            let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32 / scale;
            let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32 / scale;
            state.push(Event::Click { x, y });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            state.push(Event::ContextMenu);
            LRESULT(0)
        }
        WM_KEYDOWN if wparam.0 as u16 == VK_ESCAPE.0 => {
            state.push(Event::Escape);
            LRESULT(0)
        }
        WM_TIMER => {
            state.push(Event::Timer(wparam.0));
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
