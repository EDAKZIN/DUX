//! Rasterizado de PDF con PDFium (sidecar propio `pdfium.dll`), FFI mínima.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::sync::{Mutex, OnceLock};

use dux_contracts::tool::ToolError;
use image::RgbImage;

const FPDF_BITMAP_BGRA: i32 = 4;
const MAX_RASTER_SIDE: i32 = 20_000;

type FnInit = unsafe extern "C" fn();
type FnLoadMemDocument = unsafe extern "C" fn(*const c_void, i32, *const c_void) -> *mut c_void;
type FnGetPageCount = unsafe extern "C" fn(*mut c_void) -> i32;
type FnLoadPage = unsafe extern "C" fn(*mut c_void, i32) -> *mut c_void;
type FnGetPageWidthF = unsafe extern "C" fn(*mut c_void) -> f32;
type FnGetPageHeightF = unsafe extern "C" fn(*mut c_void) -> f32;
type FnBitmapCreateEx = unsafe extern "C" fn(i32, i32, i32, *mut c_void, i32) -> *mut c_void;
type FnBitmapFillRect = unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, u32);
type FnRenderPageBitmap =
    unsafe extern "C" fn(*mut c_void, *mut c_void, i32, i32, i32, i32, i32, i32);
type FnBitmapGetBuffer = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnBitmapGetStride = unsafe extern "C" fn(*mut c_void) -> i32;
type FnBitmapDestroy = unsafe extern "C" fn(*mut c_void);
type FnClosePage = unsafe extern "C" fn(*mut c_void);
type FnCloseDocument = unsafe extern "C" fn(*mut c_void);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
}

struct Pdfium {
    _library: *mut c_void,
    load_mem_document: FnLoadMemDocument,
    get_page_count: FnGetPageCount,
    load_page: FnLoadPage,
    get_page_width: FnGetPageWidthF,
    get_page_height: FnGetPageHeightF,
    bitmap_create_ex: FnBitmapCreateEx,
    bitmap_fill_rect: FnBitmapFillRect,
    render_page_bitmap: FnRenderPageBitmap,
    bitmap_get_buffer: FnBitmapGetBuffer,
    bitmap_get_stride: FnBitmapGetStride,
    bitmap_destroy: FnBitmapDestroy,
    close_page: FnClosePage,
    close_document: FnCloseDocument,
}

// El acceso siempre pasa por el Mutex global; PDFium no es seguro entre hilos.
unsafe impl Send for Pdfium {}

fn symbol(module: *mut c_void, name: &[u8], missing: &mut Vec<String>) -> *mut c_void {
    let mut with_nul = name.to_vec();
    with_nul.push(0);
    let address = unsafe { GetProcAddress(module, with_nul.as_ptr()) };
    if address.is_null() {
        missing.push(String::from_utf8_lossy(name).into_owned());
    }
    address
}

macro_rules! load_symbol {
    ($module:expr, $name:literal, $ty:ty, $missing:expr) => {{
        let address = symbol($module, concat!($name, "\0").as_bytes(), $missing);
        if address.is_null() {
            None
        } else {
            // SAFETY: el símbolo procede de la DLL y tiene la firma C de PDFium.
            Some(unsafe { std::mem::transmute::<*mut c_void, $ty>(address) })
        }
    }};
}

fn load_pdfium() -> Result<Mutex<Pdfium>, String> {
    let path = dux_core::sidecars::resolve("pdfium.dll").ok_or_else(|| {
        "no se encontró el sidecar 'pdfium.dll' (ejecuta scripts/fetch-deps.ps1 en desarrollo o comprueba la instalación)".to_string()
    })?;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: la ruta UTF-16 termina en NUL.
    let module = unsafe { LoadLibraryW(wide.as_ptr()) };
    if module.is_null() {
        return Err(format!("no se pudo cargar '{}'", path.display()));
    }
    let mut missing = Vec::new();
    let init = load_symbol!(module, "FPDF_InitLibrary", FnInit, &mut missing);
    let load_mem_document = load_symbol!(
        module,
        "FPDF_LoadMemDocument",
        FnLoadMemDocument,
        &mut missing
    );
    let get_page_count = load_symbol!(module, "FPDF_GetPageCount", FnGetPageCount, &mut missing);
    let load_page = load_symbol!(module, "FPDF_LoadPage", FnLoadPage, &mut missing);
    let get_page_width = load_symbol!(module, "FPDF_GetPageWidthF", FnGetPageWidthF, &mut missing);
    let get_page_height = load_symbol!(
        module,
        "FPDF_GetPageHeightF",
        FnGetPageHeightF,
        &mut missing
    );
    let bitmap_create_ex = load_symbol!(
        module,
        "FPDFBitmap_CreateEx",
        FnBitmapCreateEx,
        &mut missing
    );
    let bitmap_fill_rect = load_symbol!(
        module,
        "FPDFBitmap_FillRect",
        FnBitmapFillRect,
        &mut missing
    );
    let render_page_bitmap = load_symbol!(
        module,
        "FPDF_RenderPageBitmap",
        FnRenderPageBitmap,
        &mut missing
    );
    let bitmap_get_buffer = load_symbol!(
        module,
        "FPDFBitmap_GetBuffer",
        FnBitmapGetBuffer,
        &mut missing
    );
    let bitmap_get_stride = load_symbol!(
        module,
        "FPDFBitmap_GetStride",
        FnBitmapGetStride,
        &mut missing
    );
    let bitmap_destroy = load_symbol!(module, "FPDFBitmap_Destroy", FnBitmapDestroy, &mut missing);
    let close_page = load_symbol!(module, "FPDF_ClosePage", FnClosePage, &mut missing);
    let close_document = load_symbol!(module, "FPDF_CloseDocument", FnCloseDocument, &mut missing);
    if !missing.is_empty() {
        // SAFETY: el módulo se cargó en esta función y aún no se usa.
        unsafe {
            FreeLibrary(module);
        }
        return Err(format!(
            "pdfium.dll no exporta los símbolos necesarios: {}",
            missing.join(", ")
        ));
    }
    let library = Pdfium {
        _library: module,
        load_mem_document: load_mem_document.expect("símbolo comprobado"),
        get_page_count: get_page_count.expect("símbolo comprobado"),
        load_page: load_page.expect("símbolo comprobado"),
        get_page_width: get_page_width.expect("símbolo comprobado"),
        get_page_height: get_page_height.expect("símbolo comprobado"),
        bitmap_create_ex: bitmap_create_ex.expect("símbolo comprobado"),
        bitmap_fill_rect: bitmap_fill_rect.expect("símbolo comprobado"),
        render_page_bitmap: render_page_bitmap.expect("símbolo comprobado"),
        bitmap_get_buffer: bitmap_get_buffer.expect("símbolo comprobado"),
        bitmap_get_stride: bitmap_get_stride.expect("símbolo comprobado"),
        bitmap_destroy: bitmap_destroy.expect("símbolo comprobado"),
        close_page: close_page.expect("símbolo comprobado"),
        close_document: close_document.expect("símbolo comprobado"),
    };
    // SAFETY: la librería está cargada y sus símbolos son válidos.
    unsafe { (init.expect("símbolo comprobado"))() };
    Ok(Mutex::new(library))
}

fn pdfium() -> Result<&'static Mutex<Pdfium>, String> {
    static INSTANCE: OnceLock<Result<Mutex<Pdfium>, String>> = OnceLock::new();
    match INSTANCE.get_or_init(load_pdfium) {
        Ok(mutex) => Ok(mutex),
        Err(message) => Err(message.clone()),
    }
}

/// Rasteriza las páginas indicadas (1-based) a `dpi`; devuelve (nº página, RGB).
pub fn render_pages<F>(
    bytes: &[u8],
    pages: &[u32],
    dpi: u32,
    mut on_page: F,
) -> Result<Vec<(u32, RgbImage)>, ToolError>
where
    F: FnMut(usize, usize) -> Result<(), ToolError>,
{
    let pdfium = pdfium()
        .map_err(|message| ToolError::failed(format!("PDFium no está disponible: {message}")))?;
    let mutex = pdfium
        .lock()
        .map_err(|_| ToolError::failed("PDFium no está disponible (bloqueo interno)"))?;
    let library = &*mutex;
    // SAFETY: los punteros proceden de la DLL y se liberan antes de salir.
    let document = unsafe {
        (library.load_mem_document)(
            bytes.as_ptr().cast::<c_void>(),
            bytes.len() as i32,
            std::ptr::null(),
        )
    };
    if document.is_null() {
        return Err(ToolError::failed(
            "PDFium no pudo abrir el PDF (puede estar dañado o protegido con contraseña)",
        ));
    }
    let result = (|| -> Result<Vec<(u32, RgbImage)>, ToolError> {
        let page_count = unsafe { (library.get_page_count)(document) };
        if page_count <= 0 {
            return Err(ToolError::invalid("el PDF no tiene páginas"));
        }
        let scale = f64::from(dpi) / 72.0;
        let total = pages.len();
        let mut rendered = Vec::with_capacity(total);
        for (index, &number) in pages.iter().enumerate() {
            on_page(index, total)?;
            if number == 0 || number > page_count as u32 {
                return Err(ToolError::invalid(format!(
                    "la página {number} no existe; el PDF tiene {page_count} páginas"
                )));
            }
            let page = unsafe { (library.load_page)(document, number as i32 - 1) };
            if page.is_null() {
                return Err(ToolError::failed(format!(
                    "PDFium no pudo cargar la página {number}"
                )));
            }
            let width_pt = f64::from(unsafe { (library.get_page_width)(page) });
            let height_pt = f64::from(unsafe { (library.get_page_height)(page) });
            if !(width_pt > 0.0 && height_pt > 0.0) {
                unsafe { (library.close_page)(page) };
                return Err(ToolError::failed(format!(
                    "la página {number} tiene un tamaño no válido"
                )));
            }
            let width = (width_pt * scale).round().max(1.0) as i32;
            let height = (height_pt * scale).round().max(1.0) as i32;
            if width > MAX_RASTER_SIDE || height > MAX_RASTER_SIDE {
                unsafe { (library.close_page)(page) };
                return Err(ToolError::invalid(format!(
                    "la página {number} a {dpi} ppp supera el tamaño máximo de {MAX_RASTER_SIDE} píxeles por lado"
                )));
            }
            let bitmap = unsafe {
                (library.bitmap_create_ex)(width, height, FPDF_BITMAP_BGRA, std::ptr::null_mut(), 0)
            };
            if bitmap.is_null() {
                unsafe { (library.close_page)(page) };
                return Err(ToolError::failed(format!(
                    "no se pudo reservar el mapa de bits de la página {number}"
                )));
            }
            unsafe {
                (library.bitmap_fill_rect)(bitmap, 0, 0, width, height, 0xFFFF_FFFF);
                (library.render_page_bitmap)(bitmap, page, 0, 0, width, height, 0, 0);
            }
            let buffer = unsafe { (library.bitmap_get_buffer)(bitmap) } as *const u8;
            let stride = unsafe { (library.bitmap_get_stride)(bitmap) };
            if buffer.is_null() || stride < width * 4 {
                unsafe {
                    (library.bitmap_destroy)(bitmap);
                    (library.close_page)(page);
                }
                return Err(ToolError::failed(format!(
                    "PDFium devolvió un búfer no válido para la página {number}"
                )));
            }
            let mut image = RgbImage::new(width as u32, height as u32);
            for y in 0..height {
                let row = unsafe { buffer.add((y * stride) as usize) };
                for x in 0..width {
                    let pixel = unsafe { row.add((x * 4) as usize) };
                    // BGRA en memoria -> RGB en la imagen.
                    let (blue, green, red) = unsafe { (*pixel, *pixel.add(1), *pixel.add(2)) };
                    image.put_pixel(x as u32, y as u32, image::Rgb([red, green, blue]));
                }
            }
            unsafe {
                (library.bitmap_destroy)(bitmap);
                (library.close_page)(page);
            }
            rendered.push((number, image));
        }
        Ok(rendered)
    })();
    unsafe { (library.close_document)(document) };
    result
}
