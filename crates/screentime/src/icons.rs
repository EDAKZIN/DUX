//! Caché de iconos reales de aplicaciones para el panel de Tiempo de pantalla.
//!
//! El panel pide el icono de cada app por su clave normalizada (`app_key`). Las rutas de
//! ejecutables se descubren escaneando los procesos en ejecución con Toolhelp y se
//! guardan en `screentime_icons.json` junto a `screentime.json` para recordar apps que
//! ya se cerraron. Si no hay ruta o icono, el panel dibuja una ficha con la inicial.

use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dux_core::storage;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use crate::sampler::process_image_info;
use crate::tracker::app_key;

/// Lado del PNG que se pide a Windows (nítido también con escalado DPI).
const ICON_PIXELS: u32 = 32;
/// Intervalo mínimo entre escaneos de procesos para no repetir trabajo en cada repintado.
const SCAN_INTERVAL: Duration = Duration::from_secs(5);
/// Máximo de aplicaciones recordadas en el archivo de rutas.
const MAX_SAVED: usize = 300;

/// Ruta de la caché de rutas de iconos: junto a `screentime.json`.
pub(crate) fn icons_cache_path(data_path: &Path) -> PathBuf {
    data_path.with_file_name("screentime_icons.json")
}

/// Caché de rutas e iconos de aplicaciones.
#[derive(Debug, Default)]
pub(crate) struct AppIcons {
    /// Clave de app -> ruta del ejecutable (se persiste).
    paths: BTreeMap<String, String>,
    /// Clave de app -> PNG del icono; `None` si no se pudo obtener.
    png: BTreeMap<String, Option<Vec<u8>>>,
    loaded: bool,
    dirty: bool,
    last_scan: Option<Instant>,
}

impl AppIcons {
    /// Carga las rutas recordadas del archivo una sola vez; descarta las que ya no existen.
    pub(crate) fn load(&mut self, file: &Path) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Ok(Some(saved)) = storage::load::<BTreeMap<String, String>>(file) {
            self.paths = saved
                .into_iter()
                .filter(|(key, path)| !key.is_empty() && Path::new(path).is_file())
                .collect();
        }
    }

    /// Guarda las rutas si cambiaron; los errores de disco no afectan al panel.
    pub(crate) fn save_if_dirty(&mut self, file: &Path) {
        if !self.dirty {
            return;
        }
        while self.paths.len() > MAX_SAVED {
            let Some(oldest) = self.paths.keys().next().cloned() else {
                break;
            };
            self.paths.remove(&oldest);
            self.png.remove(&oldest);
        }
        let _ = storage::save(file, &self.paths);
        self.dirty = false;
    }

    /// Busca rutas de las apps de la vista que aún no tienen una ruta válida. Como mucho
    /// escanea procesos una vez cada [`SCAN_INTERVAL`].
    pub(crate) fn scan(&mut self, file: &Path, apps: &[(String, u64)]) {
        self.load(file);
        let mut needed: BTreeSet<String> = BTreeSet::new();
        for (app, _) in apps {
            let key = app_key(app);
            if key.is_empty() {
                continue;
            }
            let known = self
                .paths
                .get(&key)
                .is_some_and(|path| Path::new(path).is_file());
            if !known {
                needed.insert(key);
            }
        }
        if needed.is_empty() {
            self.save_if_dirty(file);
            return;
        }
        if self
            .last_scan
            .is_some_and(|instant| instant.elapsed() < SCAN_INTERVAL)
        {
            return;
        }
        self.last_scan = Some(Instant::now());
        for (key, path) in running_process_paths(&needed) {
            self.paths.insert(key.clone(), path);
            // Una ruta nueva invalida el icono en caché para volver a pedirlo.
            self.png.remove(&key);
            self.dirty = true;
        }
        self.save_if_dirty(file);
    }

    /// PNG del icono de la app (se pide una vez y se guarda en memoria, también el fallo).
    pub(crate) fn icon(&mut self, key: &str) -> Option<&[u8]> {
        if !self.png.contains_key(key) {
            let png = self
                .paths
                .get(key)
                .and_then(|path| dux_platform::icons::file_icon_png(Path::new(path), ICON_PIXELS));
            self.png.insert(key.to_string(), png);
        }
        self.png.get(key).and_then(|icon| icon.as_deref())
    }
}

fn wide_to_string(buffer: &[u16]) -> String {
    let len = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// Ruta del ejecutable de un proceso en ejecución cuyo nombre normalizado está en `needed`.
fn running_process_paths(needed: &BTreeSet<String>) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    if needed.is_empty() {
        return found;
    }
    // SAFETY: handle de instantánea liberado al final; entrada con su `dwSize` correcto.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let exe = wide_to_string(&entry.szExeFile);
                let key = app_key(&exe);
                if !key.is_empty()
                    && needed.contains(&key)
                    && !found.contains_key(&key)
                    && let Some((name, path)) = process_image_info(entry.th32ProcessID)
                {
                    // El PID pudo reutilizarse entre la instantánea y la consulta: se
                    // comprueba que el ejecutable real coincide con el nombre esperado.
                    if app_key(&name) == key {
                        found.insert(key, path);
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    found
}

#[cfg(test)]
#[path = "../tests/unit/icons_tests.rs"]
mod tests;
