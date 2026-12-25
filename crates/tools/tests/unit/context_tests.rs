use std::sync::mpsc;
use std::time::Duration;

use dux_contracts::task::TaskEvent;
use dux_core::TaskManager;

use super::*;

#[test]
fn simple_context_registra_avances_y_propaga_cancelacion() {
    let ctx = SimpleContext::new(std::env::temp_dir());
    assert_eq!(ctx.work_dir(), std::env::temp_dir().as_path());
    assert!(!ctx.is_cancelled());
    ctx.progress(1.5, "mitad");
    ctx.progress_indeterminate("esperando");
    let events = ctx.events();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].fraction, Some(1.0));
    assert_eq!(events[0].message, "mitad");
    assert_eq!(events[1].fraction, None);
    assert_eq!(events[1].message, "esperando");

    let token = ctx.cancel_token();
    token.cancel();
    assert!(ctx.is_cancelled());
}

#[test]
fn local_context_delega_en_la_tarea() {
    let (manager, receiver) = TaskManager::new();
    let (tx, rx) = mpsc::channel();
    let id = manager.spawn("tools", "Prueba", move |task| {
        let ctx = LocalContext::new(task, "C:/dux");
        assert_eq!(ctx.work_dir(), Path::new("C:/dux"));
        assert_eq!(ctx.task().id().0, 1);
        ctx.progress(0.25, "cuarto");
        let _ = tx.send(());
        while !ctx.is_cancelled() {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(None)
    });
    rx.recv_timeout(Duration::from_secs(2))
        .expect("contexto creado");
    loop {
        match receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("evento")
        {
            TaskEvent::Progress {
                id: event_id,
                fraction,
                message,
            } if event_id == id => {
                assert_eq!(fraction, Some(0.25));
                assert_eq!(message.as_deref(), Some("cuarto"));
                break;
            }
            TaskEvent::Started { .. } | TaskEvent::Progress { .. } => continue,
            other => panic!("evento inesperado: {other:?}"),
        }
    }
    assert!(manager.cancel(id));
    assert!(manager.wait_idle(Duration::from_secs(2)));
}
