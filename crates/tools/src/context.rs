//! Contextos de ejecución de herramientas: pruebas sueltas y tareas reales del TaskManager.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dux_contracts::task::{CancelToken, Progress};
use dux_contracts::tool::ToolRunContext;
use dux_core::TaskContext;

/// Avance registrado por `SimpleContext`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressEvent {
    pub fraction: Option<f32>,
    pub message: String,
}

/// Contexto mínimo sin TaskManager: guarda los avances en memoria para poder comprobarlos.
pub struct SimpleContext {
    work_dir: PathBuf,
    token: CancelToken,
    events: Mutex<Vec<ProgressEvent>>,
}

impl SimpleContext {
    pub fn new(work_dir: impl Into<PathBuf>) -> Self {
        Self {
            work_dir: work_dir.into(),
            token: CancelToken::new(),
            events: Mutex::new(Vec::new()),
        }
    }

    /// Copia del token de cancelación para poder cancelar desde fuera.
    pub fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }

    /// Avances recibidos hasta ahora, en orden.
    pub fn events(&self) -> Vec<ProgressEvent> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl Progress for SimpleContext {
    fn report(&self, fraction: Option<f32>, message: &str) {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(ProgressEvent {
                fraction: fraction.map(|value| value.clamp(0.0, 1.0)),
                message: message.to_string(),
            });
    }

    fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }
}

impl ToolRunContext for SimpleContext {
    fn work_dir(&self) -> &Path {
        &self.work_dir
    }
}

/// Contexto respaldado por una tarea real: el avance y la cancelación viven en su `TaskContext`.
pub struct LocalContext {
    task: TaskContext,
    work_dir: PathBuf,
}

impl LocalContext {
    pub fn new(task: TaskContext, work_dir: impl Into<PathBuf>) -> Self {
        Self {
            task,
            work_dir: work_dir.into(),
        }
    }

    /// Tarea subyacente, por si el motor necesita consultar su id o estado.
    pub fn task(&self) -> &TaskContext {
        &self.task
    }
}

impl Progress for LocalContext {
    fn report(&self, fraction: Option<f32>, message: &str) {
        self.task.report(fraction, message);
    }

    fn cancel_token(&self) -> CancelToken {
        self.task.cancel_token()
    }
}

impl ToolRunContext for LocalContext {
    fn work_dir(&self) -> &Path {
        &self.work_dir
    }
}

#[cfg(test)]
mod tests {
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
}
