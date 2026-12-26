mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use common::{Response, TempDir, TestServer, file_response, payload};
use dux_contracts::download::{DownloadFormat, DownloadKind};
use dux_downloads::{DownloadEvent, DownloadState, Engine};

const WAIT: Duration = Duration::from_secs(20);

fn direct_format() -> DownloadFormat {
    DownloadFormat::new("direct", "Archivo", "bin", DownloadKind::File)
}

fn wait_event<F>(
    rx: &Receiver<DownloadEvent>,
    timeout: Duration,
    predicate: F,
) -> Option<DownloadEvent>
where
    F: Fn(&DownloadEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        match rx.recv_timeout(deadline - now) {
            Ok(event) => {
                if predicate(&event) {
                    return Some(event);
                }
            }
            Err(_) => return None,
        }
    }
}

fn part_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .map(|read| {
            read.filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "part"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn concurrencia_uno_respeta_el_orden_de_la_cola() {
    let body = payload(b"", 160 * 1024);
    let expected = body.clone();
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        file_response(req, &handler_body, "application/octet-stream")
            .throttled(8 * 1024, Duration::from_millis(15))
    });
    let tmp = TempDir::new("engine-order");
    let out = tmp.join("out");
    let (engine, rx) = Engine::new(tmp.join("downloads.json"), out.clone(), 1);
    let a = engine.enqueue(&server.url("/a.bin"), direct_format(), None);
    let b = engine.enqueue(&server.url("/b.bin"), direct_format(), None);

    assert_eq!(engine.entry(a).unwrap().state, DownloadState::Running);
    assert_eq!(engine.entry(b).unwrap().state, DownloadState::Queued);

    let mut seen = Vec::new();
    let deadline = Instant::now() + WAIT;
    let mut done = false;
    while Instant::now() < deadline && !done {
        match rx.recv_timeout(WAIT) {
            Ok(event) => {
                if matches!(event, DownloadEvent::Completed { id, .. } if id == b) {
                    done = true;
                }
                seen.push(event);
            }
            Err(_) => break,
        }
    }
    assert!(done, "b no terminó a tiempo");
    let completed_a = seen
        .iter()
        .position(|event| matches!(event, DownloadEvent::Completed { id, .. } if *id == a))
        .expect("falta Completed de a");
    let started_b = seen
        .iter()
        .position(|event| matches!(event, DownloadEvent::Started(id) if *id == b))
        .expect("falta Started de b");
    assert!(
        completed_a < started_b,
        "con concurrencia 1, b no debe arrancar hasta terminar a"
    );
    assert!(
        seen.iter()
            .any(|event| matches!(event, DownloadEvent::Queued(id) if *id == a))
    );
    assert!(
        seen.iter()
            .any(|event| matches!(event, DownloadEvent::Started(id) if *id == a))
    );
    assert!(
        seen.iter()
            .any(|event| matches!(event, DownloadEvent::Progress { id, .. } if *id == a))
    );
    assert!(engine.wait_idle(WAIT));
    assert_eq!(engine.entry(a).unwrap().state, DownloadState::Completed);
    assert_eq!(engine.entry(b).unwrap().state, DownloadState::Completed);
    assert_eq!(std::fs::read(out.join("a.bin")).unwrap(), expected);
    assert_eq!(std::fs::read(out.join("b.bin")).unwrap(), expected);
    assert_eq!(engine.history().len(), 2);
}

#[test]
fn concurrencia_dos_inicia_dos_y_encola_la_tercera() {
    let body = payload(b"", 160 * 1024);
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        // Descarga más lenta para que la tercera entrada siga en cola aunque la máquina cargue.
        file_response(req, &handler_body, "application/octet-stream")
            .throttled(4 * 1024, Duration::from_millis(25))
    });
    let tmp = TempDir::new("engine-conc2");
    let (engine, rx) = Engine::new(tmp.join("descargas.json"), tmp.join("out"), 2);
    assert_eq!(engine.concurrency(), 2);
    let a = engine.enqueue(&server.url("/a.bin"), direct_format(), None);
    let b = engine.enqueue(&server.url("/b.bin"), direct_format(), None);
    let c = engine.enqueue(&server.url("/c.bin"), direct_format(), None);
    assert_eq!(engine.entry(c).unwrap().state, DownloadState::Queued);

    let mut started = Vec::new();
    let mut completed = Vec::new();
    let mut checked_mid = false;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline && completed.len() < 3 {
        match rx.recv_timeout(WAIT) {
            Ok(DownloadEvent::Started(id)) => {
                started.push(id);
                if started.len() == 2 {
                    assert!(
                        completed.is_empty(),
                        "ninguna descarga debería haber terminado antes de arrancar dos"
                    );
                    assert_eq!(engine.entry(c).unwrap().state, DownloadState::Queued);
                    checked_mid = true;
                }
            }
            Ok(DownloadEvent::Completed { id, .. }) => completed.push(id),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    assert!(checked_mid, "no se observaron dos descargas simultáneas");
    assert_eq!(started.len(), 3);
    assert_eq!(completed.len(), 3);
    assert!(started.contains(&a) && started.contains(&b) && started.contains(&c));
    assert!(engine.wait_idle(WAIT));
    for entry in engine.list() {
        assert_eq!(entry.state, DownloadState::Completed);
        assert!(entry.file_path.unwrap().is_file());
    }
}

#[test]
fn pausa_y_reanuda_directo_conservando_el_parcial() {
    let body = payload(b"", 1_500_000);
    let expected_len = body.len() as u64;
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        file_response(req, &handler_body, "application/octet-stream")
            .throttled(16 * 1024, Duration::from_millis(8))
    });
    let tmp = TempDir::new("engine-pause");
    let out = tmp.join("out");
    let (engine, rx) = Engine::new(tmp.join("downloads.json"), out.clone(), 1);
    let id = engine.enqueue(&server.url("/video.bin"), direct_format(), None);
    let progressed = wait_event(&rx, WAIT, |event| {
        matches!(
            event,
            DownloadEvent::Progress { id: event_id, progress }
                if *event_id == id && progress.downloaded_bytes.unwrap_or(0) > 150_000
        )
    });
    assert!(progressed.is_some(), "no llegó progreso suficiente");
    assert!(engine.pause(id));
    assert!(
        wait_event(
            &rx,
            WAIT,
            |event| matches!(event, DownloadEvent::Paused(p) if *p == id)
        )
        .is_some()
    );
    assert!(engine.wait_idle(WAIT), "el hilo debe terminar tras pausar");
    let entry = engine.entry(id).unwrap();
    assert_eq!(entry.state, DownloadState::Paused);
    assert!(entry.error.is_none());
    let part = entry.part_path.clone().expect("part_path recordado");
    assert!(part.is_file());
    let partial_len = std::fs::metadata(&part).unwrap().len();
    assert!(partial_len > 0 && partial_len < expected_len);
    let final_path = out.join("video.bin");
    assert!(!final_path.exists());
    assert!(!engine.pause(id));
    assert_eq!(engine.history().len(), 0);

    server.clear_requests();
    assert!(engine.resume(id));
    assert!(
        wait_event(
            &rx,
            WAIT,
            |event| matches!(event, DownloadEvent::Resumed(r) if *r == id)
        )
        .is_some()
    );
    assert!(engine.wait_idle(WAIT));
    let entry = engine.entry(id).unwrap();
    assert_eq!(entry.state, DownloadState::Completed);
    assert_eq!(entry.file_path.as_deref(), Some(final_path.as_path()));
    assert_eq!(entry.fraction, Some(1.0));
    assert!(entry.error.is_none());
    assert!(entry.part_path.is_none());
    assert_eq!(std::fs::read(&final_path).unwrap(), body);
    assert!(!part.exists());
    let completed = wait_event(
        &rx,
        Duration::from_secs(1),
        |event| matches!(event, DownloadEvent::Completed { id: cid, path } if *cid == id && *path == final_path),
    );
    assert!(completed.is_some());

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let expected_range = format!("bytes={partial_len}-");
    assert_eq!(requests[0].header("range"), Some(expected_range.as_str()));
    assert_eq!(engine.history().len(), 1);
}

#[test]
fn cancelar_en_curso_elimina_el_parcial_y_marca_cancelada() {
    let body = payload(b"", 1_500_000);
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        file_response(req, &handler_body, "application/octet-stream")
            .throttled(16 * 1024, Duration::from_millis(8))
    });
    let tmp = TempDir::new("engine-cancel");
    let out = tmp.join("out");
    let (engine, rx) = Engine::new(tmp.join("downloads.json"), out.clone(), 1);
    let id = engine.enqueue(&server.url("/video.bin"), direct_format(), None);
    assert!(
        wait_event(&rx, WAIT, |event| {
            matches!(
                event,
                DownloadEvent::Progress { id: event_id, progress }
                    if *event_id == id && progress.downloaded_bytes.unwrap_or(0) > 150_000
            )
        })
        .is_some()
    );
    assert!(engine.cancel(id));
    assert!(
        wait_event(
            &rx,
            WAIT,
            |event| matches!(event, DownloadEvent::Cancelled(c) if *c == id)
        )
        .is_some()
    );
    assert!(engine.wait_idle(WAIT));
    let entry = engine.entry(id).unwrap();
    assert_eq!(entry.state, DownloadState::Cancelled);
    assert!(entry.error.is_none());
    assert!(entry.part_path.is_none());
    assert!(entry.file_path.is_none());
    assert!(!out.join("video.bin").exists());
    assert!(part_files(&out).is_empty(), "no debe quedar ningún .part");
    assert!(!engine.cancel(id));
    assert!(!engine.pause(id));
    assert!(!engine.resume(id));
    assert!(engine.remove(id));
    assert!(engine.entry(id).is_none());
}

#[test]
fn pausa_en_cola_no_lanza_la_descarga_hasta_reanudar() {
    let body = payload(b"", 160 * 1024);
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        file_response(req, &handler_body, "application/octet-stream")
            .throttled(8 * 1024, Duration::from_millis(15))
    });
    let tmp = TempDir::new("engine-queue-pause");
    let out = tmp.join("out");
    let (engine, rx) = Engine::new(tmp.join("downloads.json"), out.clone(), 1);
    let a = engine.enqueue(&server.url("/a.bin"), direct_format(), None);
    let b = engine.enqueue(&server.url("/b.bin"), direct_format(), None);
    assert!(engine.pause(b));
    assert!(
        wait_event(
            &rx,
            WAIT,
            |event| matches!(event, DownloadEvent::Paused(p) if *p == b)
        )
        .is_some()
    );
    assert!(engine.wait_idle(WAIT));
    assert_eq!(engine.entry(a).unwrap().state, DownloadState::Completed);
    assert_eq!(engine.entry(b).unwrap().state, DownloadState::Paused);
    let requested: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    assert!(requested.iter().any(|path| path == "/a.bin"));
    assert!(
        !requested.iter().any(|path| path == "/b.bin"),
        "b no debe pedirse mientras está en pausa"
    );
    assert!(!out.join("b.bin").exists());

    assert!(engine.resume(b));
    assert!(engine.wait_idle(WAIT));
    assert_eq!(engine.entry(b).unwrap().state, DownloadState::Completed);
    assert_eq!(std::fs::read(out.join("a.bin")).unwrap(), body);
    assert_eq!(std::fs::read(out.join("b.bin")).unwrap(), body);
}

#[test]
fn fallo_reintento_limpieza_e_historial() {
    let body = payload(b"", 60_000);
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_server = Arc::clone(&attempts);
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        if req.path == "/inestable.bin" {
            let attempt = attempts_server.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                return Response::status(404, "no existe");
            }
            return file_response(req, &handler_body, "application/octet-stream");
        }
        if req.path == "/lento.bin" {
            return file_response(req, &handler_body, "application/octet-stream")
                .throttled(8 * 1024, Duration::from_millis(15));
        }
        Response::status(404, "no existe")
    });
    let tmp = TempDir::new("engine-retry");
    let out = tmp.join("out");
    let (engine, rx) = Engine::new(tmp.join("downloads.json"), out.clone(), 1);

    let id = engine.enqueue(&server.url("/inestable.bin"), direct_format(), None);
    let failed = wait_event(
        &rx,
        WAIT,
        |event| matches!(event, DownloadEvent::Failed { id: fid, .. } if *fid == id),
    );
    match failed {
        Some(DownloadEvent::Failed { error, .. }) => {
            assert!(error.contains("404"), "{error}");
        }
        other => panic!("se esperaba Failed, llegó {other:?}"),
    }
    assert!(engine.wait_idle(WAIT));
    let entry = engine.entry(id).unwrap();
    assert_eq!(entry.state, DownloadState::Failed);
    assert!(entry.error.as_deref().unwrap_or("").contains("404"));
    assert_eq!(engine.history().len(), 1);

    // Reintento: ahora el servidor responde bien.
    assert!(engine.retry(id));
    assert!(
        wait_event(&rx, WAIT, |event| {
            matches!(event, DownloadEvent::Completed { id: cid, .. } if *cid == id)
        })
        .is_some()
    );
    assert!(engine.wait_idle(WAIT));
    let entry = engine.entry(id).unwrap();
    assert_eq!(entry.state, DownloadState::Completed);
    assert!(entry.error.is_none());
    assert_eq!(std::fs::read(out.join("inestable.bin")).unwrap(), body);
    assert!(!engine.retry(id));
    assert!(!engine.pause(id));
    assert!(!engine.cancel(id));

    // Borrar del historial no borra el archivo descargado.
    assert!(engine.remove(id));
    assert!(engine.entry(id).is_none());
    assert!(out.join("inestable.bin").is_file());
    assert_eq!(engine.clear_history(), 0);

    // Descarga lenta: no se puede borrar en curso; en pausa sí, y borra su parcial.
    let slow = engine.enqueue(&server.url("/lento.bin"), direct_format(), None);
    assert!(!engine.remove(slow));
    assert!(
        wait_event(&rx, WAIT, |event| {
            matches!(
                event,
                DownloadEvent::Progress { id: event_id, progress }
                    if *event_id == slow && progress.downloaded_bytes.unwrap_or(0) > 0
            )
        })
        .is_some()
    );
    assert!(engine.pause(slow));
    assert!(engine.wait_idle(WAIT));
    let entry = engine.entry(slow).unwrap();
    assert_eq!(entry.state, DownloadState::Paused);
    let part = entry.part_path.clone().unwrap();
    assert!(part.is_file());
    assert!(engine.remove(slow));
    assert!(!part.exists());
    assert!(engine.entry(slow).is_none());

    // Historial limpio con una entrada terminal.
    let done = engine.enqueue(&server.url("/inestable.bin"), direct_format(), None);
    assert!(engine.wait_idle(WAIT));
    assert_eq!(engine.entry(done).unwrap().state, DownloadState::Completed);
    assert_eq!(engine.clear_history(), 1);
    assert!(engine.list().is_empty());
}

#[test]
fn reinicio_conserva_historial_y_reanuda_lo_interrumpido() {
    let body = payload(b"", 1_200_000);
    let handler_body = body.clone();
    let server = TestServer::start(move |req| {
        file_response(req, &handler_body, "application/octet-stream")
            .throttled(16 * 1024, Duration::from_millis(8))
    });
    let tmp = TempDir::new("engine-restart");
    let store = tmp.join("datos").join("downloads.json");
    let out = tmp.join("out");

    let (id, part_len) = {
        let (engine, rx) = Engine::new(store.clone(), out.clone(), 1);
        let id = engine.enqueue(&server.url("/grande.bin"), direct_format(), None);
        assert!(
            wait_event(&rx, WAIT, |event| {
                matches!(
                    event,
                    DownloadEvent::Progress { id: event_id, progress }
                        if *event_id == id && progress.downloaded_bytes.unwrap_or(0) > 160_000
                )
            })
            .is_some()
        );
        engine.shutdown();
        let entry = engine.entry(id).unwrap();
        assert_eq!(entry.state, DownloadState::Paused);
        let part = entry.part_path.clone().expect("part_path");
        let part_len = std::fs::metadata(&part).unwrap().len();
        assert!(part_len > 0);
        assert!(
            wait_event(&rx, Duration::from_secs(2), |event| {
                matches!(event, DownloadEvent::Paused(p) if *p == id)
            })
            .is_some()
        );
        (id, part_len)
    };
    assert!(store.is_file());
    assert!(!tmp.join("datos").join("downloads.json.tmp").exists());
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&store).unwrap()).unwrap();
    let saved_state = saved["entries"][0]["state"].as_str().unwrap();
    assert_eq!(saved_state, "paused");

    server.clear_requests();
    {
        let (engine, rx) = Engine::new(store.clone(), out.clone(), 1);
        let entry = engine.entry(id).unwrap();
        assert_eq!(entry.state, DownloadState::Paused);
        assert_eq!(
            std::fs::metadata(entry.part_path.as_ref().unwrap())
                .unwrap()
                .len(),
            part_len
        );
        assert!(engine.resume(id));
        assert!(
            wait_event(&rx, WAIT, |event| {
                matches!(event, DownloadEvent::Completed { id: cid, .. } if *cid == id)
            })
            .is_some()
        );
        assert!(engine.wait_idle(WAIT));
        let entry = engine.entry(id).unwrap();
        assert_eq!(entry.state, DownloadState::Completed);
        assert_eq!(entry.title, "grande.bin");
        assert_eq!(std::fs::read(out.join("grande.bin")).unwrap(), body);
        assert!(part_files(&out).is_empty());
        let requests = server.requests();
        let expected_range = format!("bytes={part_len}-");
        assert!(
            requests
                .iter()
                .any(|request| request.header("range") == Some(expected_range.as_str()))
        );
    }

    // El historial completado sobrevive a un nuevo arranque.
    {
        let (engine, _rx) = Engine::new(store.clone(), out.clone(), 1);
        let list = engine.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].state, DownloadState::Completed);
        assert_eq!(
            list[0].file_path.as_deref(),
            Some(out.join("grande.bin").as_path())
        );
        assert_eq!(engine.history().len(), 1);
    }

    // Archivo corrupto: se aparta a `.bad` y el motor arranca vacío con aviso.
    std::fs::write(&store, "{ esto no es json").unwrap();
    let (engine, _rx) = Engine::new(store.clone(), out.clone(), 1);
    assert!(engine.list().is_empty());
    let notice = engine.load_notice().unwrap_or("");
    assert!(notice.contains("corrupto"), "{notice}");
    assert!(tmp.join("datos").join("downloads.json.bad").is_file());
    assert!(!store.exists());
}

#[test]
fn nueva_entrada_en_cola_con_carpeta_por_defecto_y_personalizada() {
    let body = payload(b"", 20_000);
    let handler_body = body.clone();
    let server =
        TestServer::start(move |req| file_response(req, &handler_body, "application/octet-stream"));
    let tmp = TempDir::new("engine-dirs");
    let default_out = tmp.join("por_defecto");
    let custom_out = tmp.join("personalizada");
    let (engine, rx) = Engine::new(tmp.join("downloads.json"), default_out.clone(), 1);
    let a = engine.enqueue(&server.url("/uno.bin"), direct_format(), None);
    let b = engine.enqueue(
        &server.url("/dos.bin"),
        direct_format(),
        Some(custom_out.clone()),
    );
    assert!(engine.wait_idle(WAIT));
    assert!(
        wait_event(&rx, Duration::from_secs(1), |event| {
            matches!(event, DownloadEvent::Completed { id, .. } if *id == a || *id == b)
        })
        .is_some()
    );
    assert!(default_out.join("uno.bin").is_file());
    assert!(
        custom_out.join("dos.bin").is_file(),
        "a={:?} b={:?}",
        engine.entry(a),
        engine.entry(b)
    );
    assert_eq!(
        engine.entry(a).unwrap().file_path.as_deref(),
        Some(default_out.join("uno.bin").as_path())
    );
    assert_eq!(
        engine.entry(b).unwrap().file_path.as_deref(),
        Some(custom_out.join("dos.bin").as_path())
    );
}
