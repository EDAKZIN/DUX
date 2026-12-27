//! Ventana Win32 normal de los paneles de DUX (Ajustes, Tools...).
//!
//! Tiene barra de título y borde nativos, aparece en la barra de tareas y dibuja su
//! contenido con Composition + Direct2D reutilizando el dispositivo de la app.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::Arc;

use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionStretch, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, IDC_ARROW, IsWindow, LoadCursorW, MINMAXINFO,
    PostMessageW, RegisterClassExW, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, WM_CHAR, WM_CLOSE, WM_DPICHANGED,
    WM_DROPFILES, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCCREATE, WM_PAINT, WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_OVERLAPPEDWINDOW,
};
use windows::core::{Interface, PCWSTR, Result, w};

use crate::appearance;
use crate::gfx::{Device, Surface};
use crate::icons;
use crate::overlay::{WM_APP_PANEL, note_panel_key_modifiers};

const CLASS_NAME: PCWSTR = w!("DUX.Panel");
/// Medidas mínimas del área cliente en DIPs.
const MIN_WIDTH_DIP: f32 = 620.0;
const MIN_HEIGHT_DIP: f32 = 420.0;

/// Sucesos que la ventana del panel entrega a la app.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelEvent {
    /// Toca redibujar (primer fotograma, exposición, cambio de tamaño...).
    Paint,
    /// Clic izquierdo en el cliente, en DIPs.
    Click { x: f32, y: f32 },
    /// Movimiento del ratón por el cliente, en DIPs.
    MouseMove { x: f32, y: f32 },
    /// Rueda del ratón; `delta` es el desplazamiento vertical con signo.
    Wheel { delta: i32 },
    /// Pulsación de teclado; `vk` es el código virtual Win32.
    Key { vk: u32, ctrl: bool, shift: bool },
    /// Carácter imprimible traducido por el bucle de mensajes.
    Char(char),
    /// Se pulsó Escape con el foco en la ventana.
    Escape,
    /// Cambió el DPI del monitor; hay que llamar a `sync_size` y redibujar.
    DpiChanged,
    /// Cambió la apariencia del sistema (tema claro/oscuro).
    ThemeChanged,
    /// El usuario pidió cerrar la ventana (X o Alt+F4); la app decide y llama a `close`.
    CloseRequested,
    /// El usuario soltó archivos sobre la ventana (solo si se activó
    /// [`Panel::accept_dropped_files`]); coordenadas del puntero en DIPs relativas al cliente.
    DropFiles { paths: Vec<String>, x: f32, y: f32 },
}

/// Datos que el WNDPROC necesita; se apunta aquí desde `GWLP_USERDATA`.
struct PanelState {
    notify: Cell<isize>,
    events: RefCell<VecDeque<PanelEvent>>,
    scale: Cell<f32>,
}

impl PanelState {
    fn push(&self, event: PanelEvent) {
        self.events.borrow_mut().push_back(event);
        let notify = self.notify.get();
        if notify != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(notify as *mut c_void)),
                    WM_APP_PANEL,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn take_all(&self) -> Vec<PanelEvent> {
        self.events.borrow_mut().drain(..).collect()
    }
}

/// Ventana flotante con cromo nativo y una superficie de composición propia.
pub struct Panel {
    // El orden de declaración fija el de liberación: primero lo visual, al final el dispositivo.
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    _visual: SpriteVisual,
    _brush: CompositionSurfaceBrush,
    surface: Surface,
    device: Arc<Device>,
    state: Box<PanelState>,
    hwnd: HWND,
    size_px: (u32, u32),
    size_dip: (f32, f32),
}

impl Panel {
    /// Crea y muestra una ventana con el tamaño cliente pedido en DIPs, centrada en el
    /// monitor primario. `notify` recibe `WM_APP_PANEL` cada vez que hay eventos nuevos.
    /// Debe llamarse en el hilo de UI.
    pub fn create(
        device: Arc<Device>,
        notify: HWND,
        title: &str,
        width_dip: f32,
        height_dip: f32,
    ) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let icon = icons::app_icon().unwrap_or_default();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS_NAME,
                ..Default::default()
            };
            // Un segundo registro de la misma clase falla con ERROR_CLASS_ALREADY_EXISTS; es inocuo.
            RegisterClassExW(&class);

            let dpi = GetDpiForSystem();
            let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let client_w = (width_dip * scale).round().max(1.0) as i32;
            let client_h = (height_dip * scale).round().max(1.0) as i32;
            let mut frame = RECT {
                left: 0,
                top: 0,
                right: client_w,
                bottom: client_h,
            };
            AdjustWindowRectEx(
                &mut frame,
                WS_OVERLAPPEDWINDOW,
                false,
                WS_EX_NOREDIRECTIONBITMAP,
            )?;
            let outer_w = frame.right - frame.left;
            let outer_h = frame.bottom - frame.top;
            let (x, y) = centered_in_primary_work(outer_w, outer_h);

            let wide_title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP,
                CLASS_NAME,
                PCWSTR(wide_title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                outer_w,
                outer_h,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let panel = match Self::attach(hwnd, device, notify, scale, width_dip, height_dip) {
                Ok(panel) => panel,
                Err(error) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(error);
                }
            };
            apply_dark_title(hwnd, !appearance::system_uses_light_theme());
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            panel.state.push(PanelEvent::Paint);
            Ok(panel)
        }
    }

    unsafe fn attach(
        hwnd: HWND,
        device: Arc<Device>,
        notify: HWND,
        scale: f32,
        width_dip: f32,
        height_dip: f32,
    ) -> Result<Self> {
        unsafe {
            let compositor = device.compositor();
            let interop: ICompositorDesktopInterop = compositor.cast()?;
            let target = interop.CreateDesktopWindowTarget(hwnd, false)?;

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
            visual.SetSize(Vector2 { x: 1.0, y: 1.0 })?;
            root.Children()?.InsertAtTop(&visual)?;

            let state = Box::new(PanelState {
                notify: Cell::new(notify.0 as isize),
                events: RefCell::new(VecDeque::new()),
                scale: Cell::new(scale),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*state as *const PanelState as isize);

            Ok(Self {
                _target: target,
                _root: root,
                _visual: visual,
                _brush: brush,
                surface,
                device,
                state,
                hwnd,
                size_px: (1, 1),
                size_dip: (width_dip, height_dip),
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Escala actual del monitor (1.0 = 96 DPI).
    pub fn scale(&self) -> f32 {
        self.state.scale.get()
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    /// Tamaño actual del área cliente en DIPs.
    pub fn size_dip(&self) -> (f32, f32) {
        self.size_dip
    }

    /// Ajusta la superficie de composición al tamaño actual del área cliente.
    /// Debe llamarse tras `Paint` o `DpiChanged`.
    pub fn sync_size(&mut self) -> Result<()> {
        let hwnd = self.hwnd;
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect)? };
        let width_px = (rect.right - rect.left).max(1) as u32;
        let height_px = (rect.bottom - rect.top).max(1) as u32;
        let scale = self.scale().max(0.01);
        self.size_dip = (width_px as f32 / scale, height_px as f32 / scale);
        if (width_px, height_px) == self.size_px {
            return Ok(());
        }
        let surface = self.device.create_surface(width_px, height_px)?;
        let compositor = self.device.compositor();
        let brush = compositor.CreateSurfaceBrushWithSurface(surface.raw())?;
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
        self.size_px = (width_px, height_px);
        Ok(())
    }

    /// Devuelve y vacía los eventos acumulados desde la última llamada.
    pub fn drain_events(&self) -> Vec<PanelEvent> {
        self.state.take_all()
    }

    pub fn set_title(&self, title: &str) {
        let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr()));
        }
    }

    /// Trae la ventana al frente y le da el foco de teclado.
    pub fn focus(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
    }

    /// Cierra la ventana (equivalente a pulsar la X).
    pub fn close(&self) {
        if self.alive() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() }
    }

    /// Pone la barra de título en modo oscuro o claro.
    pub fn set_dark_title(&self, dark: bool) {
        apply_dark_title(self.hwnd, dark);
    }

    /// Acepta archivos soltados desde el Explorador (`WM_DROPFILES`); cada suelta llega
    /// como [`PanelEvent::DropFiles`]. Las ventanas de Ajustes no lo activan.
    pub fn accept_dropped_files(&self) {
        unsafe {
            DragAcceptFiles(self.hwnd, true);
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        if self.alive() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn centered_in_primary_work(width: i32, height: i32) -> (i32, i32) {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let work = info.rcWork;
            (
                work.left + (work.right - work.left - width) / 2,
                work.top + (work.bottom - work.top - height) / 2,
            )
        } else {
            (0, 0)
        }
    }
}

fn apply_dark_title(hwnd: HWND, dark: bool) {
    let value: i32 = i32::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const i32 as *const c_void,
            size_of::<i32>() as u32,
        );
    }
}

/// Posición del ratón en DIPs a partir de `lparam`.
fn client_point(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    pixel_point(x, y, scale)
}

/// Convierte píxeles de cliente en DIPs.
fn pixel_point(x: i32, y: i32, scale: f32) -> (f32, f32) {
    let scale = scale.max(0.01);
    (x as f32 / scale, y as f32 / scale)
}

/// Rutas de un `HDROP` (lista UTF-16 terminada en doble nulo).
unsafe fn hdrop_paths(hdrop: HDROP) -> Vec<String> {
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
    let mut paths = Vec::with_capacity(count as usize);
    for index in 0..count {
        let len = unsafe { DragQueryFileW(hdrop, index, None) };
        if len == 0 {
            continue;
        }
        let mut buffer = vec![0u16; len as usize + 1];
        let written = unsafe { DragQueryFileW(hdrop, index, Some(&mut buffer)) };
        if written > 0 {
            buffer.truncate(written as usize);
            paths.push(String::from_utf16_lossy(&buffer));
        }
    }
    paths
}

/// `true` si la tecla virtual es por sí sola un modificador (Ctrl, Alt, Mayús o Win).
fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// Intercambia el estado de `Panel` con el `GWLP_USERDATA` de la ventana.
fn panel_state(hwnd: HWND) -> *const PanelState {
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PanelState }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = panel_state(hwnd);
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &*ptr;
        match msg {
            // Con composición no hay fondo GDI que borrar; evita parpadeos.
            WM_ERASEBKGND => LRESULT(1),
            WM_GETMINMAXINFO => {
                let result = DefWindowProcW(hwnd, msg, wparam, lparam);
                if lparam.0 != 0 {
                    let scale = state.scale.get().max(0.01);
                    let mut frame = RECT {
                        left: 0,
                        top: 0,
                        right: (MIN_WIDTH_DIP * scale).round() as i32,
                        bottom: (MIN_HEIGHT_DIP * scale).round() as i32,
                    };
                    if AdjustWindowRectEx(
                        &mut frame,
                        WS_OVERLAPPEDWINDOW,
                        false,
                        WS_EX_NOREDIRECTIONBITMAP,
                    )
                    .is_ok()
                    {
                        let info = lparam.0 as *mut MINMAXINFO;
                        (*info).ptMinTrackSize = POINT {
                            x: frame.right - frame.left,
                            y: frame.bottom - frame.top,
                        };
                    }
                }
                result
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                state.push(PanelEvent::Paint);
                LRESULT(0)
            }
            WM_SIZE => {
                state.push(PanelEvent::Paint);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = client_point(lparam, state.scale.get());
                state.push(PanelEvent::Click { x, y });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = client_point(lparam, state.scale.get());
                state.push(PanelEvent::MouseMove { x, y });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                state.push(PanelEvent::Wheel { delta });
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = (wparam.0 & 0xFFFF) as u32;
                // Alt pulsado sin más abre el menú del sistema: no se entrega como tecla.
                if msg == WM_SYSKEYDOWN && is_modifier_vk(vk) {
                    return LRESULT(0);
                }
                if vk == VK_ESCAPE.0 as u32 {
                    state.push(PanelEvent::Escape);
                } else {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                    let win =
                        GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0;
                    note_panel_key_modifiers(ctrl, alt, shift, win);
                    state.push(PanelEvent::Key { vk, ctrl, shift });
                }
                LRESULT(0)
            }
            WM_CHAR => {
                let code = wparam.0 as u32;
                if code >= 0x20
                    && code != 0x7F
                    && let Some(ch) = char::from_u32(code)
                {
                    state.push(PanelEvent::Char(ch));
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if dpi > 0 {
                    state.scale.set(dpi as f32 / 96.0);
                }
                let suggested = lparam.0 as *const RECT;
                if !suggested.is_null() {
                    let rect = *suggested;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                state.push(PanelEvent::DpiChanged);
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                apply_dark_title(hwnd, !appearance::system_uses_light_theme());
                state.push(PanelEvent::ThemeChanged);
                LRESULT(0)
            }
            // La app decide si cierra; aquí solo se avisa.
            WM_CLOSE => {
                state.push(PanelEvent::CloseRequested);
                LRESULT(0)
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut c_void);
                let paths = hdrop_paths(hdrop);
                let mut point = POINT::default();
                let _ = DragQueryPoint(hdrop, &mut point);
                DragFinish(hdrop);
                if !paths.is_empty() {
                    let (x, y) = pixel_point(point.x, point.y, state.scale.get());
                    state.push(PanelEvent::DropFiles { paths, x, y });
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
