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
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_NOTIMPL, POINT, POINTL};
    use windows::Win32::System::Com::{
        IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM_0,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::DROPFILES;
    use windows::core::{HRESULT, implement};

    fn queue() -> EventQueue {
        Arc::new(Mutex::new(VecDeque::new()))
    }

    fn drain(events: &EventQueue) -> Vec<Event> {
        events.lock().unwrap().drain(..).collect()
    }

    #[test]
    fn drop_sink_empuja_eventos_en_orden_y_ignora_sueltas_vacias() {
        let events = queue();
        let sink = DropSink::new(Arc::clone(&events));
        sink.drag_enter();
        sink.drag_over(12.5, 4.0);
        sink.drop_files(vec![]);
        sink.drag_leave();
        sink.drop_files(vec!["C:\\uno.txt".into(), "C:\\dos.txt".into()]);
        assert_eq!(
            drain(&events),
            vec![
                Event::DragEnter,
                Event::DragOver { x: 12.5, y: 4.0 },
                Event::DragLeave,
                Event::DropFiles(vec!["C:\\uno.txt".into(), "C:\\dos.txt".into()]),
            ]
        );
    }

    #[test]
    fn punto_relativo_a_dips_respeta_origen_y_escala() {
        assert_eq!(relative_dip(110, 70, (100, 20), 1.0), (10.0, 50.0));
        assert_eq!(relative_dip(120, 60, (100, 20), 2.0), (10.0, 20.0));
        // Escala inválida: se usa 1.0 para no dividir por cero.
        assert_eq!(relative_dip(105, 25, (100, 20), 0.0), (5.0, 5.0));
        assert_eq!(relative_dip(105, 25, (100, 20), f32::NAN), (5.0, 5.0));
    }

    #[test]
    fn el_formato_aceptado_es_cf_hdrop_en_memoria_global() {
        let format = hdrop_format();
        assert_eq!(format.cfFormat, 15);
        assert_eq!(format.dwAspect, 1);
        assert_eq!(format.lindex, -1);
        assert_eq!(format.tymed, 1);
        assert!(format.ptd.is_null());
    }

    /// Construye un `HDROP` (DROPFILES + rutas UTF-16 + doble nulo) en memoria global.
    fn hdrop_from_paths(paths: &[&str]) -> HGLOBAL {
        let header = size_of::<DROPFILES>();
        let mut wide: Vec<u16> = Vec::new();
        for path in paths {
            wide.extend(path.encode_utf16());
            wide.push(0);
        }
        wide.push(0);
        let bytes = header + wide.len() * 2;
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes).expect("memoria global");
            let pointer = GlobalLock(handle) as *mut u8;
            assert!(!pointer.is_null());
            let drop_files = DROPFILES {
                pFiles: header as u32,
                pt: POINT { x: 0, y: 0 },
                fNC: false.into(),
                fWide: true.into(),
            };
            std::ptr::write_unaligned(pointer as *mut DROPFILES, drop_files);
            std::ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                pointer.add(header),
                wide.len() * 2,
            );
            let _ = GlobalUnlock(handle);
            handle
        }
    }

    /// Objeto de datos falso con una lista de archivos `CF_HDROP`.
    #[implement(IDataObject)]
    struct FakeDataObject {
        paths: Vec<String>,
    }

    impl IDataObject_Impl for FakeDataObject_Impl {
        fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
            let format = unsafe { *format };
            if format.cfFormat != CF_HDROP.0 {
                return Err(E_NOTIMPL.into());
            }
            let paths: Vec<&str> = self.paths.iter().map(String::as_str).collect();
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 {
                    hGlobal: hdrop_from_paths(&paths),
                },
                pUnkForRelease: core::mem::ManuallyDrop::new(None),
            })
        }

        fn GetDataHere(&self, _format: *const FORMATETC, _medium: *mut STGMEDIUM) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
            let format = unsafe { *format };
            if !self.paths.is_empty()
                && format.cfFormat == CF_HDROP.0
                && format.tymed & TYMED_HGLOBAL.0 as u32 != 0
            {
                HRESULT(0)
            } else {
                E_NOTIMPL
            }
        }

        fn GetCanonicalFormatEtc(
            &self,
            _input: *const FORMATETC,
            _output: *mut FORMATETC,
        ) -> HRESULT {
            E_NOTIMPL
        }

        fn SetData(
            &self,
            _format: *const FORMATETC,
            _medium: *const STGMEDIUM,
            _release: windows::core::BOOL,
        ) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumFormatEtc(&self, _direction: u32) -> Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }

        fn DAdvise(
            &self,
            _format: *const FORMATETC,
            _flags: u32,
            _sink: Ref<windows::Win32::System::Com::IAdviseSink>,
        ) -> Result<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _connection: u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    #[test]
    fn extrae_rutas_de_un_objeto_de_datos_cf_hdrop() {
        let data: IDataObject = FakeDataObject {
            paths: vec!["C:\\carpeta\\uno.txt".into(), "C:\\dos ñandú.png".into()],
        }
        .into();
        assert!(has_files(&data));
        assert_eq!(
            paths_from_data_object(&data),
            vec![
                "C:\\carpeta\\uno.txt".to_string(),
                "C:\\dos ñandú.png".to_string()
            ]
        );
    }

    #[test]
    fn el_destino_ole_emite_enter_over_leave_y_drop() {
        let events = queue();
        let sink = DropSink::new(Arc::clone(&events));
        let target: IDropTarget = WindowDropTarget::new(sink, HWND(std::ptr::null_mut())).into();
        let data: IDataObject = FakeDataObject {
            paths: vec!["C:\\uno.txt".into()],
        }
        .into();
        let point = POINTL { x: 0, y: 0 };
        let mut effect = DROPEFFECT_NONE;

        unsafe {
            target
                .DragEnter(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            assert_eq!(drain(&events), vec![Event::DragEnter]);

            target
                .DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 40, y: 20 }, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            // Sin ventana real el origen es (0, 0) y la escala 1.0.
            assert_eq!(drain(&events), vec![Event::DragOver { x: 40.0, y: 20.0 }]);

            target.DragLeave().unwrap();
            assert_eq!(drain(&events), vec![Event::DragLeave]);

            // Entrar, mover y soltar: la suelta extrae las rutas y libera el medio.
            target
                .DragEnter(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
                .unwrap();
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            assert_eq!(
                drain(&events),
                vec![
                    Event::DragEnter,
                    Event::DropFiles(vec!["C:\\uno.txt".into()])
                ]
            );
        }
    }

    #[test]
    fn objeto_sin_archivos_se_rechaza_sin_eventos() {
        let events = queue();
        let sink = DropSink::new(Arc::clone(&events));
        let target: IDropTarget = WindowDropTarget::new(sink, HWND(std::ptr::null_mut())).into();
        let data: IDataObject = FakeDataObject { paths: vec![] }.into();
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target
                .DragEnter(
                    &data,
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 0, y: 0 },
                    &mut effect,
                )
                .unwrap();
            assert_eq!(effect, DROPEFFECT_NONE);
            let mut effect_over = DROPEFFECT_COPY;
            target
                .DragOver(
                    MODIFIERKEYS_FLAGS(0),
                    POINTL { x: 10, y: 10 },
                    &mut effect_over,
                )
                .unwrap();
            assert_eq!(effect_over, DROPEFFECT_NONE);
            // El objeto vacío no ofrece CF_HDROP.
            assert!(!has_files(&data));
            assert!(paths_from_data_object(&data).is_empty());
            target.DragLeave().unwrap();
        }
        assert!(drain(&events).is_empty());
    }
}
