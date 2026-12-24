//! Rutas de configuración, datos y logs de DUX.

use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "DUX";
pub const DATA_DIR_ENV: &str = "DUX_DATA_DIR";

/// Raíz de los datos de la aplicación. En producción es `%LOCALAPPDATA%\DUX`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    root: PathBuf,
}

impl Paths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Usa `DUX_DATA_DIR` si está definida; si no, `%LOCALAPPDATA%\DUX`.
    pub fn from_env() -> Self {
        if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|v| !v.is_empty()) {
            return Self::new(PathBuf::from(dir));
        }
        if let Some(base) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return Self::new(PathBuf::from(base).join(APP_DIR_NAME));
        }
        let fallback = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::new(fallback.join("dux-data"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn log_file(&self) -> PathBuf {
        self.logs_dir().join("dux.log")
    }

    /// Archivo JSON de un módulo dentro de `data`.
    pub fn module_file(&self, module: &str) -> PathBuf {
        self.data_dir().join(format!("{module}.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construye_las_rutas_a_partir_de_la_raiz() {
        let paths = Paths::new(r"C:\datos\dux");
        assert_eq!(
            paths.config_file(),
            PathBuf::from(r"C:\datos\dux\config.toml")
        );
        assert_eq!(paths.data_dir(), PathBuf::from(r"C:\datos\dux\data"));
        assert_eq!(
            paths.log_file(),
            PathBuf::from(r"C:\datos\dux\logs\dux.log")
        );
        assert_eq!(
            paths.module_file("notes"),
            PathBuf::from(r"C:\datos\dux\data\notes.json")
        );
    }
}
