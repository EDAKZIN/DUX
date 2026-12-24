//! Tipos de tareas en segundo plano compartidos entre el núcleo y la interfaz.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Identificador estable de una tarea.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TaskId(pub u64);

impl fmt::Display for TaskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Señal cooperativa de cancelación. Se puede clonar y compartir entre hilos.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Canal que recibe el trabajo para informar de su avance.
pub trait Progress: Send + Sync {
    /// Fracción entre 0 y 1, o `None` si no se conoce el avance.
    fn report(&self, fraction: Option<f32>, message: &str);
    fn cancel_token(&self) -> CancelToken;
    fn is_cancelled(&self) -> bool {
        self.cancel_token().is_cancelled()
    }
}

/// Ciclo de vida de una tarea.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Running,
    Paused,
    Finished,
    Failed,
    Cancelled,
}

impl TaskState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            TaskState::Finished | TaskState::Failed | TaskState::Cancelled
        )
    }
}

/// Estado de una tarea tal como lo consume la interfaz.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskSnapshot {
    pub id: TaskId,
    pub title: String,
    pub module: &'static str,
    pub state: TaskState,
    pub fraction: Option<f32>,
    pub message: Option<String>,
}

/// Eventos que emite el gestor de tareas.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskEvent {
    Started {
        id: TaskId,
        title: String,
        module: &'static str,
    },
    Progress {
        id: TaskId,
        fraction: Option<f32>,
        message: Option<String>,
    },
    Finished {
        id: TaskId,
        summary: Option<String>,
    },
    Failed {
        id: TaskId,
        error: String,
    },
    Cancelled {
        id: TaskId,
    },
}

impl TaskEvent {
    pub fn id(&self) -> TaskId {
        match self {
            TaskEvent::Started { id, .. }
            | TaskEvent::Progress { id, .. }
            | TaskEvent::Finished { id, .. }
            | TaskEvent::Failed { id, .. }
            | TaskEvent::Cancelled { id } => *id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_token_se_comparte_entre_clones() {
        let token = CancelToken::new();
        let clone = token.clone();
        assert!(!clone.is_cancelled());
        token.cancel();
        assert!(clone.is_cancelled());
    }

    #[test]
    fn los_estados_terminales_se_reconocen() {
        assert!(!TaskState::Running.is_terminal());
        assert!(TaskState::Cancelled.is_terminal());
        assert!(TaskState::Failed.is_terminal());
        assert!(TaskState::Finished.is_terminal());
    }
}
