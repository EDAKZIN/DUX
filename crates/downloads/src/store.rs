//! Persistencia JSON atómica del historial y la cola.
//!
//! Se reutiliza `dux_core::storage`: escritura en `.tmp` + rename y cuarentena `.bad` si el
//! archivo está corrupto. Al reabrir, las entradas que quedaron `Running` o `Queued` pasan a
//! `Paused`: no se reanuda tráfico de red sin que el usuario lo pida.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use dux_core::storage::{self, LoadStatus, StoreError};

use crate::model::{DownloadEntry, DownloadState};

/// Máximo de entradas terminales (completadas, fallidas o canceladas) que se conservan.
pub const MAX_HISTORY: usize = 200;

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoreFile {
    #[serde(default)]
    entries: Vec<DownloadEntry>,
}

/// Archivo de persistencia del motor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Carga las entradas y las deja listas para el motor.
    /// Devuelve también un aviso legible si el archivo estaba corrupto y se apartó a `.bad`.
    pub fn load(&self) -> (Vec<DownloadEntry>, Option<String>) {
        let result = storage::load_or_recover::<StoreFile>(&self.path);
        let notice = match &result.status {
            LoadStatus::Recovered { backup, error } => Some(format!(
                "historial de descargas corrupto ({error}); apartado en {}",
                backup.display()
            )),
            LoadStatus::Failed { error } => Some(format!(
                "no se pudo leer el historial de descargas: {error}"
            )),
            LoadStatus::Loaded | LoadStatus::Missing => None,
        };
        let mut entries = result.data.entries;
        for entry in &mut entries {
            if matches!(entry.state, DownloadState::Running | DownloadState::Queued) {
                entry.state = DownloadState::Paused;
                entry.speed_bps = None;
            }
        }
        (entries, notice)
    }

    /// Guarda el historial aplicando el límite de entradas terminales.
    pub fn save(&self, entries: &[DownloadEntry]) -> Result<(), StoreError> {
        let kept = prune(entries, MAX_HISTORY);
        storage::save(&self.path, &StoreFile { entries: kept })
    }
}

/// Conserva todas las entradas activas y solo las últimas `max_terminal` terminales.
fn prune(entries: &[DownloadEntry], max_terminal: usize) -> Vec<DownloadEntry> {
    let mut terminal_budget = max_terminal;
    let mut keep = vec![true; entries.len()];
    for (index, entry) in entries.iter().enumerate().rev() {
        if entry.state.is_terminal() {
            if terminal_budget == 0 {
                keep[index] = false;
            } else {
                terminal_budget -= 1;
            }
        }
    }
    entries
        .iter()
        .zip(keep)
        .filter(|(_, keep)| *keep)
        .map(|(entry, _)| entry.clone())
        .collect()
}

#[cfg(test)]
#[path = "../tests/unit/store_tests.rs"]
mod tests;
