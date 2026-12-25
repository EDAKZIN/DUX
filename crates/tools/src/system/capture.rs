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
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CAPTUREBLT, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC, GetDIBits, GetMonitorInfoW, GetStockObject,
    GetTextExtentPoint32W, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, HMONITOR, HOLLOW_BRUSH,
    InvalidateRect, LineTo, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MoveToEx,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, Rectangle, ReleaseDC, RoundRect, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor, StretchDIBits, TextOutW, UpdateWindow,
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
        let _ = SetBkMode(hdc, windows::Win32::Graphics::Gdi::TRANSPARENT);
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

const LABEL_PAD: i32 = 8;
const LABEL_GAP: i32 = 5;

/// Tamaño de la etiqueta oscura con las líneas dadas (la primera va en negrita).
pub fn label_size(hdc: HDC, lines: &[String], px: i32) -> (i32, i32) {
    let line_h = px + LABEL_GAP;
    let widest = lines
        .iter()
        .enumerate()
        .map(|(index, line)| text_size(hdc, line, px, index == 0).0)
        .max()
        .unwrap_or(0);
    (
        widest + LABEL_PAD * 2,
        lines.len() as i32 * line_h + LABEL_PAD * 2 - LABEL_GAP,
    )
}

/// Dibuja una etiqueta oscura redondeada; la primera línea sale en negrita clara y el resto
/// en gris claro. Devuelve el ancho y alto ocupados.
pub fn draw_label(hdc: HDC, left: i32, top: i32, lines: &[String], px: i32) -> (i32, i32) {
    let (width, height) = label_size(hdc, lines, px);
    unsafe {
        let brush = CreateSolidBrush(colorref([18, 19, 23]));
        let pen = CreatePen(PS_SOLID, 1, colorref([90, 94, 104]));
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, pen.into());
        let _ = RoundRect(hdc, left, top, left + width, top + height, 12, 12);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(pen.into());
    }
    let line_h = px + LABEL_GAP;
    for (index, line) in lines.iter().enumerate() {
        let rgb = if index == 0 {
            [245, 247, 250]
        } else {
            [196, 202, 212]
        };
        draw_text(
            hdc,
            left + LABEL_PAD,
            top + LABEL_PAD + index as i32 * line_h,
            line,
            rgb,
            px,
            index == 0,
        );
    }
    (width, height)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_de_lparam_y_colores() {
        let packed = LPARAM(((300i32 & 0xFFFF) | ((200i32 & 0xFFFF) << 16)) as isize);
        assert_eq!(lparam_xy(packed), (300, 200));
        assert_eq!(lparam_xy(LPARAM(0)), (0, 0));
        // Coordenadas negativas (fuera del cliente) en complemento a dos de 16 bits.
        let neg_x = LPARAM(((-5i32 & 0xFFFF) | ((7i32 & 0xFFFF) << 16)) as isize);
        assert_eq!(lparam_xy(neg_x), (-5, 7));

        assert_eq!(rgb_hex([0, 255, 136]), "#00FF88");
        assert_eq!(colorref([0x12, 0x34, 0x56]).0, 0x0056_3412);
        // COLORREF usa BGR: R en el byte bajo, B en el tercero.
        assert_eq!(colorref([255, 128, 0]).0, 0x0000_80FF);
    }

    #[test]
    fn colocacion_de_etiquetas_dentro_de_pantalla() {
        // Cabe a la derecha y debajo.
        let screen = (1000, 800);
        let size = (120, 40);
        assert_eq!(place_near((100, 100), size, screen, 8, 20), (120, 120));
        // Cerca del borde derecho: salta a la izquierda.
        assert_eq!(place_near((950, 100), size, screen, 8, 20), (810, 120));
        // Cerca del borde inferior: salta arriba.
        assert_eq!(place_near((100, 780), size, screen, 8, 20), (120, 720));
        // Esquina inferior derecha: izquierda y arriba.
        assert_eq!(place_near((990, 790), size, screen, 8, 20), (850, 730));
        // Caja más grande que la pantalla: se queda en el margen.
        assert_eq!(place_near((50, 50), (2000, 40), screen, 8, 20), (8, 70));
        assert_eq!(place_near((50, 50), (120, 900), screen, 8, 20), (70, 8));
    }

    #[test]
    fn pixel_y_recorte_sobre_captura_sintetica() {
        // Monitor de 2x2 con píxeles BGRA: rojo, verde, azul y blanco.
        let screen = FrozenScreen {
            origin_x: -10,
            origin_y: 5,
            width: 2,
            height: 2,
            dpi: 144,
            pixels: vec![
                0, 0, 255, 255, // (0, 0) rojo
                0, 255, 0, 255, // (1, 0) verde
                255, 0, 0, 255, // (0, 1) azul
                255, 255, 255, 255, // (1, 1) blanco
            ],
        };
        assert_eq!(screen.pixel(0, 0), Some([255, 0, 0]));
        assert_eq!(screen.pixel(1, 0), Some([0, 255, 0]));
        assert_eq!(screen.pixel(0, 1), Some([0, 0, 255]));
        assert_eq!(screen.pixel(1, 1), Some([255, 255, 255]));
        assert_eq!(screen.pixel(-1, 0), None);
        assert_eq!(screen.pixel(2, 0), None);
        assert_eq!(screen.pixel(0, 2), None);
        assert_eq!(screen.pixel_clamped(99, -4), [0, 255, 0]);
        assert_eq!(screen.pixel_clamped(1, 99), [255, 255, 255]);

        let cropped = screen.crop_rgb(0, 0, 2, 1);
        assert_eq!((cropped.width(), cropped.height()), (2, 1));
        assert_eq!(cropped.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(cropped.get_pixel(1, 0).0, [0, 255, 0]);
        // Recorte que sobresale: se sujeta al monitor.
        let clamped = screen.crop_rgb(1, 1, 10, 10);
        assert_eq!((clamped.width(), clamped.height()), (1, 1));
        assert_eq!(clamped.get_pixel(0, 0).0, [255, 255, 255]);
        let empty = screen.crop_rgb(5, 5, 3, 3);
        assert_eq!((empty.width(), empty.height()), (0, 0));
    }
}
