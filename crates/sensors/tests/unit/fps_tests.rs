use super::*;

fn header_v2() -> CsvHeader {
    CsvHeader::parse(
        "Application,ProcessID,SwapChainAddress,PresentRuntime,MsBetweenPresents,MsInPresentAPI",
    )
    .expect("cabecera v2")
}

#[test]
fn cabeceras_v1_v2_y_bom() {
    let v2 = header_v2();
    assert_eq!(v2.app, Some(0));
    assert_eq!(v2.pid, Some(1));
    assert_eq!(v2.ms_between, 4);

    let v1 = CsvHeader::parse("Application,ProcessID,MsBetweenPresents").expect("v1");
    assert_eq!(v1.ms_between, 2);

    let con_bom =
        CsvHeader::parse("\u{feff}Application,ProcessID,MsBetweenPresents").expect("bom");
    assert_eq!(con_bom.app, Some(0));

    assert!(CsvHeader::parse("foo,bar,baz").is_none());
    // Sin columna de tiempo entre presents no hay FPS posible.
    assert!(CsvHeader::parse("Application,ProcessID").is_none());
}

#[test]
fn filas_validas_comillas_y_descartes() {
    let header = header_v2();
    let row = parse_csv_row("\"Juego, S.A.\",4321,0x1,D3D11,16.6667,0.12", &header)
        .expect("fila valida");
    assert_eq!(row.app, "Juego, S.A.");
    assert_eq!(row.pid, 4321);
    assert!((row.ms_between - 16.6667).abs() < 1e-9);

    let row = parse_csv_row("app.exe,99,0x1,D3D11,\"8,33\",0.1", &header);
    assert!(
        row.is_none(),
        "coma decimal entrecomillada no es un numero valido"
    );
    assert!(parse_csv_row("app.exe,99,0x1,D3D11,0,0.1", &header).is_none());
    assert!(parse_csv_row("app.exe,99,0x1,D3D11,-5,0.1", &header).is_none());
    assert!(parse_csv_row("app.exe,99,0x1,D3D11,NA,0.1", &header).is_none());
    assert!(parse_csv_row("app.exe,99", &header).is_none());

    // Sin Application ni ProcessID usa valores por defecto.
    let minimo = CsvHeader::parse("MsBetweenPresents").unwrap();
    let row = parse_csv_row("10.0", &minimo).expect("fila minima");
    assert_eq!(row.app, "<unknown>");
    assert_eq!(row.pid, 0);
}

#[test]
fn fps_instantaneo_desde_ms_between() {
    assert_eq!(fps_from_ms(16.0), Some(62.5));
    assert!((fps_from_ms(8.0).unwrap() - 125.0).abs() < 1e-9);
    assert_eq!(fps_from_ms(0.0), None);
    assert_eq!(fps_from_ms(-1.0), None);
    assert_eq!(fps_from_ms(f64::NAN), None);
    assert_eq!(fps_from_ms(f64::INFINITY), None);
}

#[test]
fn tracker_suaviza_en_ventana_de_un_segundo() {
    let mut tracker = FpsTracker::default();
    let frame = |ms| FrameRecord {
        app: "juego.exe".to_string(),
        pid: 10,
        ms_between: ms,
    };
    // 4 fotogramas a 50 FPS (20 ms) en el mismo milisegundo: media 50.
    for _ in 0..4 {
        tracker.push(&frame(20.0), 100);
    }
    assert_eq!(tracker.select(100, None), Some((10, 50.0)));

    // Ventana nueva: un fotograma a 100 FPS (10 ms) 1500 ms después descarta lo viejo.
    tracker.push(&frame(10.0), 1600);
    assert_eq!(tracker.select(1600, None), Some((10, 100.0)));

    // Dos fotogramas más (100 FPS) mantienen la media en 100.
    tracker.push(&frame(10.0), 1610);
    tracker.push(&frame(10.0), 1620);
    let (_, fps) = tracker.select(1620, None).unwrap();
    assert!((fps - 100.0).abs() < 1e-9);

    // Sin fotogramas en más de 1 s la ventana queda vacía.
    assert_eq!(tracker.select(2700, None), None);
    assert_eq!(tracker.push(&frame(0.0), 2700), None);
}

#[test]
fn tracker_prefiere_primer_plano_y_si_no_el_que_mas_presenta() {
    let mut tracker = FpsTracker::default();
    let frame = |pid, app: &str, ms| FrameRecord {
        app: app.to_string(),
        pid,
        ms_between: ms,
    };
    for _ in 0..3 {
        tracker.push(&frame(1, "poco.exe", 20.0), 100);
    }
    for _ in 0..10 {
        tracker.push(&frame(2, "mucho.exe", 10.0), 100);
    }
    // Sin primer plano gana el que más fotogramas tiene (pid 2, 100 FPS).
    assert_eq!(tracker.select(100, None), Some((2, 100.0)));
    // Con primer plano que sí presenta gana ese aunque presente menos.
    assert_eq!(tracker.select(100, Some(1)), Some((1, 50.0)));
    // Un primer plano sin fotogramas cae al que más presenta.
    assert_eq!(tracker.select(100, Some(999)), Some((2, 100.0)));
    // Pasada la ventana no queda ninguno.
    assert_eq!(tracker.select(2000, Some(1)), None);
}

#[test]
fn frescura_de_la_cache() {
    assert_eq!(fresh_fps(-1, 1000, 1000), None);
    assert_eq!(fresh_fps(1234, u64::MAX, 1000), None);
    assert_eq!(fresh_fps(1234, 1000, 1000), Some(12.34));
    assert_eq!(fresh_fps(1234, 1000, 4000), Some(12.34));
    assert_eq!(fresh_fps(1234, 1000, 4001), None);
    // Un reloj que retrocede no invalida el dato.
    assert_eq!(fresh_fps(1234, 5000, 4000), Some(12.34));
}

#[test]
fn argumentos_de_presentmon_sin_elevacion() {
    assert!(FPS_ARGS.contains(&"--output_stdout"));
    assert!(FPS_ARGS.contains(&"--no_console_stats"));
    assert!(FPS_ARGS.contains(&"--exclude_dropped"));
    assert!(FPS_ARGS.contains(&"--session_name"));
    assert!(FPS_ARGS.contains(&FPS_SESSION_NAME));
    assert!(FPS_ARGS.contains(&"--stop_existing_session"));
    // Nunca debe pedir UAC ni cerrarse por procesos ajenos.
    assert!(!FPS_ARGS.contains(&"--restart_as_admin"));
    assert!(!FPS_ARGS.contains(&"--terminate_on_proc_exit"));
    assert!(!FPS_ARGS.contains(&"--hotkey"));
}

#[test]
fn error_de_arranque_conserva_el_mensaje() {
    let real =
        "warning: hace falta elevar\n\nerror: failed to start trace session: access denied.\n";
    let message = format_startup_error("PresentMon", real, Some(6));
    assert!(message.contains("failed to start trace session: access denied."));
    assert!(message.starts_with("PresentMon no pudo iniciar la captura:"));
    assert!(format_startup_error("PresentMon", "  \n", Some(6)).contains("6"));
    assert!(!format_startup_error("PresentMon", "", None).is_empty());
    let fv = format_startup_error("FrameView", "FvSDK_Initialize fallo (0x00000007)", Some(4));
    assert!(fv.starts_with("FrameView no pudo iniciar la captura:"));
    assert!(fv.contains("0x00000007"));
}

#[test]
fn ruta_de_presentmon_en_vendor() {
    if let Some(path) = presentmon_path() {
        assert!(path.is_file());
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(FPS_SIDECAR_EXE)
        );
        assert_eq!(
            path.parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str()),
            Some(FPS_SIDECAR_DIR)
        );
    }
    assert!(!fps_capture_running());
}

#[test]
fn ruta_del_sidecar_frameview_en_vendor() {
    if let Some(path) = frameview_path() {
        assert!(path.is_file());
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(FPS_FRAMEVIEW_EXE)
        );
        assert_eq!(
            path.parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str()),
            Some(FPS_FRAMEVIEW_DIR)
        );
    }
    assert!(!fps_capture_running());
}

#[test]
fn parseo_de_lineas_de_frameview() {
    assert_eq!(parse_frameview_line("ready"), Some(FvLine::Ready));
    assert_eq!(parse_frameview_line("tick\r"), Some(FvLine::Tick));
    assert_eq!(parse_frameview_line(""), None);
    assert_eq!(parse_frameview_line("# comentario"), None);
    assert_eq!(parse_frameview_line("otra,casa"), None);
    assert_eq!(parse_frameview_line("tick,1"), None);

    let row = parse_frameview_line("fps,19088,opera.exe,144.010,48.000,47.990,0.580\r\n")
        .expect("fila válida");
    assert_eq!(
        row,
        FvLine::Row(FvSample {
            pid: 19088,
            name: "opera.exe".to_string(),
            fps: 144.010,
            low1_fps: 48.0,
            p99_fps: 47.99,
            latency_ms: 0.58,
        })
    );

    // Centinela 9999 del SDK, fps no positivos o no finitos y campos de más.
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,9999.000,0.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,0.000,0.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,-1.000,0.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,NaN,0.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,0,juego.exe,60.000,0.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,,60.000,0.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,60.000,0.000,0.000"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,60.000,0.000,0.000,0.000,extra"),
        None
    );
    assert_eq!(
        parse_frameview_line("fps,20560,juego.exe,60.000,abc,0.000,0.000"),
        None
    );
}

fn fv_sample(pid: u32, name: &str, fps: f64) -> FvSample {
    FvSample {
        pid,
        name: name.to_string(),
        fps,
        low1_fps: fps * 0.8,
        p99_fps: fps * 0.9,
        latency_ms: 0.5,
    }
}

#[test]
fn frameview_prefiere_primer_plano_y_si_no_el_de_mas_fps() {
    let mut tracker = FvTracker::default();
    assert!(tracker.push(fv_sample(100, "opera.exe", 144.0), 1000, 999));
    assert!(tracker.push(fv_sample(200, "juego.exe", 60.0), 1000, 999));
    assert!(tracker.push(fv_sample(300, "fondo.exe", 30.0), 1000, 999));

    // Con primer plano con datos gana ese aunque no sea el de más FPS.
    let sel = tracker.select(1000, Some(200)).expect("selección");
    assert_eq!(sel.pid, 200);
    assert_eq!(sel.fps, 60.0);
    assert!((sel.low1_fps - 48.0).abs() < 1e-9);
    assert!((sel.p99_fps - 54.0).abs() < 1e-9);
    assert!((sel.latency_ms - 0.5).abs() < 1e-9);

    // Primer plano sin datos (p. ej. Bloc de notas): gana el de más FPS.
    let sel = tracker.select(1000, Some(404)).expect("selección");
    assert_eq!(sel.pid, 100);
    assert_eq!(sel.fps, 144.0);
    assert_eq!(tracker.select(1000, None).map(|s| s.pid), Some(100));
}

#[test]
fn frameview_ignora_dwm_propio_dux_y_centinela() {
    let mut tracker = FvTracker::default();
    // Nombres excluidos y PID propio (DUX/sidecar): no entran.
    assert!(!tracker.push(fv_sample(10, "dwm.exe", 144.0), 1000, 999));
    assert!(!tracker.push(fv_sample(11, "DWM.EXE", 144.0), 1000, 999));
    assert!(!tracker.push(fv_sample(12, "DUX.exe", 60.0), 1000, 999));
    assert!(!tracker.push(fv_sample(13, "fv-fps.exe", 200.0), 1000, 999));
    assert!(!tracker.push(fv_sample(999, "dux.exe", 100.0), 1000, 999));
    // Valores fuera de rango: centinela 9999, cero, negativo, NaN/infinito.
    assert!(!tracker.push(fv_sample(20, "juego.exe", 9999.0), 1000, 999));
    assert!(!tracker.push(fv_sample(21, "juego.exe", 0.0), 1000, 999));
    assert!(!tracker.push(fv_sample(22, "juego.exe", -5.0), 1000, 999));
    assert!(!tracker.push(fv_sample(23, "juego.exe", f64::NAN), 1000, 999));
    assert!(!tracker.push(fv_sample(24, "juego.exe", f64::INFINITY), 1000, 999));
    assert!(tracker.select(1000, None).is_none());

    // Un candidato válido sí se elige.
    assert!(tracker.push(fv_sample(30, "juego.exe", 75.0), 1000, 999));
    let sel = tracker.select(1000, None).expect("selección");
    assert_eq!(sel.pid, 30);
    assert_eq!(sel.fps, 75.0);
}

#[test]
fn frameview_caduca_candidatos_sin_filas_nuevas() {
    let mut tracker = FvTracker::default();
    assert!(tracker.push(fv_sample(100, "opera.exe", 144.0), 1000, 999));
    assert!(tracker.push(fv_sample(200, "juego.exe", 60.0), 1000, 999));
    // Dentro del TTL (1200 ms) siguen válidos: el primer plano con datos gana.
    assert_eq!(tracker.select(2100, Some(200)).map(|s| s.pid), Some(200));
    // Opera renueva su fila; el juego (primer plano) deja de emitir.
    assert!(tracker.push(fv_sample(100, "opera.exe", 144.0), 2100, 999));
    // Al pasar el TTL del juego, se cae y gana el de más FPS (Opera).
    assert_eq!(tracker.select(2201, Some(200)).map(|s| s.pid), Some(100));
    // El juego vuelve a emitir; Opera sigue fresca y con más FPS.
    assert!(tracker.push(fv_sample(200, "juego.exe", 61.0), 2300, 999));
    assert_eq!(tracker.select(2300, None).map(|s| s.pid), Some(100));
    // Opera caduca antes (3400 - 2100 = 1300 > 1200) y queda el juego, aún fresco (1100 ms).
    assert_eq!(tracker.select(3400, None).map(|s| s.pid), Some(200));
    // Sin nadie fresco (3501 - 2300 = 1201 > 1200), no hay selección.
    assert!(tracker.select(3501, None).is_none());
}

#[test]
fn disponibilidad_frameview_y_seleccion_de_backend() {
    // Disponible: sidecar, servicio habilitado (auto=2, demand=3, etc.) y DLL.
    assert!(frameview_available_with(true, Some(3), true));
    assert!(frameview_available_with(true, Some(2), true));
    // Falta sidecar, DLL o servicio; o servicio deshabilitado (Start=4).
    assert!(!frameview_available_with(false, Some(3), true));
    assert!(!frameview_available_with(true, None, true));
    assert!(!frameview_available_with(true, Some(3), false));
    assert!(!frameview_available_with(true, Some(4), true));

    // FrameView es primario; PresentMon es respaldo; sin ninguno no hay backend.
    assert_eq!(select_backend(true, true), Some(FpsBackend::FrameView));
    assert_eq!(select_backend(false, true), Some(FpsBackend::PresentMon));
    assert_eq!(select_backend(true, false), Some(FpsBackend::FrameView));
    assert_eq!(select_backend(false, false), None);

    assert_eq!(FpsBackend::FrameView.as_str(), "frameview");
    assert_eq!(FpsBackend::PresentMon.as_str(), "presentmon");
    // Sin captura activa no hay backend.
    assert_eq!(fps_backend(), None);
}

#[test]
#[ignore = "ejecuta el sidecar FrameView real y arranca FvSvc; sin NVIDIA App falla"]
fn frameview_real_sin_elevar() {
    use dux_contracts::metrics::{MetricKind, MetricsProvider};

    match start_fps_capture() {
        Ok(()) => {
            let backend = fps_backend();
            println!("backend activo: {backend:?}");
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline && cached_fps().is_none() {
                thread::sleep(Duration::from_millis(100));
            }
            let observed = cached_fps();
            let sensors = crate::WindowsSensors::new().ok();
            let sampled_fps = sensors.as_ref().and_then(|sensors| {
                sensors
                    .sample()
                    .into_iter()
                    .find(|sample| sample.kind == MetricKind::Fps)
                    .and_then(|sample| sample.value)
            });
            println!(
                "captura activa={} fps={:?} sample(Fps)={:?} backend={:?}",
                fps_capture_running(),
                observed,
                sampled_fps,
                fps_backend()
            );
            stop_fps_capture();
            assert!(!fps_capture_running());
            assert_eq!(fps_backend(), None);
            assert_eq!(cached_fps(), None);
            if backend == Some(FpsBackend::FrameView) {
                // Si había algún proceso presentando, el FPS debe estar en rango razonable.
                if let Some(fps) = observed {
                    assert!(fps.is_finite() && fps > 0.0);
                    if let Some(sampled) = sampled_fps {
                        // El sidecar publica cada ~400 ms: entre ambas lecturas puede caer un tick.
                        assert!(sampled.is_finite() && sampled > 0.0);
                    }
                }
            }
        }
        Err(error) => {
            println!("FrameView no disponible: {error}");
            assert!(!fps_capture_running());
            assert_eq!(fps_backend(), None);
        }
    }
}

#[test]
#[ignore = "ejecuta PresentMon real; sin administrador se espera el error de acceso denegado"]
fn presentmon_real_sin_elevar() {
    // Se prueba el arranque de PresentMon directamente, sin pasar por FrameView.
    match start_presentmon() {
        Ok(capture) => {
            RUNNING.store(true, Ordering::SeqCst);
            store_backend(Some(FpsBackend::PresentMon));
            println!("PresentMon arranco; esperando 2.5 s...");
            thread::sleep(Duration::from_millis(2500));
            println!(
                "captura activa={} fps={:?} backend={:?}",
                fps_capture_running(),
                cached_fps(),
                fps_backend()
            );
            finish_capture(capture);
            RUNNING.store(false, Ordering::SeqCst);
            store_backend(None);
            assert!(!fps_capture_running());
            assert_eq!(cached_fps(), None);
        }
        Err(error) => {
            println!("PresentMon sin elevar devolvio error: {error}");
            assert!(!fps_capture_running());
            assert_eq!(cached_fps(), None);
        }
    }
}
