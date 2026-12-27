//! Captura de pantalla con GDI y overlay congelado reutilizable para las herramientas de sistema.
//!
//! `FrozenScreen` captura el monitor bajo el cursor (`BitBlt` + `GetDIBits`) y `FrozenOverlay`
//! abre una ventana propia a pantalla completa en el hilo llamante (un worker del TaskManager),
//! con bucle de mensajes propio. No usa el overlay de DUX ni Direct2D.

#![allow(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::time::Duration;

use dux_contracts::tool::{ToolError, ToolRunContext};
use windows::Win32::Foundation::{
    COLORREF, ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_OVER, AlphaBlend, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint,
    BitBlt, CAPTUREBLT, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, Ellipse, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect,
    GetDC, GetDIBits, GetMonitorInfoW, GetStockObject, GetTextExtentPoint32W, HBITMAP, HBRUSH, HDC,
    HFONT, HGDIOBJ, HMONITOR, HOLLOW_BRUSH, InvalidateRect, LineTo, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, MoveToEx, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, Rectangle,
    ReleaseDC, RoundRect, SRCCOPY, SelectObject, SetBkMode, SetTextColor, StretchDIBits,
    TRANSPARENT, TextOutW, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, HICON, HWND_TOPMOST, IDC_CROSS, IsWindow,
    KillTimer, LoadCursorW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOW, SWP_SHOWWINDOW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_QUIT, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

const OVERLAY_CLASS: PCWSTR = w!("DuxToolsFrozenOverlay");
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 33;

/// Monitor capturado con sus píxeles congelados.
#[derive(Clone)]
pub struct FrozenScreen {
    /// Esquina superior izquierda del monitor en coordenadas de pantalla.
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: i32,
    pub height: i32,
    /// DPI efectivo del monitor (96 si Windows no lo informa).
    pub dpi: u32,
    /// Píxeles BGRA (orden B, G, R, X) de arriba abajo, `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl FrozenScreen {
    /// Captura el monitor sobre el que está el cursor.
    pub fn capture_under_cursor() -> Result<Self, ToolError> {
        unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor).map_err(|error| {
                ToolError::failed(format!("no se pudo leer la posición del cursor: {error}"))
            })?;
            let monitor: HMONITOR = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            if monitor.0.is_null() {
                return Err(ToolError::failed(
                    "no se encontró el monitor bajo el cursor",
                ));
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Err(ToolError::failed(
                    "no se pudo leer la información del monitor",
                ));
            }
            let dpi = monitor_dpi(monitor);
            let rect = info.rcMonitor;
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width <= 0 || height <= 0 {
                return Err(ToolError::failed("el monitor no tiene un tamaño válido"));
            }
            let pixels = capture_rect(rect.left, rect.top, width, height)?;
            Ok(Self {
                origin_x: rect.left,
                origin_y: rect.top,
                width,
                height,
                dpi,
                pixels,
            })
        }
    }

    /// Color RGB del píxel local indicado, si está dentro del monitor.
    pub fn pixel(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        let pixel = self.pixels.get(index..index + 4)?;
        Some([pixel[2], pixel[1], pixel[0]])
    }

    /// Color RGB del píxel local, sujeto a los bordes del monitor.
    pub fn pixel_clamped(&self, x: i32, y: i32) -> [u8; 3] {
        let x = x.clamp(0, (self.width - 1).max(0));
        let y = y.clamp(0, (self.height - 1).max(0));
        self.pixel(x, y).unwrap_or([0, 0, 0])
    }

    /// Posición actual del cursor relativa al monitor capturado (sujeta a sus bordes).
    pub fn cursor_local(&self) -> (i32, i32) {
        let mut point = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut point);
        }
        (
            (point.x - self.origin_x).clamp(0, (self.width - 1).max(0)),
            (point.y - self.origin_y).clamp(0, (self.height - 1).max(0)),
        )
    }

    /// Recorta un rectángulo local de la captura (sujeto al monitor) a una imagen RGB.
    pub fn crop_rgb(&self, x: i32, y: i32, width: i32, height: i32) -> image::RgbImage {
        let left = x.clamp(0, self.width);
        let top = y.clamp(0, self.height);
        let right = (x + width).clamp(0, self.width);
        let bottom = (y + height).clamp(0, self.height);
        let out_width = (right - left).max(0) as u32;
        let out_height = (bottom - top).max(0) as u32;
        let mut image = image::RgbImage::new(out_width, out_height);
        for (cx, cy, pixel) in image.enumerate_pixels_mut() {
            *pixel = image::Rgb(self.pixel_clamped(left + cx as i32, top + cy as i32));
        }
        image
    }
}

/// DPI efectivo del monitor; 96 si la consulta falla o el proceso no es DPI-aware.
unsafe fn monitor_dpi(monitor: HMONITOR) -> u32 {
    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x >= 96 {
        dpi_x
    } else {
        96
    }
}

/// Copia el rectángulo de pantalla indicado a un búfer BGRA top-down.
unsafe fn capture_rect(left: i32, top: i32, width: i32, height: i32) -> Result<Vec<u8>, ToolError> {
    let screen_dc = GetDC(None);
    if screen_dc.0.is_null() {
        return Err(ToolError::failed(
            "no se pudo obtener el contexto de pantalla",
        ));
    }
    let mem_dc = CreateCompatibleDC(Some(screen_dc));
    if mem_dc.0.is_null() {
        ReleaseDC(None, screen_dc);
        return Err(ToolError::failed("no se pudo crear el contexto de captura"));
    }
    let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
    if bitmap.0.is_null() {
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        return Err(ToolError::failed(
            "no se pudo crear el mapa de bits de captura",
        ));
    }
    let old = SelectObject(mem_dc, bitmap.into());
    let outcome = match BitBlt(
        mem_dc,
        0,
        0,
        width,
        height,
        Some(screen_dc),
        left,
        top,
        SRCCOPY | CAPTUREBLT,
    ) {
        Err(error) => Err(ToolError::failed(format!(
            "no se pudo capturar la pantalla: {error}"
        ))),
        Ok(()) => {
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // Alto negativo: filas de arriba abajo.
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let lines = GetDIBits(
                mem_dc,
                bitmap,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            if lines == 0 {
                Err(ToolError::failed(
                    "no se pudieron leer los píxeles de la pantalla",
                ))
            } else {
                // El canal X del DIB no es alfa; se rellena con 255 por si se usa como RGBA.
                for pixel in pixels.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
                Ok(pixels)
            }
        }
    };
    SelectObject(mem_dc, old);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(mem_dc);
    ReleaseDC(None, screen_dc);
    outcome
}

/// Eventos que el overlay envía al manejador de cada herramienta.
#[derive(Clone, Copy, Debug)]
pub enum OverlayEvent {
    /// Pintado: el manejador dibuja su interfaz sobre el contexto dado (ya contiene la captura).
    Paint {
        hdc: HDC,
    },
    MouseMove {
        x: i32,
        y: i32,
    },
    LeftDown {
        x: i32,
        y: i32,
    },
    LeftUp {
        x: i32,
        y: i32,
    },
    Key {
        vk: u32,
    },
    /// Timer de ~33 ms.
    Tick,
}

/// Qué debe hacer el overlay después de un evento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayAction {
    Continue,
    /// Cierra el overlay conservando el resultado que el manejador haya guardado.
    Finish,
    /// Cierra el overlay como cancelado (`ToolError::Cancelled`).
    Cancel,
}

/// Cómo terminó el overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayEnd {
    Finished,
    Cancelled,
}

/// Datos que recibe el manejador en cada evento.
pub struct OverlayCtx<'a> {
    pub hwnd: HWND,
    pub screen: &'a FrozenScreen,
}

type OverlayHandler = Box<dyn FnMut(&OverlayCtx<'_>, OverlayEvent) -> OverlayAction>;

/// Ventana a pantalla completa con la captura congelada del monitor y bucle de mensajes propio.
pub struct FrozenOverlay;

impl FrozenOverlay {
    /// Captura ya hecha por el llamador: `screen` debe seguir viva al volver.
    /// Si el token de cancelación se activa, el bucle cierra la ventana y devuelve `Cancelled`.
    pub fn run<F>(
        screen: &Rc<FrozenScreen>,
        ctx: &dyn ToolRunContext,
        handler: F,
    ) -> Result<OverlayEnd, ToolError>
    where
        F: FnMut(&OverlayCtx<'_>, OverlayEvent) -> OverlayAction + 'static,
    {
        unsafe { run_overlay(screen, ctx, Box::new(handler)) }
    }
}

struct WinState {
    screen: Rc<FrozenScreen>,
    bmi: BITMAPINFO,
    handler: OverlayHandler,
    back_dc: HDC,
    back_bitmap: HBITMAP,
    back_old: HGDIOBJ,
    finished: bool,
    cancelled: bool,
}

impl WinState {
    fn apply(&mut self, action: OverlayAction) -> bool {
        match action {
            OverlayAction::Continue => false,
            OverlayAction::Finish => {
                self.finished = true;
                true
            }
            OverlayAction::Cancel => {
                self.finished = true;
                self.cancelled = true;
                true
            }
        }
    }

    /// Pasa un evento al manejador; devuelve `true` si el overlay debe terminar.
    fn dispatch(&mut self, hwnd: HWND, event: OverlayEvent) -> bool {
        let action = {
            let ctx = OverlayCtx {
                hwnd,
                screen: &self.screen,
            };
            (self.handler)(&ctx, event)
        };
        self.apply(action)
    }

    /// Pinta la captura congelada y deja que el manejador dibuje encima en el búfer trasero.
    unsafe fn paint(&mut self, hwnd: HWND, window_dc: HDC) {
        let screen = Rc::clone(&self.screen);
        StretchDIBits(
            self.back_dc,
            0,
            0,
            screen.width,
            screen.height,
            0,
            0,
            screen.width,
            screen.height,
            Some(screen.pixels.as_ptr().cast::<c_void>()),
            &self.bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        let action = {
            let ctx = OverlayCtx {
                hwnd,
                screen: &screen,
            };
            (self.handler)(&ctx, OverlayEvent::Paint { hdc: self.back_dc })
        };
        self.apply(action);
        let _ = BitBlt(
            window_dc,
            0,
            0,
            screen.width,
            screen.height,
            Some(self.back_dc),
            0,
            0,
            SRCCOPY,
        );
    }
}

impl Drop for WinState {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.back_dc, self.back_old);
            let _ = DeleteObject(self.back_bitmap.into());
            let _ = DeleteDC(self.back_dc);
        }
    }
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let value = lparam.0 as u32;
    (
        i16::from_le_bytes([(value & 0xFF) as u8, ((value >> 8) & 0xFF) as u8]) as i32,
        i16::from_le_bytes([((value >> 16) & 0xFF) as u8, ((value >> 24) & 0xFF) as u8]) as i32,
    )
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WinState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;
    match msg {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            state.paint(hwnd, hdc);
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(lparam);
            if !state.dispatch(hwnd, OverlayEvent::MouseMove { x, y }) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            let (x, y) = lparam_xy(lparam);
            if !state.dispatch(hwnd, OverlayEvent::LeftDown { x, y }) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let (x, y) = lparam_xy(lparam);
            if !state.dispatch(hwnd, OverlayEvent::LeftUp { x, y }) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            if !state.dispatch(hwnd, OverlayEvent::Key { vk }) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if !state.dispatch(hwnd, OverlayEvent::Tick) {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            state.cancelled = true;
            state.finished = true;
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn run_overlay(
    screen: &Rc<FrozenScreen>,
    ctx: &dyn ToolRunContext,
    handler: OverlayHandler,
) -> Result<OverlayEnd, ToolError> {
    if ctx.is_cancelled() {
        return Ok(OverlayEnd::Cancelled);
    }
    let module = GetModuleHandleW(None).map_err(|error| {
        ToolError::failed(format!(
            "no se pudo obtener el módulo de la aplicación: {error}"
        ))
    })?;
    let instance: HINSTANCE = module.into();
    let class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(overlay_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: HICON::default(),
        hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
        hbrBackground: HBRUSH::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: OVERLAY_CLASS,
    };
    if RegisterClassW(&class) == 0 {
        let error = GetLastError();
        if error != ERROR_CLASS_ALREADY_EXISTS {
            return Err(ToolError::failed(format!(
                "no se pudo registrar la ventana interactiva: {error:?}"
            )));
        }
    }
    let (width, height) = (screen.width, screen.height);
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        OVERLAY_CLASS,
        w!("DUX"),
        WS_POPUP,
        screen.origin_x,
        screen.origin_y,
        width,
        height,
        None,
        None,
        Some(instance),
        None,
    )
    .map_err(|error| {
        ToolError::failed(format!(
            "no se pudo abrir la ventana interactiva (se necesita una sesión de escritorio visible): {error}"
        ))
    })?;

    // Búfer trasero para pintar sin parpadeo.
    let window_dc = GetDC(Some(hwnd));
    if window_dc.0.is_null() {
        let _ = DestroyWindow(hwnd);
        return Err(ToolError::failed(
            "no se pudo obtener el contexto de dibujo de la ventana interactiva",
        ));
    }
    let back_dc = CreateCompatibleDC(Some(window_dc));
    let back_bitmap = if back_dc.0.is_null() {
        HBITMAP::default()
    } else {
        CreateCompatibleBitmap(window_dc, width, height)
    };
    ReleaseDC(Some(hwnd), window_dc);
    if back_dc.0.is_null() || back_bitmap.0.is_null() {
        if !back_dc.0.is_null() {
            let _ = DeleteDC(back_dc);
        }
        let _ = DestroyWindow(hwnd);
        return Err(ToolError::failed(
            "no se pudo preparar el búfer de dibujo de la ventana interactiva",
        ));
    }
    let back_old = SelectObject(back_dc, back_bitmap.into());
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let state_ptr = Box::into_raw(Box::new(WinState {
        screen: Rc::clone(screen),
        bmi,
        handler,
        back_dc,
        back_bitmap,
        back_old,
        finished: false,
        cancelled: false,
    }));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetWindowPos(
        hwnd,
        Some(HWND_TOPMOST),
        screen.origin_x,
        screen.origin_y,
        width,
        height,
        SWP_SHOWWINDOW,
    );
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(Some(hwnd));
    let _ = UpdateWindow(hwnd);
    let _ = SetTimer(Some(hwnd), TIMER_ID, TIMER_MS, None);

    let mut cancelled_by_token = false;
    'pump: loop {
        if ctx.is_cancelled() {
            cancelled_by_token = true;
            break;
        }
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            // Un WM_QUIT ajeno también cierra el overlay en vez de dejarlo colgado.
            if message.message == WM_QUIT {
                cancelled_by_token = true;
                break 'pump;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if (*state_ptr).finished {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let _ = KillTimer(Some(hwnd), TIMER_ID);
    // Se anula el estado de ventana antes de destruirla para que ningún mensaje tardío lo use.
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    if IsWindow(Some(hwnd)).as_bool() {
        let _ = DestroyWindow(hwnd);
    }
    let mut message = MSG::default();
    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
        if message.message == WM_QUIT {
            continue;
        }
        let _ = TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    let state = Box::from_raw(state_ptr);
    Ok(if cancelled_by_token || state.cancelled {
        OverlayEnd::Cancelled
    } else {
        OverlayEnd::Finished
    })
}

// ---------------------------------------------------------------------------
// Ayudas de dibujo GDI y de colocación
// ---------------------------------------------------------------------------

/// COLORREF de Windows a partir de un color RGB.
pub fn colorref(rgb: [u8; 3]) -> COLORREF {
    COLORREF(u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16))
}

/// Color RGB a texto `#RRGGBB` en mayúsculas.
pub fn rgb_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

unsafe fn ui_font(px: i32, bold: bool) -> HFONT {
    CreateFontW(
        -px.max(8),
        0,
        0,
        0,
        if bold {
            FW_SEMIBOLD.0 as i32
        } else {
            FW_NORMAL.0 as i32
        },
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        u32::from(DEFAULT_PITCH.0),
        w!("Segoe UI"),
    )
}

/// Ancho y alto en píxeles que ocupa un texto con la fuente de interfaz.
pub fn text_size(hdc: HDC, text: &str, px: i32, bold: bool) -> (i32, i32) {
    unsafe {
        let font = ui_font(px, bold);
        let old = SelectObject(hdc, font.into());
        let chars = wide(text);
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(hdc, &chars, &mut size);
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
        (size.cx, size.cy)
    }
}

/// Dibuja una línea de texto con la fuente de interfaz.
pub fn draw_text(hdc: HDC, x: i32, y: i32, text: &str, rgb: [u8; 3], px: i32, bold: bool) {
    unsafe {
        let font = ui_font(px, bold);
        let old = SelectObject(hdc, font.into());
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = SetTextColor(hdc, colorref(rgb));
        let chars = wide(text);
        let _ = TextOutW(hdc, x, y, &chars);
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
    }
}

/// Rellena un rectángulo opaco (coordenadas derecha e inferior exclusivas).
pub fn fill_rect(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32, rgb: [u8; 3]) {
    unsafe {
        let brush = CreateSolidBrush(colorref(rgb));
        let rect = RECT {
            left,
            top,
            right,
            bottom,
        };
        let _ = FillRect(hdc, &rect, brush);
        let _ = DeleteObject(brush.into());
    }
}

/// Dibuja un segmento con el color y grosor indicados.
pub fn draw_line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, rgb: [u8; 3], width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), colorref(rgb));
        let old = SelectObject(hdc, pen.into());
        let _ = MoveToEx(hdc, x1, y1, None);
        let _ = LineTo(hdc, x2, y2);
        SelectObject(hdc, old);
        let _ = DeleteObject(pen.into());
    }
}

/// Dibuja el contorno de un rectángulo (sin relleno) con el color y grosor indicados.
pub fn draw_rect(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32, rgb: [u8; 3], width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), colorref(rgb));
        let old_pen = SelectObject(hdc, pen.into());
        let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
        let _ = Rectangle(hdc, left, top, right, bottom);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(pen.into());
    }
}

/// Contorno de alto contraste: trazo oscuro ancho y trazo claro fino encima.
pub fn draw_contrast_rect(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32) {
    draw_rect(hdc, left, top, right, bottom, [0, 0, 0], 3);
    draw_rect(hdc, left, top, right, bottom, [255, 255, 255], 1);
}

/// Línea de alto contraste (oscura ancha con clara fina encima).
pub fn draw_contrast_line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32) {
    draw_line(hdc, x1, y1, x2, y2, [0, 0, 0], 3);
    draw_line(hdc, x1, y1, x2, y2, [255, 255, 255], 1);
}

// ---------------------------------------------------------------------------
// Paleta e interfaz compartida de los overlays
// ---------------------------------------------------------------------------

/// Rectángulo en píxeles locales del monitor: izquierda, arriba, derecha y abajo (exclusivos).
pub type OverlayRect = (i32, i32, i32, i32);

/// Azul de acento para marcos, asas y puntos de medida.
pub const OVERLAY_ACCENT: [u8; 3] = [64, 156, 255];
const PANEL_BG: [u8; 3] = [20, 22, 28];
const PANEL_BORDER: [u8; 3] = [96, 104, 122];
const PANEL_HIGHLIGHT: [u8; 3] = [58, 63, 76];
const PANEL_TEXT: [u8; 3] = [248, 250, 252];
const PANEL_MUTED: [u8; 3] = [198, 205, 216];
const PANEL_SHADOW: [u8; 3] = [0, 0, 0];
const CONTRAST_LIGHT: [u8; 3] = [255, 255, 255];
const CONTRAST_DARK: [u8; 3] = [0, 0, 0];

/// Factor de escala de la interfaz del overlay según el DPI efectivo (1.0 a 96 DPI, máximo 3.0).
pub fn ui_scale(dpi: u32) -> f32 {
    if dpi < 96 {
        1.0
    } else {
        (f64::from(dpi) / 96.0).clamp(1.0, 3.0) as f32
    }
}

/// Escala una medida en píxeles lógicos de 96 DPI a píxeles físicos (0 se conserva).
pub fn scaled(px: i32, scale: f32) -> i32 {
    if px == 0 {
        0
    } else {
        ((px as f32) * scale.max(0.5)).round().max(1.0) as i32
    }
}

/// Rectángulo normalizado a partir de dos puntos opuestos.
pub fn rect_from_points(a: (i32, i32), b: (i32, i32)) -> OverlayRect {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

/// Indica si dos rectángulos comparten al menos un píxel (tocarse en el borde no cuenta).
pub fn overlaps(a: OverlayRect, b: OverlayRect) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

// ---------------------------------------------------------------------------
// Colocación (geometría pura, comprobable sin escritorio)
// ---------------------------------------------------------------------------

/// Coloca una caja de tamaño `size` junto al cursor `cursor`, sin salirse de `screen`.
/// Prefiere la derecha y debajo; si no cabe, cambia a la izquierda o arriba.
pub fn place_near(
    cursor: (i32, i32),
    size: (i32, i32),
    screen: (i32, i32),
    margin: i32,
    offset: i32,
) -> (i32, i32) {
    let (x, y) = cursor;
    let (w, h) = size;
    let (screen_w, screen_h) = screen;
    let mut left = x + offset;
    if left + w > screen_w - margin {
        left = x - offset - w;
    }
    let max_left = (screen_w - w - margin).max(margin);
    let left = left.clamp(margin, max_left);

    let mut top = y + offset;
    if top + h > screen_h - margin {
        top = y - offset - h;
    }
    let max_top = (screen_h - h - margin).max(margin);
    let top = top.clamp(margin, max_top);
    (left, top)
}

/// Posición de una caja centrada horizontalmente arriba del todo (píldora de instrucciones).
pub fn place_top_center(screen: (i32, i32), size: (i32, i32), margin: i32) -> (i32, i32) {
    let (screen_w, screen_h) = screen;
    let (w, h) = size;
    let max_left = (screen_w - w - margin).max(margin);
    let max_top = (screen_h - h - margin).max(margin);
    let x = ((screen_w - w) / 2).min(max_left).max(margin);
    let y = margin.min(max_top);
    (x, y)
}

/// Elige la primera posición de `candidates` que quepa entera dentro de la pantalla (respetando
/// `margin`) y no se solape con ninguno de los rectángulos de `avoid`. Si ninguna cumple ambas
/// cosas, prefiere la primera que quepa dentro de pantalla; si ninguna cabe, sujeta la primera
/// a los márgenes.
pub fn choose_position(
    candidates: &[(i32, i32)],
    size: (i32, i32),
    screen: (i32, i32),
    margin: i32,
    avoid: &[OverlayRect],
) -> (i32, i32) {
    let (w, h) = size;
    let (screen_w, screen_h) = screen;
    let max_left = (screen_w - w - margin).max(margin);
    let max_top = (screen_h - h - margin).max(margin);
    let inside = |pos: (i32, i32)| {
        pos.0 >= margin
            && pos.1 >= margin
            && pos.0 + w <= screen_w - margin
            && pos.1 + h <= screen_h - margin
    };
    let free = |pos: (i32, i32)| {
        let box_rect = (pos.0, pos.1, pos.0 + w, pos.1 + h);
        avoid.iter().all(|other| !overlaps(box_rect, *other))
    };
    if let Some(found) = candidates
        .iter()
        .copied()
        .find(|pos| inside(*pos) && free(*pos))
    {
        return found;
    }
    if let Some(found) = candidates.iter().copied().find(|pos| inside(*pos)) {
        return found;
    }
    match candidates.first() {
        Some(first) => (
            first.0.min(max_left).max(margin),
            first.1.min(max_top).max(margin),
        ),
        None => (margin, margin),
    }
}

/// Coloca una caja junto a uno de los lados de `rect` (derecha, izquierda, abajo o arriba),
/// sin pisarlo y sin salirse de la pantalla. Si el rectángulo ocupa casi todo, la sujeta dentro.
pub fn place_beside_rect(
    rect: OverlayRect,
    size: (i32, i32),
    screen: (i32, i32),
    margin: i32,
    gap: i32,
) -> (i32, i32) {
    let (left, top, right, bottom) = rect;
    let (w, h) = size;
    let center_x = (left + right - w) / 2;
    let candidates = [
        (right + gap, top),
        (left - gap - w, top),
        (left, bottom + gap),
        (left, top - gap - h),
        (right + gap, bottom - h),
        (left - gap - w, bottom - h),
        (center_x, bottom + gap),
        (center_x, top - gap - h),
    ];
    choose_position(&candidates, size, screen, margin, &[])
}

/// Coloca una caja debajo de `anchor` si cabe; si no, encima; siempre dentro de la pantalla.
pub fn place_below_or_above(
    anchor: OverlayRect,
    size: (i32, i32),
    screen: (i32, i32),
    margin: i32,
    gap: i32,
) -> (i32, i32) {
    let (left, top, _, bottom) = anchor;
    let (w, h) = size;
    let (screen_w, screen_h) = screen;
    let max_left = (screen_w - w - margin).max(margin);
    let max_top = (screen_h - h - margin).max(margin);
    let x = left.min(max_left).max(margin);
    let below = bottom + gap;
    let y = if below + h <= screen_h - margin {
        below
    } else {
        let above = top - gap - h;
        if above >= margin {
            above
        } else {
            above.min(max_top).max(margin)
        }
    };
    (x, y)
}

/// Rectángulos que cubren la pantalla salvo el hueco indicado (para el atenuado fuera de la
/// selección). Si el hueco no tiene área visible, cubre toda la pantalla.
pub fn dim_bands(hole: OverlayRect, width: i32, height: i32) -> Vec<OverlayRect> {
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let left = hole.0.clamp(0, width);
    let top = hole.1.clamp(0, height);
    let right = hole.2.clamp(0, width);
    let bottom = hole.3.clamp(0, height);
    if right <= left || bottom <= top {
        return vec![(0, 0, width, height)];
    }
    let mut bands = Vec::with_capacity(4);
    if top > 0 {
        bands.push((0, 0, width, top));
    }
    if bottom < height {
        bands.push((0, bottom, width, height));
    }
    if left > 0 {
        bands.push((0, top, left, bottom));
    }
    if right < width {
        bands.push((right, top, width, bottom));
    }
    bands
}

// ---------------------------------------------------------------------------
// Primitivas GDI: rectángulos redondeados, círculos, texto y atenuado
// ---------------------------------------------------------------------------

/// Rellena un rectángulo redondeado (coordenadas derecha e inferior exclusivas).
pub fn fill_round_rect(
    hdc: HDC,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
    rgb: [u8; 3],
) {
    if right <= left || bottom <= top {
        return;
    }
    let radius = radius
        .min((right - left) / 2)
        .min((bottom - top) / 2)
        .max(0);
    unsafe {
        let brush = CreateSolidBrush(colorref(rgb));
        let pen = CreatePen(PS_SOLID, 1, colorref(rgb));
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, pen.into());
        let _ = RoundRect(hdc, left, top, right, bottom, radius * 2, radius * 2);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(pen.into());
        let _ = DeleteObject(brush.into());
    }
}

/// Rellena un círculo con su borde.
pub fn fill_circle(
    hdc: HDC,
    cx: i32,
    cy: i32,
    radius: i32,
    fill: [u8; 3],
    border: [u8; 3],
    border_width: i32,
) {
    let radius = radius.max(1);
    unsafe {
        let brush = CreateSolidBrush(colorref(fill));
        let pen = CreatePen(PS_SOLID, border_width.max(1), colorref(border));
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, pen.into());
        let _ = Ellipse(hdc, cx - radius, cy - radius, cx + radius, cy + radius);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        let _ = DeleteObject(pen.into());
        let _ = DeleteObject(brush.into());
    }
}

/// Atenúa la pantalla (negro con alfa) salvo el hueco indicado. Sin hueco, atenúa todo.
pub fn dim_outside(hdc: HDC, hole: Option<OverlayRect>, width: i32, height: i32, alpha: u8) {
    if alpha == 0 || width <= 0 || height <= 0 {
        return;
    }
    let bands = match hole {
        Some(rect) => dim_bands(rect, width, height),
        None => vec![(0, 0, width, height)],
    };
    if bands.is_empty() {
        return;
    }
    unsafe {
        let mem_dc = CreateCompatibleDC(Some(hdc));
        if mem_dc.0.is_null() {
            return;
        }
        let bitmap = CreateCompatibleBitmap(hdc, 1, 1);
        if bitmap.0.is_null() {
            let _ = DeleteDC(mem_dc);
            return;
        }
        let old = SelectObject(mem_dc, bitmap.into());
        let brush = CreateSolidBrush(colorref([0, 0, 0]));
        let pixel = RECT {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        let _ = FillRect(mem_dc, &pixel, brush);
        let _ = DeleteObject(brush.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: 0,
        };
        for (left, top, right, bottom) in bands {
            let (band_w, band_h) = (right - left, bottom - top);
            if band_w > 0 && band_h > 0 {
                let _ = AlphaBlend(hdc, left, top, band_w, band_h, mem_dc, 0, 0, 1, 1, blend);
            }
        }
        SelectObject(mem_dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem_dc);
    }
}

/// Guías finas de contraste desde el cursor hasta los bordes, con un hueco alrededor del
/// cursor para no tapar el píxel o la esquina que se está apuntando.
pub fn draw_guides(hdc: HDC, x: i32, y: i32, width: i32, height: i32, scale: f32) {
    let gap = scaled(8, scale);
    if y >= 0 && y < height {
        let before = (x - gap).max(0);
        if before > 0 {
            draw_line(hdc, 0, y, before, y, CONTRAST_DARK, 1);
            draw_line(hdc, 0, y + 1, before, y + 1, CONTRAST_LIGHT, 1);
        }
        let after = (x + gap).min(width);
        if after < width {
            draw_line(hdc, after, y, width, y, CONTRAST_DARK, 1);
            draw_line(hdc, after, y + 1, width, y + 1, CONTRAST_LIGHT, 1);
        }
    }
    if x >= 0 && x < width {
        let before = (y - gap).max(0);
        if before > 0 {
            draw_line(hdc, x, 0, x, before, CONTRAST_DARK, 1);
            draw_line(hdc, x + 1, 0, x + 1, before, CONTRAST_LIGHT, 1);
        }
        let after = (y + gap).min(height);
        if after < height {
            draw_line(hdc, x, after, x, height, CONTRAST_DARK, 1);
            draw_line(hdc, x + 1, after, x + 1, height, CONTRAST_LIGHT, 1);
        }
    }
}

/// Color de la rejilla de la lupa: se oscurece sobre celdas claras y se aclara sobre oscuras,
/// conservando el tono de la celda para que la cuadrícula no reste contraste.
pub fn grid_color(rgb: [u8; 3]) -> [u8; 3] {
    let luma = 0.299 * f32::from(rgb[0]) + 0.587 * f32::from(rgb[1]) + 0.114 * f32::from(rgb[2]);
    let mix = |value: u8, target: f32, amount: f32| -> u8 {
        (f32::from(value) + (target - f32::from(value)) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    if luma > 150.0 {
        [
            mix(rgb[0], 0.0, 0.32),
            mix(rgb[1], 0.0, 0.32),
            mix(rgb[2], 0.0, 0.32),
        ]
    } else {
        [
            mix(rgb[0], 255.0, 0.38),
            mix(rgb[1], 255.0, 0.38),
            mix(rgb[2], 255.0, 0.38),
        ]
    }
}

// ---------------------------------------------------------------------------
// Píldoras de medidas e instrucciones
// ---------------------------------------------------------------------------

const PILL_PAD_X: i32 = 12;
const PILL_PAD_Y: i32 = 8;
const PILL_GAP: i32 = 4;
const PILL_RADIUS: i32 = 11;
const SWATCH_SIDE: i32 = 26;
const SWATCH_GAP: i32 = 10;

fn swatch_extra(scale: f32) -> i32 {
    scaled(SWATCH_SIDE, scale) + scaled(SWATCH_GAP, scale)
}

fn pill_size_inner(hdc: HDC, lines: &[String], px: i32, scale: f32, extra_left: i32) -> (i32, i32) {
    let pad_x = scaled(PILL_PAD_X, scale);
    let pad_y = scaled(PILL_PAD_Y, scale);
    let gap = scaled(PILL_GAP, scale);
    let line_h = px + gap;
    let widest = lines
        .iter()
        .enumerate()
        .map(|(index, line)| text_size(hdc, line, px, index == 0).0)
        .max()
        .unwrap_or(0);
    let count = lines.len() as i32;
    let height = if count == 0 {
        pad_y * 2
    } else {
        count * line_h + pad_y * 2 - gap
    };
    (widest + extra_left + pad_x * 2, height)
}

/// Tamaño de la píldora oscura con las líneas dadas (la primera va en negrita).
pub fn pill_size(hdc: HDC, lines: &[String], px: i32, scale: f32) -> (i32, i32) {
    pill_size_inner(hdc, lines, px, scale, 0)
}

/// Tamaño de la píldora con una muestra de color a la izquierda del texto.
pub fn pill_size_with_swatch(hdc: HDC, lines: &[String], px: i32, scale: f32) -> (i32, i32) {
    pill_size_inner(hdc, lines, px, scale, swatch_extra(scale))
}

fn draw_pill_inner(
    hdc: HDC,
    left: i32,
    top: i32,
    lines: &[String],
    px: i32,
    scale: f32,
    swatch: Option<[u8; 3]>,
) -> (i32, i32) {
    let extra = if swatch.is_some() {
        swatch_extra(scale)
    } else {
        0
    };
    let (width, height) = pill_size_inner(hdc, lines, px, scale, extra);
    let pad_x = scaled(PILL_PAD_X, scale);
    let pad_y = scaled(PILL_PAD_Y, scale);
    let gap = scaled(PILL_GAP, scale);
    let radius = scaled(PILL_RADIUS, scale).min(height / 2).max(2);
    let offset = scaled(2, scale);

    // Sombra dura desplazada, cuerpo oscuro y borde claro: legible sobre fondos claros y oscuros.
    fill_round_rect(
        hdc,
        left + offset,
        top + offset,
        left + width + offset,
        top + height + offset,
        radius,
        PANEL_SHADOW,
    );
    fill_round_rect(
        hdc,
        left,
        top,
        left + width,
        top + height,
        radius,
        PANEL_BORDER,
    );
    fill_round_rect(
        hdc,
        left + 1,
        top + 1,
        left + width - 1,
        top + height - 1,
        (radius - 1).max(0),
        PANEL_BG,
    );
    if height > scaled(20, scale) {
        draw_line(
            hdc,
            left + radius,
            top + 2,
            left + width - radius,
            top + 2,
            PANEL_HIGHLIGHT,
            1,
        );
    }

    let text_left = left + pad_x + extra;
    if let Some(color) = swatch {
        let side = scaled(SWATCH_SIDE, scale);
        let sx = left + pad_x;
        let sy = top + (height - side) / 2;
        fill_round_rect(
            hdc,
            sx - 1,
            sy - 1,
            sx + side + 1,
            sy + side + 1,
            scaled(6, scale),
            CONTRAST_LIGHT,
        );
        fill_round_rect(hdc, sx, sy, sx + side, sy + side, scaled(5, scale), color);
    }

    let line_h = px + gap;
    for (index, line) in lines.iter().enumerate() {
        let rgb = if index == 0 { PANEL_TEXT } else { PANEL_MUTED };
        draw_text(
            hdc,
            text_left,
            top + pad_y + index as i32 * line_h,
            line,
            rgb,
            px,
            index == 0,
        );
    }
    (width, height)
}

/// Dibuja una píldora oscura redondeada con sombra, borde y filete superior; la primera línea
/// sale en negrita clara y el resto en gris claro. Devuelve el ancho y alto ocupados.
pub fn draw_pill(
    hdc: HDC,
    left: i32,
    top: i32,
    lines: &[String],
    px: i32,
    scale: f32,
) -> (i32, i32) {
    draw_pill_inner(hdc, left, top, lines, px, scale, None)
}

/// Como `draw_pill`, con una muestra del color indicado a la izquierda del texto.
pub fn draw_pill_with_swatch(
    hdc: HDC,
    left: i32,
    top: i32,
    lines: &[String],
    px: i32,
    scale: f32,
    swatch: [u8; 3],
) -> (i32, i32) {
    draw_pill_inner(hdc, left, top, lines, px, scale, Some(swatch))
}

/// Etiqueta oscura clásica (compatibilidad): equivale a una píldora a escala 1.0.
pub fn label_size(hdc: HDC, lines: &[String], px: i32) -> (i32, i32) {
    pill_size(hdc, lines, px, 1.0)
}

/// Dibuja una etiqueta oscura redondeada (compatibilidad). Devuelve el ancho y alto ocupados.
pub fn draw_label(hdc: HDC, left: i32, top: i32, lines: &[String], px: i32) -> (i32, i32) {
    draw_pill(hdc, left, top, lines, px, 1.0)
}

fn hint_lines(title: &str, body: &str) -> Vec<String> {
    let mut lines = vec![title.to_string()];
    if !body.trim().is_empty() {
        lines.push(body.to_string());
    }
    lines
}

/// Rectángulo que ocupará la píldora de instrucciones fija arriba (sin dibujarla).
pub fn hint_pill_rect(
    hdc: HDC,
    screen: (i32, i32),
    title: &str,
    body: &str,
    px: i32,
    scale: f32,
) -> OverlayRect {
    let lines = hint_lines(title, body);
    let size = pill_size(hdc, &lines, px, scale);
    let (x, y) = place_top_center(screen, size, scaled(16, scale));
    (x, y, x + size.0, y + size.1)
}

/// Dibuja la píldora de instrucciones fija arriba, centrada y fuera de la zona de trabajo.
/// Devuelve el rectángulo ocupado.
pub fn draw_hint_pill(
    hdc: HDC,
    screen: (i32, i32),
    title: &str,
    body: &str,
    px: i32,
    scale: f32,
) -> OverlayRect {
    let lines = hint_lines(title, body);
    let size = pill_size(hdc, &lines, px, scale);
    let (x, y) = place_top_center(screen, size, scaled(16, scale));
    draw_pill(hdc, x, y, &lines, px, scale);
    (x, y, x + size.0, y + size.1)
}

// ---------------------------------------------------------------------------
// Marcadores de selección, cursor y extremos de medida
// ---------------------------------------------------------------------------

fn draw_handle(hdc: HDC, cx: i32, cy: i32, scale: f32) {
    let half = scaled(5, scale);
    let radius = scaled(3, scale);
    fill_round_rect(
        hdc,
        cx - half - 1,
        cy - half - 1,
        cx + half + 2,
        cy + half + 2,
        radius,
        PANEL_SHADOW,
    );
    fill_round_rect(
        hdc,
        cx - half,
        cy - half,
        cx + half + 1,
        cy + half + 1,
        radius,
        OVERLAY_ACCENT,
    );
    let inner = scaled(2, scale).min(half);
    fill_round_rect(
        hdc,
        cx - half + inner,
        cy - half + inner,
        cx + half + 1 - inner,
        cy + half + 1 - inner,
        (radius - inner).max(1),
        CONTRAST_LIGHT,
    );
}

/// Marco de selección de alto contraste: halo claro y oscuro, borde de acento y filete interior.
pub fn draw_selection_outline(hdc: HDC, rect: OverlayRect, scale: f32) {
    let (left, top, right, bottom) = rect;
    if right - left < scaled(5, scale) || bottom - top < scaled(5, scale) {
        draw_contrast_rect(hdc, left, top, right, bottom);
        return;
    }
    draw_rect(
        hdc,
        left - 2,
        top - 2,
        right + 2,
        bottom + 2,
        CONTRAST_LIGHT,
        1,
    );
    draw_rect(
        hdc,
        left - 1,
        top - 1,
        right + 1,
        bottom + 1,
        CONTRAST_DARK,
        1,
    );
    draw_rect(
        hdc,
        left,
        top,
        right,
        bottom,
        OVERLAY_ACCENT,
        scaled(2, scale).min(3),
    );
    let inner = scaled(2, scale).min(3);
    draw_rect(
        hdc,
        left + inner,
        top + inner,
        right - inner,
        bottom - inner,
        CONTRAST_LIGHT,
        1,
    );
}

/// Marco de selección con asas en las cuatro esquinas (para selectores de región).
pub fn draw_selection_frame(hdc: HDC, rect: OverlayRect, scale: f32) {
    let (left, top, right, bottom) = rect;
    if right - left < scaled(5, scale) || bottom - top < scaled(5, scale) {
        draw_contrast_rect(hdc, left, top, right, bottom);
        return;
    }
    draw_selection_outline(hdc, rect, scale);
    for (cx, cy) in [(left, top), (right, top), (left, bottom), (right, bottom)] {
        draw_handle(hdc, cx, cy, scale);
    }
}

/// Marcador del píxel exacto bajo el cursor: anillo oscuro, acento y filete claro.
pub fn draw_pixel_cursor(hdc: HDC, x: i32, y: i32, scale: f32) {
    let radius = scaled(5, scale);
    let left = x - radius;
    let top = y - radius;
    let right = x + radius + 1;
    let bottom = y + radius + 1;
    draw_rect(
        hdc,
        left - 1,
        top - 1,
        right + 1,
        bottom + 1,
        CONTRAST_DARK,
        1,
    );
    draw_rect(
        hdc,
        left,
        top,
        right,
        bottom,
        OVERLAY_ACCENT,
        scaled(2, scale).min(3),
    );
    draw_rect(hdc, left, top, right, bottom, CONTRAST_LIGHT, 1);
}

/// Punto de un extremo de medida: círculo de acento con borde claro y sombra.
pub fn draw_endpoint(hdc: HDC, x: i32, y: i32, scale: f32) {
    let radius = scaled(6, scale);
    fill_circle(hdc, x + 1, y + 1, radius + 1, PANEL_SHADOW, PANEL_SHADOW, 1);
    fill_circle(
        hdc,
        x,
        y,
        radius,
        OVERLAY_ACCENT,
        CONTRAST_LIGHT,
        scaled(2, scale).min(3),
    );
    fill_circle(
        hdc,
        x,
        y,
        scaled(2, scale),
        CONTRAST_LIGHT,
        CONTRAST_LIGHT,
        1,
    );
}

#[cfg(test)]
#[path = "../../tests/unit/system_capture_tests.rs"]
mod tests;
