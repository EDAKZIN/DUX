//! Destino OLE para soltar archivos sobre la isla (`IDropTarget`).
//!
//! El destino solo traduce las llamadas de OLE a eventos de la ventana
//! (`Event::DragEnter`, `Event::DragOver`, `Event::DragLeave` y `Event::DropFiles`)
//! para que la aplicacion reaccione al arrastre sin bloquear el hilo de UI.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HGLOBAL, HWND, POINTL, RECT};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
    RegisterDragDrop, ReleaseStgMedium,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::core::{Ref, Result, implement};

use crate::overlay::Event;

/// Cola de eventos compartida entre el WNDPROC y el destino OLE.
pub type EventQueue = Arc<Mutex<VecDeque<Event>>>;

/// Emisor de eventos de recepción: lo usan el destino OLE y las pruebas sin ventana.
#[derive(Clone)]
pub struct DropSink {
    events: EventQueue,
}

impl DropSink {
    pub fn new(events: EventQueue) -> Self {
        Self { events }
    }

    fn push(&self, event: Event) {
        let mut queue = self
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queue.push_back(event);
    }

    /// El arrastre acaba de entrar en la ventana.
    pub fn drag_enter(&self) {
        self.push(Event::DragEnter);
    }

    /// El arrastre sigue dentro de la ventana; coordenadas en DIPs relativas a ella.
    pub fn drag_over(&self, x: f32, y: f32) {
        self.push(Event::DragOver { x, y });
    }

    /// El arrastre salió de la ventana o se canceló.
    pub fn drag_leave(&self) {
        self.push(Event::DragLeave);
    }

    /// El usuario soltó las rutas indicadas.
    pub fn drop_files(&self, paths: Vec<String>) {
        if !paths.is_empty() {
            self.push(Event::DropFiles(paths));
        }
    }
}

/// Formato de datos que se acepta: lista de archivos (`CF_HDROP`) en memoria global.
pub fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// `true` si el objeto de datos ofrece una lista de archivos.
pub fn has_files(data: &IDataObject) -> bool {
    unsafe { data.QueryGetData(&hdrop_format()) }.is_ok()
}

/// Lee las rutas de un `HDROP` (lista UTF-16 terminada en doble nulo) sin liberarlo.
unsafe fn paths_from_hdrop(hdrop: HDROP) -> Vec<String> {
    // Con 0xFFFFFFFF devuelve el número de archivos, sin tocar el búfer.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
    let mut paths = Vec::with_capacity(count as usize);
    for index in 0..count {
        let len = unsafe { DragQueryFileW(hdrop, index, None) };
        if len == 0 {
            continue;
        }
        let mut buffer = vec![0u16; len as usize + 1];
        // Con tamaño de búfer, DragQueryFileW copia la ruta y devuelve su longitud.
        let written = unsafe { DragQueryFileW(hdrop, index, Some(&mut buffer)) };
        if written > 0 {
            buffer.truncate(written as usize);
            paths.push(String::from_utf16_lossy(&buffer));
        }
    }
    paths
}

/// Extrae las rutas de un medio `TYMED_HGLOBAL` con `CF_HDROP` y lo libera siempre.
unsafe fn paths_from_medium(medium: &mut STGMEDIUM) -> Vec<String> {
    let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
        let handle = unsafe { medium.u.hGlobal };
        if handle.0.is_null() {
            Vec::new()
        } else {
            unsafe { paths_from_hdrop(HDROP(handle.0)) }
        }
    } else {
        Vec::new()
    };
    unsafe { ReleaseStgMedium(medium) };
    // El medio ya está liberado: se anula el puntero para no volver a tocar la memoria.
    medium.u.hGlobal = HGLOBAL(std::ptr::null_mut());
    paths
}

/// Extrae las rutas de un objeto de datos OLE con `CF_HDROP`; si no las ofrece, vacío.
pub fn paths_from_data_object(data: &IDataObject) -> Vec<String> {
    let format = hdrop_format();
    match unsafe { data.GetData(&format) } {
        Ok(mut medium) => unsafe { paths_from_medium(&mut medium) },
        Err(_) => Vec::new(),
    }
}

/// Convierte un punto de pantalla en coordenadas relativas a la ventana, en DIPs.
pub fn relative_dip(px: i32, py: i32, origin: (i32, i32), scale: f32) -> (f32, f32) {
    let scale = if scale.is_finite() && scale > 0.01 {
        scale
    } else {
        1.0
    };
    (
        (px - origin.0) as f32 / scale,
        (py - origin.1) as f32 / scale,
    )
}

/// Esquina y escala de la ventana para pasar puntos de pantalla a DIPs locales.
unsafe fn window_origin(hwnd: isize) -> ((i32, i32), f32) {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    let origin = if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        (rect.left, rect.top)
    } else {
        (0, 0)
    };
    // GetDpiForWindow devuelve 0 si la ventana no es válida.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    (origin, scale)
}

/// Destino OLE real de la ventana overlay.
#[implement(IDropTarget)]
struct WindowDropTarget {
    sink: DropSink,
    hwnd: isize,
    /// El último `DragEnter` aceptó archivos.
    accepted: AtomicBool,
}

impl WindowDropTarget {
    fn new(sink: DropSink, hwnd: HWND) -> Self {
        Self {
            sink,
            hwnd: hwnd.0 as isize,
            accepted: AtomicBool::new(false),
        }
    }
}

impl IDropTarget_Impl for WindowDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let accepted = pdataobj.as_ref().is_some_and(has_files);
        self.accepted.store(accepted, Ordering::Relaxed);
        if accepted {
            self.sink.drag_enter();
        }
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if accepted {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let accepted = self.accepted.load(Ordering::Relaxed);
        if accepted {
            let (origin, scale) = unsafe { window_origin(self.hwnd) };
            let (x, y) = relative_dip(pt.x, pt.y, origin, scale);
            self.sink.drag_over(x, y);
        }
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if accepted {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if self.accepted.swap(false, Ordering::Relaxed) {
            self.sink.drag_leave();
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let accepted = self.accepted.swap(false, Ordering::Relaxed);
        let data = pdataobj.as_ref();
        let paths = if accepted || data.is_some_and(has_files) {
            data.map(paths_from_data_object).unwrap_or_default()
        } else {
            Vec::new()
        };
        let dropped = !paths.is_empty();
        if dropped {
            self.sink.drop_files(paths);
        } else if accepted {
            // Una suelta sin rutas también termina el arrastre: la app quita la tarjeta.
            self.sink.drag_leave();
        }
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if dropped {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_NONE
                };
            }
        }
        Ok(())
    }
}

/// Registra el destino OLE de la ventana. Devuelve el objeto que mantiene viva la
/// referencia registrada; `None` si OLE no está listo o el registro falla.
pub fn register(hwnd: HWND, sink: DropSink, ole_ready: bool) -> Option<IDropTarget> {
    if !ole_ready {
        return None;
    }
    let target: IDropTarget = WindowDropTarget::new(sink, hwnd).into();
    match unsafe { RegisterDragDrop(hwnd, &target) } {
        Ok(()) => Some(target),
        Err(_) => None,
    }
}

#[cfg(test)]
#[path = "../tests/unit/drop_tests.rs"]
mod tests;
