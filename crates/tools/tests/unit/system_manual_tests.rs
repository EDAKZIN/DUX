//! Pruebas manuales de los overlays interactivos (requieren una sesión de escritorio visible).
//!
//! No se ejecutan en `cargo test` normal porque abren ventanas a pantalla completa y mueven el
//! cursor real. Para lanzarlas:
//! `cargo test -p dux-tools --lib manual_overlay -- --ignored --test-threads=1 --nocapture`
//! Dejan capturas del overlay en `%TEMP%\dux-overlay-shots`.

use std::fs;
use std::mem::size_of;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use dux_contracts::tool::{ToolError, ToolInput};
use image::{Rgb, RgbImage};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, GetDC,
    GetMonitorInfoW, GetPixel, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC,
    SRCCOPY, StretchDIBits, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW,
    GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, PostMessageW,
    RegisterClassW, SW_SHOW, SetCursorPos, SetWindowLongPtrW, ShowWindow, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_PAINT, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows::core::{PCWSTR, w};

use super::capture::FrozenScreen;
use crate::SimpleContext;

const OVERLAY_CLASS: PCWSTR = w!("DuxToolsFrozenOverlay");
const QR_HOST_CLASS: PCWSTR = w!("DuxToolsQrHostManual");

fn lparam(x: i32, y: i32) -> LPARAM {
    LPARAM(((x & 0xFFFF) | ((y & 0xFFFF) << 16)) as isize)
}

fn find_overlay() -> Option<HWND> {
    let hwnd = unsafe { FindWindowW(OVERLAY_CLASS, PCWSTR::null()) }.unwrap_or_default();
    (!hwnd.0.is_null()).then_some(hwnd)
}

fn overlay_hwnd() -> HWND {
    let started = Instant::now();
    loop {
        if let Some(hwnd) = find_overlay() {
            return hwnd;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "el overlay no apareció en 5 s"
        );
        thread::sleep(Duration::from_millis(15));
    }
}

fn wait_closed() {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if find_overlay().is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("el overlay no se cerró en 5 s");
}

/// Rectángulo del monitor bajo el cursor: origen y tamaño en las coordenadas del proceso.
fn monitor_under_cursor() -> (i32, i32, i32, i32) {
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        assert!(GetMonitorInfoW(monitor, &mut info).as_bool());
        let rect = info.rcMonitor;
        (
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
    }
}

/// Color real de pantalla en un punto (control independiente de la captura de la herramienta).
fn screen_pixel(x: i32, y: i32) -> Option<[u8; 3]> {
    unsafe {
        let dc = GetDC(None);
        let color = GetPixel(dc, x, y);
        ReleaseDC(None, dc);
        if color.0 == u32::MAX {
            return None;
        }
        let value = color.0;
        Some([
            (value & 0xFF) as u8,
            ((value >> 8) & 0xFF) as u8,
            ((value >> 16) & 0xFF) as u8,
        ])
    }
}

fn post(window: HWND, message: u32, wparam: usize, lparam: LPARAM) -> bool {
    unsafe { PostMessageW(Some(window), message, WPARAM(wparam), lparam).is_ok() }
}

fn key(window: HWND, vk: u16) -> bool {
    post(window, WM_KEYDOWN, usize::from(vk), LPARAM(0))
}

fn hex_of(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn shots_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("dux-overlay-shots");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Captura la pantalla con el overlay encima y la guarda como PNG para revisarla a ojo.
fn snapshot_overlay(name: &str) {
    let Ok(screen) = FrozenScreen::capture_under_cursor() else {
        return;
    };
    let image = screen.crop_rgb(0, 0, screen.width, screen.height);
    let path = shots_dir().join(format!("{name}.png"));
    let _ = image.save(&path);
    println!("captura: {}", path.display());
}

fn move_cursor(origin_x: i32, origin_y: i32, x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(origin_x + x, origin_y + y);
    }
}

// ---------------------------------------------------------------------------
// Ventana de prueba para mostrar un QR en pantalla
// ---------------------------------------------------------------------------

struct QrHost {
    width: i32,
    height: i32,
    /// Píxeles BGRA top-down.
    pixels: Vec<u8>,
}

unsafe extern "system" fn qr_host_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if msg == WM_PAINT {
            let host_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const QrHost;
            let mut paint = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut paint);
            if !host_ptr.is_null() {
                let host = &*host_ptr;
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: host.width,
                        biHeight: -host.height,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    host.width,
                    host.height,
                    0,
                    0,
                    host.width,
                    host.height,
                    Some(host.pixels.as_ptr().cast()),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// Crea una ventana topmost con el QR indicado y devuelve (ventana, estado empaquetado).
fn show_qr_host(
    origin_x: i32,
    origin_y: i32,
    x: i32,
    y: i32,
    image: &RgbImage,
) -> (HWND, *mut QrHost) {
    let (width, height) = (image.width() as i32, image.height() as i32);
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for pixel in image.pixels() {
        pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    let host = Box::into_raw(Box::new(QrHost {
        width,
        height,
        pixels,
    }));
    unsafe {
        let instance = GetModuleHandleW(None).unwrap().into();
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(qr_host_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: Default::default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: QR_HOST_CLASS,
        };
        let _ = RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            QR_HOST_CLASS,
            w!("DUX QR"),
            WS_POPUP | WS_VISIBLE,
            origin_x + x,
            origin_y + y,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )
        .expect("ventana de prueba con el QR");
        SetWindowLongPtrW(window, GWLP_USERDATA, host as isize);
        let _ = ShowWindow(window, SW_SHOW);
        let _ = UpdateWindow(window);
        (window, host)
    }
}

/// QR como imagen RGB (módulos negros sobre blanco, con margen de silencio).
fn qr_rgb(content: &str, module_px: u32, quiet: u32) -> RgbImage {
    let code = qrcode::QrCode::with_error_correction_level(content.as_bytes(), qrcode::EcLevel::M)
        .unwrap();
    let modules = code.width() as u32;
    let colors = code.to_colors();
    let side = (modules + quiet * 2) * module_px;
    let mut canvas = RgbImage::from_pixel(side, side, Rgb([255, 255, 255]));
    for (index, color) in colors.iter().enumerate() {
        if *color != qrcode::Color::Dark {
            continue;
        }
        let origin_x = (index as u32 % modules) * module_px + quiet * module_px;
        let origin_y = (index as u32 / modules) * module_px + quiet * module_px;
        for dy in 0..module_px {
            for dx in 0..module_px {
                canvas.put_pixel(origin_x + dx, origin_y + dy, Rgb([0, 0, 0]));
            }
        }
    }
    canvas
}

// ---------------------------------------------------------------------------
// Pruebas manuales
// ---------------------------------------------------------------------------

#[test]
#[ignore = "requiere escritorio interactivo"]
fn manual_overlay_selector_de_color() {
    let (origin_x, origin_y, width, height) = monitor_under_cursor();
    let target = (width / 3, height / 3);
    let expected = screen_pixel(origin_x + target.0, origin_y + target.1);
    let helper = thread::spawn(move || {
        let hwnd = overlay_hwnd();
        // Aleja el cursor real del punto de muestreo para ver la lupa sin tapar el objetivo.
        move_cursor(origin_x, origin_y, target.0 - 80, target.1 - 50);
        thread::sleep(Duration::from_millis(250));
        snapshot_overlay("color_picker");
        assert!(post(hwnd, WM_LBUTTONDOWN, 0, lparam(target.0, target.1)));
        // El clic izquierdo confirma al instante: la ventana se cierra y devuelve el color.
        wait_closed();
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let output = super::color_picker::tools()
        .remove(0)
        .run(&ToolInput::new(), &ctx)
        .expect("resultado del selector de color");
    helper.join().unwrap();
    let text = output.text.unwrap();
    println!("selector de color:\n{text}");
    let first = text.lines().next().unwrap();
    let hex = first.rsplit(' ').next().unwrap();
    assert!(hex.starts_with('#') && hex.len() == 7, "hex: {first}");
    if let Some(rgb) = expected {
        assert_eq!(
            hex,
            hex_of(rgb),
            "el color debe coincidir con GetPixel en ({}, {})",
            target.0,
            target.1
        );
    }
    assert_eq!(text.lines().count(), 4, "{text}");
    assert!(text.to_uppercase().contains("RGB:"), "{text}");
}

#[test]
#[ignore = "requiere escritorio interactivo"]
fn manual_overlay_regla_de_pantalla() {
    let (origin_x, origin_y, width, height) = monitor_under_cursor();
    let start = (width / 4, height / 4);
    let end = (start.0 + 200, start.1 + 120);
    let helper = thread::spawn(move || {
        let hwnd = overlay_hwnd();
        move_cursor(origin_x, origin_y, start.0, start.1);
        thread::sleep(Duration::from_millis(200));
        snapshot_overlay("ruler_espera");
        assert!(post(hwnd, WM_LBUTTONDOWN, 0, lparam(start.0, start.1)));
        for step in 1..=10 {
            let x = start.0 + (end.0 - start.0) * step / 10;
            let y = start.1 + (end.1 - start.1) * step / 10;
            move_cursor(origin_x, origin_y, x, y);
            thread::sleep(Duration::from_millis(30));
        }
        thread::sleep(Duration::from_millis(80));
        snapshot_overlay("ruler_arrastre");
        assert!(post(hwnd, WM_LBUTTONUP, 0, lparam(end.0, end.1)));
        wait_closed();
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let output = super::ruler::tools()
        .remove(0)
        .run(&ToolInput::new(), &ctx)
        .expect("resultado de la regla");
    helper.join().unwrap();
    let text = output.text.unwrap();
    println!("regla:\n{text}");
    assert!(text.contains("200 px"), "{text}");
    assert!(text.contains("120 px"), "{text}");
    assert!(text.contains("233.2 px"), "{text}");
    assert!(text.to_uppercase().contains("DPI:"), "{text}");
}

#[test]
#[ignore = "requiere escritorio interactivo"]
fn manual_overlay_medidor_de_pixeles() {
    let (origin_x, origin_y, width, height) = monitor_under_cursor();
    let target = (width / 2, height / 3);
    let expected = screen_pixel(origin_x + target.0, origin_y + target.1);
    let helper = thread::spawn(move || {
        let hwnd = overlay_hwnd();
        move_cursor(origin_x, origin_y, target.0, target.1);
        thread::sleep(Duration::from_millis(250));
        snapshot_overlay("pixel_meter");
        // Escape termina y devuelve la lectura actual.
        assert!(key(hwnd, VK_ESCAPE.0));
        wait_closed();
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let output = super::pixel_meter::tools()
        .remove(0)
        .run(&ToolInput::new(), &ctx)
        .expect("lectura del medidor de píxeles");
    helper.join().unwrap();
    let text = output.text.unwrap();
    println!("medidor de píxeles: {text}");
    assert!(
        text.starts_with(&format!("{}, {} · #", target.0, target.1)),
        "{text}"
    );
    if let Some(rgb) = expected {
        assert!(text.ends_with(&hex_of(rgb)), "{text}");
    }
}

#[test]
#[ignore = "requiere escritorio interactivo"]
fn manual_overlay_lector_qr_region_de_pantalla() {
    let (origin_x, origin_y, width, height) = monitor_under_cursor();
    let content = "https://dux.local/qr?desde=pantalla";
    let qr = qr_rgb(content, 6, 4);
    let side = qr.width() as i32;
    let host = (width / 5, height / 5);
    let (window, host_ptr) = show_qr_host(origin_x, origin_y, host.0, host.1, &qr);
    thread::sleep(Duration::from_millis(300));

    let start = (host.0, host.1);
    let end = (host.0 + side, host.1 + side);
    let helper = thread::spawn(move || {
        let hwnd = overlay_hwnd();
        thread::sleep(Duration::from_millis(150));
        snapshot_overlay("qr_region");
        assert!(post(hwnd, WM_LBUTTONDOWN, 0, lparam(start.0, start.1)));
        thread::sleep(Duration::from_millis(60));
        assert!(post(hwnd, WM_LBUTTONUP, 0, lparam(end.0, end.1)));
        wait_closed();
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let result = super::qr::tools().remove(0).run(&ToolInput::new(), &ctx);
    helper.join().unwrap();
    unsafe {
        let _ = DestroyWindow(window);
        drop(Box::from_raw(host_ptr));
    }
    let output = result.expect("lectura del QR en pantalla");
    println!("QR desde pantalla: {:?}", output.text);
    assert_eq!(output.text.as_deref(), Some(content));
}

#[test]
#[ignore = "requiere escritorio interactivo"]
fn manual_overlay_lector_qr_cancela_con_escape() {
    let helper = thread::spawn(move || {
        let hwnd = overlay_hwnd();
        thread::sleep(Duration::from_millis(250));
        snapshot_overlay("qr_lector");
        assert!(key(hwnd, VK_ESCAPE.0));
        wait_closed();
    });
    let ctx = SimpleContext::new(std::env::temp_dir());
    let result = super::qr::tools().remove(0).run(&ToolInput::new(), &ctx);
    helper.join().unwrap();
    assert!(matches!(result, Err(ToolError::Cancelled)), "{result:?}");
}
