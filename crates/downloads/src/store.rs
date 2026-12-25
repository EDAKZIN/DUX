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
mod tests {
    use super::*;
    use crate::model::DownloadId;
    use chrono::Utc;
    use dux_contracts::download::{DownloadFormat, DownloadKind};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-downloads-store-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(id: u64, state: DownloadState) -> DownloadEntry {
        let format = DownloadFormat::new("direct", "Archivo", "bin", DownloadKind::File);
        let mut entry = DownloadEntry::new(
            DownloadId(id),
            format!("https://ejemplo.test/{id}.bin"),
            &format,
            PathBuf::from(r"C:\descargas"),
            "direct",
            format!("{id}.bin"),
        );
        entry.state = state;
        entry
    }

    #[test]
    fn guarda_y_recupera_entradas() {
        let dir = temp_dir("roundtrip");
        let store = Store::new(dir.join("downloads.json"));
        let entries = vec![
            entry(1, DownloadState::Completed),
            entry(2, DownloadState::Running),
            entry(3, DownloadState::Queued),
            entry(4, DownloadState::Paused),
            entry(5, DownloadState::Failed),
        ];
        store.save(&entries).unwrap();
        let (loaded, notice) = store.load();
        assert!(notice.is_none());
        assert_eq!(loaded.len(), 5);
        // Las interrumpidas pasan a pausa; el resto conserva su estado.
        assert_eq!(loaded[1].state, DownloadState::Paused);
        assert_eq!(loaded[2].state, DownloadState::Paused);
        assert_eq!(loaded[3].state, DownloadState::Paused);
        assert_eq!(loaded[0].state, DownloadState::Completed);
        assert_eq!(loaded[4].state, DownloadState::Failed);
        assert!(!dir.join("downloads.json.tmp").exists());
    }

    #[test]
    fn archivo_corrupto_se_aparta_a_bad() {
        let dir = temp_dir("corrupto");
        let path = dir.join("downloads.json");
        fs::write(&path, "{ esto no es json").unwrap();
        let store = Store::new(&path);
        let (loaded, notice) = store.load();
        assert!(loaded.is_empty());
        assert!(notice.unwrap().contains("corrupto"));
        assert!(dir.join("downloads.json.bad").exists());
        assert!(!path.exists());
    }

    #[test]
    fn archivo_ausente_devuelve_vacio() {
        let dir = temp_dir("ausente");
        let store = Store::new(dir.join("downloads.json"));
        let (loaded, notice) = store.load();
        assert!(loaded.is_empty());
        assert!(notice.is_none());
    }

    #[test]
    fn recorta_solo_las_terminales_mas_antiguas() {
        let dir = temp_dir("recorte");
        let store = Store::new(dir.join("downloads.json"));
        let mut entries = vec![
            entry(1, DownloadState::Paused),
            entry(2, DownloadState::Completed),
        ];
        for id in 3..=(MAX_HISTORY as u64 + 10) {
            entries.push(entry(id, DownloadState::Completed));
        }
        entries.push(entry(999, DownloadState::Paused));
        store.save(&entries).unwrap();
        let (loaded, _) = store.load();
        let terminal_count = loaded
            .iter()
            .filter(|e| e.state == DownloadState::Completed)
            .count();
        assert_eq!(terminal_count, MAX_HISTORY);
        assert!(loaded.iter().any(|e| e.id == DownloadId(1)));
        assert!(loaded.iter().any(|e| e.id == DownloadId(999)));
        assert!(!loaded.iter().any(|e| e.id == DownloadId(2)));
        let last_terminal = loaded
            .iter()
            .filter(|e| e.state == DownloadState::Completed)
            .map(|e| e.id.0)
            .max()
            .unwrap();
        assert_eq!(last_terminal, MAX_HISTORY as u64 + 10);
    }

    #[test]
    fn prune_mantiene_orden_relativo() {
        let entries = vec![
            entry(1, DownloadState::Completed),
            entry(2, DownloadState::Paused),
            entry(3, DownloadState::Completed),
            entry(4, DownloadState::Failed),
        ];
        let pruned = prune(&entries, 2);
        let ids: Vec<u64> = pruned.iter().map(|e| e.id.0).collect();
        assert_eq!(ids, vec![2, 3, 4]);
        let _ = Utc::now();
    }
}
