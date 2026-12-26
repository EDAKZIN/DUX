//! Persistencia de `extras.json`: accesos directos, recordatorios y caché de red.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::network::NetworkInfo;

/// Acceso directo: nombre visible y destino (ruta, URL o aplicación).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    pub name: String,
    pub target: String,
}

/// Recordatorio rápido con vencimiento en segundos Unix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminder {
    pub text: String,
    pub deadline_unix: i64,
}

/// Contenido de `extras.json`; los campos ausentes toman valores vacíos.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtrasStore {
    pub shortcuts: Vec<Shortcut>,
    pub reminders: Vec<Reminder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkInfo>,
}

/// Lee `extras.json`; si no existe o está corrupto devuelve un almacén vacío.
pub fn load_store(path: &Path) -> ExtrasStore {
    let Ok(text) = fs::read_to_string(path) else {
        return ExtrasStore::default();
    };
    let mut store: ExtrasStore = serde_json::from_str(&text).unwrap_or_default();
    store
        .shortcuts
        .retain(|shortcut| !shortcut.name.trim().is_empty() && !shortcut.target.trim().is_empty());
    store
        .reminders
        .retain(|reminder| reminder.deadline_unix > 0);
    store
        .reminders
        .sort_by_key(|reminder| reminder.deadline_unix);
    store
}

/// Guarda `extras.json` de forma atómica; devuelve si se escribió.
pub fn save_store(path: &Path, store: &ExtrasStore) -> bool {
    let Ok(body) = serde_json::to_string_pretty(store) else {
        return false;
    };
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    let mut tmp_name = path.as_os_str().to_os_string();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);
    if fs::write(&tmp, body.as_bytes()).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

#[cfg(test)]
#[path = "../tests/unit/store_tests.rs"]
mod tests;
