use super::*;

/// Recoge eventos hasta que todas las tareas pendientes emitan su evento terminal.
fn collect_until_terminal(receiver: &Receiver<TaskEvent>, pending: &[TaskId]) -> Vec<TaskEvent> {
    let mut remaining = pending.to_vec();
    let mut events = Vec::new();
    while !remaining.is_empty() {
        let event = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("tiempo agotado esperando eventos");
        let id = event.id();
        if !remaining.contains(&id) {
            continue;
        }
        let terminal = is_finished(&event);
        events.push(event);
        if terminal {
            remaining.retain(|value| *value != id);
        }
    }
    events
}

fn is_finished(event: &TaskEvent) -> bool {
    matches!(
        event,
        TaskEvent::Finished { .. } | TaskEvent::Failed { .. } | TaskEvent::Cancelled { .. }
    )
}

#[test]
fn tarea_exitosa_reporta_progreso_y_resumen() {
    let (manager, receiver) = TaskManager::new();
    let id = manager.spawn("test", "Tarea de prueba", |ctx| {
        ctx.progress(0.4, "mitad");
        ctx.progress(1.5, "fin");
        Ok(Some("resumen".into()))
    });
    let events = collect_until_terminal(&receiver, &[id]);
    assert!(matches!(events.first(), Some(TaskEvent::Started { .. })));
    assert!(events.iter().any(|event| matches!(
        event,
        TaskEvent::Progress { fraction: Some(value), message: Some(message), .. }
            if (*value - 0.4).abs() < f32::EPSILON && message == "mitad"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        TaskEvent::Progress { fraction: Some(value), .. } if (*value - 1.0).abs() < f32::EPSILON
    )));
    assert!(matches!(
        events.last(),
        Some(TaskEvent::Finished { summary: Some(summary), .. }) if summary == "resumen"
    ));
    assert!(manager.wait_idle(Duration::from_secs(2)));
    let snapshot = manager.snapshot(id).unwrap();
    assert_eq!(snapshot.state, TaskState::Finished);
    assert_eq!(snapshot.fraction, Some(1.0));
    assert!(manager.active().is_empty());
}

#[test]
fn tarea_fallida_expone_el_error() {
    let (manager, receiver) = TaskManager::new();
    let id = manager.spawn("test", "Falla", |_| Err("boom".into()));
    let events = collect_until_terminal(&receiver, &[id]);
    assert!(matches!(
        events.last(),
        Some(TaskEvent::Failed { error, .. }) if error == "boom"
    ));
    assert!(manager.wait_idle(Duration::from_secs(2)));
    let snapshot = manager.snapshot(id).unwrap();
    assert_eq!(snapshot.state, TaskState::Failed);
    assert_eq!(snapshot.message.as_deref(), Some("boom"));
}

#[test]
fn cancelacion_cooperativa_termina_como_cancelada() {
    let (manager, receiver) = TaskManager::new();
    let id = manager.spawn("test", "Larga", |ctx| {
        while !ctx.is_cancelled() {
            thread::sleep(Duration::from_millis(5));
        }
        Err("cancelada".into())
    });
    assert!(manager.cancel(id));
    let events = collect_until_terminal(&receiver, &[id]);
    assert!(matches!(events.last(), Some(TaskEvent::Cancelled { .. })));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, TaskEvent::Failed { .. }))
    );
    assert!(manager.wait_idle(Duration::from_secs(2)));
    assert_eq!(manager.snapshot(id).unwrap().state, TaskState::Cancelled);
    assert!(!manager.cancel(id));
}

#[test]
fn cancelar_una_tarea_terminada_devuelve_false() {
    let (manager, receiver) = TaskManager::new();
    let id = manager.spawn("test", "Rapida", |_| Ok(None));
    let _ = collect_until_terminal(&receiver, &[id]);
    assert!(!manager.cancel(id));
}

#[test]
fn varias_tareas_concurrentes_conservan_su_orden() {
    let (manager, receiver) = TaskManager::new();
    let mut ids = Vec::new();
    for index in 0..3 {
        ids.push(manager.spawn("test", format!("Tarea {index}"), move |_| {
            thread::sleep(Duration::from_millis(15));
            Ok(Some(format!("fin {index}")))
        }));
    }
    assert!(manager.wait_idle(Duration::from_secs(2)));
    let all = manager.all();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|task| task.state == TaskState::Finished));
    let ids_found: Vec<TaskId> = all.iter().map(|task| task.id).collect();
    assert_eq!(ids_found, ids);
    // Drenar los eventos pendientes para no dejar el canal a medias.
    drop(receiver);
}

#[test]
fn cancel_all_alcanza_a_todas_las_activas() {
    let (manager, receiver) = TaskManager::new();
    let mut ids = Vec::new();
    for index in 0..2 {
        ids.push(manager.spawn("test", format!("Larga {index}"), |ctx| {
            while !ctx.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(None)
        }));
    }
    manager.cancel_all();
    let events = collect_until_terminal(&receiver, &ids);
    for id in &ids {
        assert!(
            events.iter().any(
                |event| matches!(event, TaskEvent::Cancelled { id: event_id } if event_id == id)
            )
        );
    }
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, TaskEvent::Failed { .. }))
    );
    assert!(manager.wait_idle(Duration::from_secs(2)));
}
