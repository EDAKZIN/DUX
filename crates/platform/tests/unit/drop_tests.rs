use super::*;
use windows::Win32::Foundation::{E_NOTIMPL, POINT, POINTL};
use windows::Win32::System::Com::{IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM_0};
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

    fn GetCanonicalFormatEtc(&self, _input: *const FORMATETC, _output: *mut FORMATETC) -> HRESULT {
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
