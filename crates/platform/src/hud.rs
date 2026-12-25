//! Ventana auxiliar para el HUD de rendimiento: topmost, no activable y
//! click-through. No engancha hooks de primer plano ni recibe eventos.
//!
//! La app redimensiona la superficie con `sync_size`, la coloca con
//! `set_anchor` y dibuja directamente sobre `surface()`.

use std::sync::Arc;

use windows::Foundation::Numerics::Vector2;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionStretch, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST,
    IDC_ARROW, IsWindow, IsWindowVisible, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, RegisterClassExW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetLayeredWindowAttributes, SetWindowPos,
    ShowWindow, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Interface, PCWSTR, Result, w};

use crate::gfx::{Device, Surface};

const CLASS_NAME: PCWSTR = w!("DUX.Hud");
const WINDOW_TITLE: PCWSTR = w!("DUX.Hud");
/// Márgenes de cada anclaje respecto al borde del monitor, en DIPs.
/// Arriba-centro deja el HUD (34 DIP de alto) justo debajo de la pill compacta de la isla
/// (y≈8..32), a 44 DIP del borde superior.
const TOP_CENTER_MARGIN: f32 = 44.0;
const TOP_RIGHT_MARGIN: f32 = 16.0;
const BOTTOM_MARGIN: f32 = 24.0;

/// Esquina del monitor primario donde se ancla el HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Centrado arriba, sobre el borde superior del monitor.
    TopCenter,
    /// Arriba a la derecha.
    TopRight,
    /// Abajo a la derecha.
    BottomRight,
    /// Abajo a la izquierda.
    BottomLeft,
}

/// Ventana auxiliar de solo pintado: se muestra por encima de todo sin robar
/// foco y deja pasar los clics.
pub struct Hud {
    // El orden de declaración fija el de liberación: primero lo visual, al final el dispositivo.
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    _visual: SpriteVisual,
    _brush: CompositionSurfaceBrush,
    surface: Surface,
    device: Arc<Device>,
    hwnd: HWND,
    size_px: (u32, u32),
}

impl Hud {
    /// Crea la ventana (oculta) con su superficie y la ancla por defecto arriba a la derecha.
    /// Debe llamarse en el hilo de UI.
    pub fn create(device: Arc<Device>, width_dip: f32, height_dip: f32) -> Result<Self> {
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
                WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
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
            // Alfa completa: la capa solo existe para que WS_EX_TRANSPARENT deje pasar los clics.
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let scale = dpi_scale(hwnd);
            let width_px = (width_dip * scale).round().max(1.0) as u32;
            let height_px = (height_dip * scale).round().max(1.0) as u32;
            let hud = match Self::attach(hwnd, device, width_px, height_px) {
                Ok(hud) => hud,
                Err(error) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(error);
                }
            };
            hud.set_anchor(Anchor::TopRight, width_dip, height_dip);
            Ok(hud)
        }
    }

    unsafe fn attach(
        hwnd: HWND,
        device: Arc<Device>,
        width_px: u32,
        height_px: u32,
    ) -> Result<Self> {
        unsafe {
            let compositor = device.compositor();
            let interop: ICompositorDesktopInterop = compositor.cast()?;
            let target = interop.CreateDesktopWindowTarget(hwnd, true)?;

            let root = compositor.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
            target.SetRoot(&root)?;

            let surface = device.create_surface(width_px, height_px)?;
            let brush = compositor.CreateSurfaceBrushWithSurface(surface.raw())?;
            // La superficie se pinta en píxeles físicos desde la esquina superior izquierda.
            brush.SetStretch(CompositionStretch::None)?;
            brush.SetHorizontalAlignmentRatio(0.0)?;
            brush.SetVerticalAlignmentRatio(0.0)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            visual.SetSize(Vector2 {
                x: width_px as f32,
                y: height_px as f32,
            })?;
            root.Children()?.InsertAtTop(&visual)?;

            Ok(Self {
                _target: target,
                _root: root,
                _visual: visual,
                _brush: brush,
                surface,
                device,
                hwnd,
                size_px: (width_px, height_px),
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Escala actual del monitor (1.0 = 96 DPI).
    pub fn scale(&self) -> f32 {
        dpi_scale(self.hwnd)
    }

    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    /// Ajusta la superficie de composición al tamaño lógico pedido.
    pub fn sync_size(&mut self, width_dip: f32, height_dip: f32) -> Result<()> {
        let scale = self.scale();
        let width_px = (width_dip * scale).round().max(1.0) as u32;
        let height_px = (height_dip * scale).round().max(1.0) as u32;
        if (width_px, height_px) == self.size_px {
            return Ok(());
        }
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
        self.size_px = (width_px, height_px);
        Ok(())
    }

    /// Coloca la ventana con el tamaño pedido en el anclaje indicado del monitor primario.
    /// Debe llamarse tras `sync_size` si cambió el tamaño.
    pub fn set_anchor(&self, anchor: Anchor, width_dip: f32, height_dip: f32) {
        let scale = self.scale();
        let width = (width_dip * scale).round().max(1.0) as i32;
        let height = (height_dip * scale).round().max(1.0) as i32;
        let monitor = unsafe {
            let handle = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(handle, &mut info)
                .as_bool()
                .then_some(info.rcMonitor)
        };
        let (x, y) = match monitor {
            Some(monitor) => anchor_origin(anchor, monitor, width, height, scale),
            None => (0, 0),
        };
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE,
            );
        }
    }

    /// Muestra u oculta la ventana sin activarla ni robar el foco.
    pub fn show(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        if unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

/// Esquina superior izquierda de la ventana dentro de `monitor`, en píxeles físicos.
fn anchor_origin(anchor: Anchor, monitor: RECT, width: i32, height: i32, scale: f32) -> (i32, i32) {
    let dip = |value: f32| (value * scale).round() as i32;
    match anchor {
        Anchor::TopCenter => (
            monitor.left + (monitor.right - monitor.left - width) / 2,
            monitor.top + dip(TOP_CENTER_MARGIN),
        ),
        Anchor::TopRight => (
            monitor.right - width - dip(TOP_RIGHT_MARGIN),
            monitor.top + dip(TOP_RIGHT_MARGIN),
        ),
        Anchor::BottomRight => (
            monitor.right - width - dip(BOTTOM_MARGIN),
            monitor.bottom - height - dip(BOTTOM_MARGIN),
        ),
        Anchor::BottomLeft => (
            monitor.left + dip(BOTTOM_MARGIN),
            monitor.bottom - height - dip(BOTTOM_MARGIN),
        ),
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Con composición no hay fondo GDI que borrar; evita parpadeos.
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn cada_anclaje_respeta_su_margen_en_el_monitor() {
        assert_eq!(
            anchor_origin(Anchor::TopCenter, MONITOR, 300, 34, 1.0),
            (810, 44)
        );
        assert_eq!(
            anchor_origin(Anchor::TopRight, MONITOR, 300, 34, 1.0),
            (1604, 16)
        );
        assert_eq!(
            anchor_origin(Anchor::BottomRight, MONITOR, 300, 34, 1.0),
            (1596, 1022)
        );
        assert_eq!(
            anchor_origin(Anchor::BottomLeft, MONITOR, 300, 34, 1.0),
            (24, 1022)
        );
        assert_eq!(
            anchor_origin(Anchor::TopRight, MONITOR, 450, 51, 1.5),
            (1446, 24)
        );
    }
}
