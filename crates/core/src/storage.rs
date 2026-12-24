//! Almacenamiento JSON atómico con cuarentena de archivos corruptos.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

#[derive(Debug)]
pub enum StoreError {
    Io { path: PathBuf, source: io::Error },
    Format { path: PathBuf, message: String },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io { path, source } => {
                write!(f, "error de E/S en {}: {source}", path.display())
            }
            StoreError::Format { path, message } => {
                write!(f, "JSON invalido en {}: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for StoreError {}

/// Resultado de una carga tolerante a fallos. Siempre entrega datos utilizables.
#[derive(Debug)]
pub struct LoadResult<T> {
    pub data: T,
    pub status: LoadStatus,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoadStatus {
    Loaded,
    Missing,
    Recovered { backup: PathBuf, error: String },
    Failed { error: String },
}

impl<T> LoadResult<T> {
    pub fn error(&self) -> Option<String> {
        match &self.status {
            LoadStatus::Recovered { error, .. } | LoadStatus::Failed { error } => {
                Some(error.clone())
            }
            _ => None,
        }
    }
}

fn io_error(path: &Path, source: io::Error) -> StoreError {
    StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Carga un JSON. Devuelve `None` si el archivo no existe.
pub fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StoreError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(path, error)),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| StoreError::Format {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
}

/// Carga un JSON y, si está corrupto, mueve el archivo a `.bad` y devuelve el valor por defecto.
pub fn load_or_recover<T: DeserializeOwned + Default>(path: &Path) -> LoadResult<T> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return LoadResult {
                data: T::default(),
                status: LoadStatus::Missing,
            };
        }
        Err(error) => {
            return LoadResult {
                data: T::default(),
                status: LoadStatus::Failed {
                    error: error.to_string(),
                },
            };
        }
    };

    match serde_json::from_str::<T>(&text) {
        Ok(data) => LoadResult {
            data,
            status: LoadStatus::Loaded,
        },
        Err(error) => {
            let backup = quarantine_path(path);
            if let Err(rename_error) = quarantine(path, &backup) {
                return LoadResult {
                    data: T::default(),
                    status: LoadStatus::Failed {
                        error: format!(
                            "{error}; tampoco se pudo apartar el archivo: {rename_error}"
                        ),
                    },
                };
            }
            LoadResult {
                data: T::default(),
                status: LoadStatus::Recovered {
                    backup,
                    error: error.to_string(),
                },
            }
        }
    }
}

/// Ruta del archivo de cuarentena: `nombre.json` -> `nombre.json.bad`.
pub fn quarantine_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".bad");
    path.with_file_name(name)
}

fn quarantine(path: &Path, backup: &Path) -> io::Result<()> {
    let _ = fs::remove_file(backup);
    fs::rename(path, backup)
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Guarda un JSON de forma atómica: escribe en `.tmp`, sincroniza y renombra.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| StoreError::Format {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let tmp = tmp_path(path);
    let result = (|| -> io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        return Err(io_error(path, error));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Notes {
        items: Vec<String>,
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-store-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn archivo_ausente_devuelve_none_o_default() {
        let dir = temp_dir("ausente");
        let path = dir.join("notes.json");
        assert!(load::<Notes>(&path).unwrap().is_none());
        let result = load_or_recover::<Notes>(&path);
        assert_eq!(result.status, LoadStatus::Missing);
        assert_eq!(result.data, Notes::default());
    }

    #[test]
    fn guarda_y_carga_roundtrip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("sub").join("notes.json");
        let notes = Notes {
            items: vec!["uno".into(), "dos".into()],
        };
        save(&path, &notes).unwrap();
        assert!(!dir.join("sub").join("notes.json.tmp").exists());
        let loaded = load::<Notes>(&path).unwrap().unwrap();
        assert_eq!(loaded, notes);
    }

    #[test]
    fn corroto_se_aparta_y_devuelve_default() {
        let dir = temp_dir("corrupto");
        let path = dir.join("notes.json");
        fs::write(&path, "{ esto no es json").unwrap();
        let result = load_or_recover::<Notes>(&path);
        assert_eq!(result.data, Notes::default());
        match &result.status {
            LoadStatus::Recovered { backup, .. } => {
                assert_eq!(backup, &dir.join("notes.json.bad"));
                assert!(backup.exists());
            }
            other => panic!("estado inesperado: {other:?}"),
        }
        assert!(!path.exists());
    }

    #[test]
    fn sobrescribe_un_archivo_existente() {
        let dir = temp_dir("sobrescribe");
        let path = dir.join("notes.json");
        save(
            &path,
            &Notes {
                items: vec!["a".into()],
            },
        )
        .unwrap();
        save(
            &path,
            &Notes {
                items: vec!["b".into()],
            },
        )
        .unwrap();
        assert_eq!(load::<Notes>(&path).unwrap().unwrap().items, vec!["b"]);
    }
}
