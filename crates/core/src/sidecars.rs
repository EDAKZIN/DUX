//! Localización de los binarios propios del proyecto (ffmpeg, yt-dlp, gallery-dl, pdfium).
//! Nunca se busca en el PATH ni en instalaciones globales del sistema.

use std::fmt;
use std::path::{Path, PathBuf};

/// Directorio de sidecars en desarrollo, relativo a la raíz del repositorio.
pub const DEV_SIDECAR_DIR: &str = "vendor/bin";
/// Directorio de sidecars instalados, junto al ejecutable.
pub const INSTALLED_SIDECAR_DIR: &str = "bin";
/// Override para pruebas.
pub const SIDECARS_ENV: &str = "DUX_SIDECARS";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingSidecar {
    pub name: String,
    pub searched: Vec<PathBuf>,
}

impl fmt::Display for MissingSidecar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "no se encontró el binario `{}` del proyecto. Ejecuta scripts/fetch-deps.ps1 en desarrollo o comprueba la instalación",
            self.name
        )
    }
}

impl std::error::Error for MissingSidecar {}

fn find_upwards(start: &Path, relative: &Path) -> Option<PathBuf> {
    let mut current = Some(start);
    while let Some(dir) = current {
        let candidate = dir.join(relative);
        if candidate.is_dir() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    None
}

/// Directorio activo de sidecars: override, `bin` junto al exe o `vendor/bin` en desarrollo.
pub fn sidecar_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(SIDECARS_ENV) {
        let dir = PathBuf::from(dir);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    if let Some(exe_dir) = &exe_dir {
        let installed = exe_dir.join(INSTALLED_SIDECAR_DIR);
        if installed.is_dir() {
            return Some(installed);
        }
        if let Some(dev) = find_upwards(exe_dir, Path::new(DEV_SIDECAR_DIR)) {
            return Some(dev);
        }
    }
    let cwd = std::env::current_dir().ok()?;
    find_upwards(&cwd, Path::new(DEV_SIDECAR_DIR))
}

/// Busca un sidecar dentro de un directorio concreto.
/// Acepta `ffmpeg` (prueba `ffmpeg.exe` y `ffmpeg`) o un nombre con extensión (`pdfium.dll`).
pub fn resolve_in(name: &str, dir: &Path) -> Option<PathBuf> {
    let name = Path::new(name);
    if name.extension().is_some() {
        let exact = dir.join(name);
        return exact.is_file().then_some(exact);
    }
    for candidate in [name.with_extension("exe"), name.to_path_buf()] {
        let path = dir.join(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Ruta de un sidecar del proyecto, si existe.
pub fn resolve(name: &str) -> Option<PathBuf> {
    let dir = sidecar_dir()?;
    resolve_in(name, &dir)
}

/// Como `resolve`, pero con un error legible si el binario falta.
pub fn require(name: &str) -> Result<PathBuf, MissingSidecar> {
    if let Some(path) = resolve(name) {
        return Ok(path);
    }
    let searched = sidecar_dir().into_iter().collect();
    Err(MissingSidecar {
        name: name.to_string(),
        searched,
    })
}

#[cfg(test)]
#[path = "../tests/unit/sidecars_tests.rs"]
mod tests;
