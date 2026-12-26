//! Caché de iconos reales de aplicaciones para el panel de Tiempo de pantalla.
//!
//! El panel pide el icono de cada app por su clave normalizada (`app_key`). Las rutas de
//! ejecutables se buscan primero en los procesos en ejecución (Toolhelp) y, si la app ya
//! no corre, en `App Paths` del registro, los accesos directos del menú Inicio, las apps
//! instaladas de `shell:AppsFolder` (Win32 y UWP) y una búsqueda acotada en carpetas
//! comunes. Las rutas encontradas se guardan en `screentime_icons.json` junto a
//! `screentime.json`; los fallos no se persisten y se reintentan. Si no hay icono, el
//! panel dibuja una ficha con la inicial.

use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dux_core::storage;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

use crate::icon_sources::{
    self, app_paths_path_for, apps_folder_icon, ensure_apps_folder_index, match_installed_app,
    program_index_path_for, start_menu_path_for,
};
use crate::sampler::process_image_info;
use crate::tracker::app_key;

/// Lado del PNG que se pide a Windows (nítido también con escalado DPI).
const ICON_PIXELS: u32 = 32;
/// Intervalo mínimo entre escaneos de procesos y fuentes instaladas.
const SCAN_INTERVAL: Duration = Duration::from_secs(5);
/// Tiempo antes de reintentar un icono que falló (no se guarda el fallo permanente).
const ICON_RETRY: Duration = Duration::from_secs(30);
/// Máximo de aplicaciones recordadas en el archivo de rutas.
const MAX_SAVED: usize = 300;

/// Ruta de la caché de rutas de iconos: junto a `screentime.json`.
pub(crate) fn icons_cache_path(data_path: &Path) -> PathBuf {
    data_path.with_file_name("screentime_icons.json")
}

/// Icono en memoria con el instante en que se intentó extraer.
#[derive(Debug)]
struct CachedIcon {
    png: Option<Vec<u8>>,
    checked: Instant,
}

/// Caché de rutas e iconos de aplicaciones.
#[derive(Debug, Default)]
pub(crate) struct AppIcons {
    /// Clave de app -> ruta del ejecutable (se persiste).
    paths: BTreeMap<String, String>,
    /// Clave de app -> PNG del icono y momento del intento; `png = None` si falló.
    png: BTreeMap<String, CachedIcon>,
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

    fn has_valid_path(&self, key: &str) -> bool {
        self.paths
            .get(key)
            .is_some_and(|path| Path::new(path).is_file())
    }

    fn set_path(&mut self, key: &str, path: String) {
        if self.paths.get(key) == Some(&path) {
            return;
        }
        self.paths.insert(key.to_string(), path);
        // Una ruta nueva invalida el icono en caché para volver a pedirlo.
        self.png.remove(key);
        self.dirty = true;
    }

    /// Busca rutas de las apps de la vista que aún no tienen un icono resuelto: procesos
    /// en ejecución, `App Paths`, menú Inicio, `shell:AppsFolder` y carpetas comunes.
    /// Como mucho escanea una vez cada [`SCAN_INTERVAL`]; los índices pesados se
    /// construyen una sola vez por proceso.
    pub(crate) fn scan<'a>(&mut self, file: &Path, apps: impl IntoIterator<Item = &'a str>) {
        self.load(file);
        let mut keys: Vec<String> = Vec::new();
        for app in apps {
            let key = app_key(app);
            if !key.is_empty() && !keys.contains(&key) {
                keys.push(key);
            }
        }
        // Claves sin ruta válida ni icono en memoria.
        let missing: BTreeSet<String> = keys
            .iter()
            .filter(|key| {
                let has_path = self.has_valid_path(key);
                let has_icon = self
                    .png
                    .get(*key)
                    .is_some_and(|cached| cached.png.is_some());
                !has_path && !has_icon
            })
            .cloned()
            .collect();
        // Apps sin ruta o cuyo ejecutable no dio icono: pueden necesitar AppsFolder.
        let alt_needed = keys.iter().any(|key| {
            let has_path = self.has_valid_path(key);
            let cached = self.png.get(key);
            let has_icon = cached.is_some_and(|cached| cached.png.is_some());
            let failed_icon = cached.is_some_and(|cached| cached.png.is_none());
            failed_icon || (!has_path && !has_icon)
        });
        if missing.is_empty() && !alt_needed {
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

        // 1. Procesos en ejecución: ruta real del ejecutable ahora mismo.
        if !missing.is_empty() {
            for (key, path) in running_process_paths(&missing) {
                self.set_path(&key, path);
            }
        }

        // 2. Apps que siguen sin ruta: registro y accesos directos del menú Inicio.
        let mut remaining: BTreeSet<String> = missing
            .iter()
            .filter(|key| !self.has_valid_path(key))
            .cloned()
            .collect();
        let mut without_registry = BTreeSet::new();
        for key in &remaining {
            if let Some(path) = app_paths_path_for(key) {
                self.set_path(key, path);
            } else {
                without_registry.insert(key.clone());
            }
        }
        remaining = without_registry;
        for key in &remaining {
            if let Some(path) = start_menu_path_for(key) {
                self.set_path(key, path);
            }
        }

        // 3. shell:AppsFolder: icono real de apps Win32 y UWP instaladas. Se enumera una
        //    sola vez por proceso y se usa como respaldo si el exe no dio icono.
        let no_path_left: Vec<String> = remaining
            .iter()
            .filter(|key| !self.has_valid_path(key))
            .cloned()
            .collect();
        let needs_alt = !no_path_left.is_empty() || alt_needed;
        if needs_alt {
            let had_installed_index = icon_sources::apps_folder_snapshot().is_some();
            if !had_installed_index && ensure_apps_folder_index() {
                // Un fallo anterior pudo ocurrir antes de tener el índice: se reintenta ya.
                for key in &keys {
                    if self.png.get(key).is_some_and(|cached| cached.png.is_none()) {
                        self.png.remove(key);
                    }
                }
            }
            // 4. Apps sin ruta que no están en AppsFolder: búsqueda acotada en carpetas
            //    comunes (incluye alias de WindowsApps).
            if !no_path_left.is_empty() {
                let installed = icon_sources::apps_folder_snapshot();
                for key in &no_path_left {
                    if self.has_valid_path(key) {
                        continue;
                    }
                    let matched = installed
                        .as_ref()
                        .is_some_and(|entries| match_installed_app(key, entries).is_some());
                    if matched {
                        continue;
                    }
                    if let Some(path) = program_index_path_for(key) {
                        self.set_path(key, path);
                    }
                }
            }
        }
        self.save_if_dirty(file);
    }

    /// PNG del icono de la app: ruta del ejecutable o, si falla, app instalada de
    /// `shell:AppsFolder`. Se guarda en memoria; un fallo se reintenta tras
    /// [`ICON_RETRY`] y nunca se escribe como fallo en el archivo de rutas.
    pub(crate) fn icon(&mut self, key: &str) -> Option<&[u8]> {
        let retry = self
            .png
            .get(key)
            .is_some_and(|cached| cached.png.is_none() && cached.checked.elapsed() >= ICON_RETRY);
        if !self.png.contains_key(key) || retry {
            let png = self.resolve_icon(key);
            self.png.insert(
                key.to_string(),
                CachedIcon {
                    png,
                    checked: Instant::now(),
                },
            );
        }
        self.png.get(key).and_then(|cached| cached.png.as_deref())
    }

    fn resolve_icon(&self, key: &str) -> Option<Vec<u8>> {
        if let Some(path) = self.paths.get(key).filter(|path| Path::new(path).is_file())
            && let Some(png) = dux_platform::icons::file_icon_png(Path::new(path), ICON_PIXELS)
        {
            return Some(png);
        }
        apps_folder_icon(key, ICON_PIXELS)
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
