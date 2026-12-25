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
#[path = "../tests/unit/context_tests.rs"]
mod tests;
