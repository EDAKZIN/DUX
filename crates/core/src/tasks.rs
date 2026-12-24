//! Gestor de tareas en segundo plano con progreso, cancelación y eventos.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use dux_contracts::task::{CancelToken, Progress, TaskEvent, TaskId, TaskSnapshot, TaskState};

/// Resultado de una tarea: resumen opcional o mensaje de error.
pub type TaskOutcome = Result<Option<String>, String>;

struct State {
    next_id: u64,
    active: usize,
    tasks: HashMap<TaskId, TaskRecord>,
}

struct TaskRecord {
    snapshot: TaskSnapshot,
    token: CancelToken,
}

struct Inner {
    state: Mutex<State>,
    idle: Condvar,
    events: Mutex<Sender<TaskEvent>>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn emit(&self, event: TaskEvent) {
        let sender = self
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = sender.send(event);
    }
}

/// Contexto que recibe el trabajo para informar de su avance y consultar la cancelación.
#[derive(Clone)]
pub struct TaskContext {
    id: TaskId,
    inner: Arc<Inner>,
    token: CancelToken,
}

impl TaskContext {
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// Informa del avance (0..=1) y un mensaje opcional.
    pub fn progress(&self, fraction: f32, message: &str) {
        self.report(Some(fraction), message);
    }

    /// Informa de actividad sin fracción conocida.
    pub fn progress_indeterminate(&self, message: &str) {
        self.report(None, message);
    }

    pub fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }

    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }
}

impl Progress for TaskContext {
    fn report(&self, fraction: Option<f32>, message: &str) {
        let fraction = fraction.map(|value| value.clamp(0.0, 1.0));
        let message = if message.is_empty() {
            None
        } else {
            Some(message.to_string())
        };
        if self.token.is_cancelled() {
            return;
        }
        {
            let mut state = self.inner.lock();
            let Some(record) = state.tasks.get_mut(&self.id) else {
                return;
            };
            if record.snapshot.state.is_terminal() {
                return;
            }
            if let Some(value) = fraction {
                record.snapshot.fraction = Some(value);
            }
            if let Some(text) = &message {
                record.snapshot.message = Some(text.clone());
            }
        }
        self.inner.emit(TaskEvent::Progress {
            id: self.id,
            fraction,
            message,
        });
    }

    fn cancel_token(&self) -> CancelToken {
        self.token.clone()
    }
}

/// Gestiona tareas en hilos propios. Las tareas siguen vivas aunque el panel que las lanzó se cierre.
#[derive(Clone)]
pub struct TaskManager {
    inner: Arc<Inner>,
}

impl TaskManager {
    /// Crea el gestor y el receptor de eventos que la interfaz debe drenar.
    pub fn new() -> (Self, Receiver<TaskEvent>) {
        let (sender, receiver) = mpsc::channel();
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                next_id: 1,
                active: 0,
                tasks: HashMap::new(),
            }),
            idle: Condvar::new(),
            events: Mutex::new(sender),
        });
        (Self { inner }, receiver)
    }

    /// Lanza una tarea y devuelve su identificador.
    pub fn spawn<F>(&self, module: &'static str, title: impl Into<String>, job: F) -> TaskId
    where
        F: FnOnce(TaskContext) -> TaskOutcome + Send + 'static,
    {
        let title = title.into();
        let token = CancelToken::new();
        let id = {
            let mut state = self.inner.lock();
            let id = TaskId(state.next_id);
            state.next_id += 1;
            state.active += 1;
            state.tasks.insert(
                id,
                TaskRecord {
                    token: token.clone(),
                    snapshot: TaskSnapshot {
                        id,
                        title: title.clone(),
                        module,
                        state: TaskState::Running,
                        fraction: None,
                        message: None,
                    },
                },
            );
            id
        };
        self.inner.emit(TaskEvent::Started { id, title, module });

        let context = TaskContext {
            id,
            inner: Arc::clone(&self.inner),
            token: token.clone(),
        };
        let inner = Arc::clone(&self.inner);
        let thread_token = token.clone();
        let spawned = thread::Builder::new()
            .name(format!("dux-task-{id}"))
            .spawn(move || {
                let outcome = job(context);
                finish(&inner, id, &thread_token, outcome);
            });
        if let Err(error) = spawned {
            finish(
                &self.inner,
                id,
                &token,
                Err(format!("no se pudo iniciar el hilo de la tarea: {error}")),
            );
        }
        id
    }

    /// Pide la cancelación de una tarea activa. Devuelve `false` si ya terminó o no existe.
    pub fn cancel(&self, id: TaskId) -> bool {
        let state = self.inner.lock();
        match state.tasks.get(&id) {
            Some(record) if !record.snapshot.state.is_terminal() => {
                record.token.cancel();
                true
            }
            _ => false,
        }
    }

    /// Pide la cancelación de todas las tareas activas.
    pub fn cancel_all(&self) {
        let state = self.inner.lock();
        for record in state.tasks.values() {
            if !record.snapshot.state.is_terminal() {
                record.token.cancel();
            }
        }
    }

    pub fn snapshot(&self, id: TaskId) -> Option<TaskSnapshot> {
        self.inner
            .lock()
            .tasks
            .get(&id)
            .map(|record| record.snapshot.clone())
    }

    /// Todas las tareas conocidas, ordenadas por id.
    pub fn all(&self) -> Vec<TaskSnapshot> {
        let mut tasks: Vec<TaskSnapshot> = self
            .inner
            .lock()
            .tasks
            .values()
            .map(|record| record.snapshot.clone())
            .collect();
        tasks.sort_by_key(|task| task.id);
        tasks
    }

    /// Solo las tareas que aún no han terminado.
    pub fn active(&self) -> Vec<TaskSnapshot> {
        self.all()
            .into_iter()
            .filter(|task| !task.state.is_terminal())
            .collect()
    }

    /// Espera hasta que no quede ninguna tarea activa o venza el tiempo límite.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let mut state = self.inner.lock();
        let deadline = Instant::now() + timeout;
        loop {
            if state.active == 0 {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _) = self
                .inner
                .idle
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = guard;
        }
    }
}

fn finish(inner: &Arc<Inner>, id: TaskId, token: &CancelToken, outcome: TaskOutcome) {
    let (state_value, event, message) = if token.is_cancelled() {
        (TaskState::Cancelled, TaskEvent::Cancelled { id }, None)
    } else {
        match outcome {
            Ok(summary) => (
                TaskState::Finished,
                TaskEvent::Finished {
                    id,
                    summary: summary.clone(),
                },
                summary,
            ),
            Err(error) => (
                TaskState::Failed,
                TaskEvent::Failed {
                    id,
                    error: error.clone(),
                },
                Some(error),
            ),
        }
    };

    {
        let mut state = inner.lock();
        if let Some(record) = state.tasks.get_mut(&id) {
            record.snapshot.state = state_value;
            if state_value == TaskState::Finished {
                record.snapshot.fraction = Some(1.0);
            }
            if message.is_some() {
                record.snapshot.message = message;
            }
        }
        state.active = state.active.saturating_sub(1);
    }
    inner.idle.notify_all();
    inner.emit(event);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recoge eventos hasta que todas las tareas pendientes emitan su evento terminal.
    fn collect_until_terminal(
        receiver: &Receiver<TaskEvent>,
        pending: &[TaskId],
    ) -> Vec<TaskEvent> {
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
            assert!(events.iter().any(
                |event| matches!(event, TaskEvent::Cancelled { id: event_id } if event_id == id)
            ));
        }
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, TaskEvent::Failed { .. }))
        );
        assert!(manager.wait_idle(Duration::from_secs(2)));
    }
}
