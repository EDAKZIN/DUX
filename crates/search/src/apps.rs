//! Proveedor de aplicaciones: accesos directos `.lnk` y `.url` del menú Inicio.

use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

use crate::text::score_match;

/// Límite de accesos directos recogidos del menú Inicio.
pub const MAX_APP_FILES: usize = 2000;

/// Acceso directo del menú Inicio listo para lanzar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    /// Ruta del `.lnk` o `.url`; es lo que se pasa a `ShellExecuteW("open")`.
    pub path: PathBuf,
    /// Destino resuelto con `IShellLinkW` (ruta) o la URL de un `.url`; `None` si no se pudo.
    pub target: Option<String>,
}

impl AppEntry {
    pub fn new(name: impl Into<String>, path: PathBuf, target: Option<String>) -> Self {
        Self {
            name: name.into(),
            path,
            target,
        }
    }

    pub fn launch(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

fn start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(programdata) = std::env::var_os("PROGRAMDATA") {
        dirs.push(
            PathBuf::from(programdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    dirs
}

fn collect_shortcuts(dir: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_APP_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_APP_FILES {
            return;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_shortcuts(&path, out);
        } else if is_shortcut(&path) {
            out.push(path);
        }
    }
}

fn is_shortcut(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))
}

/// Inicializa COM en el hilo actual y lo libera al salir si fue este quien lo hizo.
struct ComGuard {
    owned: bool,
}

impl ComGuard {
    fn new() -> Self {
        // SAFETY: inicialización COM estándar del hilo; se equilibra en Drop.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self { owned: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: solo se libera si CoInitializeEx tuvo éxito en este hilo.
            unsafe { CoUninitialize() };
        }
    }
}

fn wide_null(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn resolve_lnk(path: &Path) -> Option<String> {
    let wide = wide_null(path.as_os_str());
    // SAFETY: los punteros viven durante la llamada y los objetos COM se liberan al salir.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(
            &ShellLink,
            None::<&windows::core::IUnknown>,
            CLSCTX_INPROC_SERVER,
        )
        .ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buffer = [0u16; 1024];
        let mut data: WIN32_FIND_DATAW = std::mem::zeroed();
        link.GetPath(&mut buffer, &mut data, 0).ok()?;
        let len = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        if len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

fn resolve_url(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("url") {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        } else {
            None
        }
    })
}

fn entry_for(path: PathBuf) -> Option<AppEntry> {
    let name = path.file_stem()?.to_string_lossy().trim().to_string();
    if name.is_empty() {
        return None;
    }
    let is_url = path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("url"));
    let target = if is_url {
        resolve_url(&path)
    } else {
        resolve_lnk(&path)
    };
    Some(AppEntry::new(name, path, target))
}

/// Recorre el menú Inicio del usuario y del sistema, resuelve los destinos y devuelve los
/// accesos directos encontrados. Los que no se pueden resolver se conservan con `target = None`.
pub fn build_index() -> Result<Vec<AppEntry>, String> {
    let mut paths = Vec::new();
    for dir in start_menu_dirs() {
        collect_shortcuts(&dir, &mut paths);
    }
    let _com = ComGuard::new();
    let entries = paths.into_iter().filter_map(entry_for).collect();
    Ok(entries)
}

/// Proveedor de apps del menú Inicio; `launch` es la ruta del `.lnk` (o `.url`).
#[derive(Clone, Debug, Default)]
pub struct AppsProvider {
    entries: Vec<AppEntry>,
}

impl AppsProvider {
    /// Construye el índice desde el menú Inicio real; si falla, queda vacío.
    pub fn new() -> Self {
        Self {
            entries: build_index().unwrap_or_default(),
        }
    }

    /// Proveedor con entradas ya construidas (pruebas o índice propio).
    pub fn with_entries(entries: Vec<AppEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Vuelve a recorrer el menú Inicio y sustituye el índice.
    pub fn refresh(&mut self) -> Result<usize, String> {
        self.entries = build_index()?;
        Ok(self.entries.len())
    }
}

impl SearchProvider for AppsProvider {
    fn kind(&self) -> SearchKind {
        SearchKind::App
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        if limit == 0 || text.trim().is_empty() {
            return Vec::new();
        }
        let mut results: Vec<SearchResult> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let score = score_match(text, &entry.name)?;
                Some(SearchResult {
                    id: format!("app:{}", entry.path.to_string_lossy().to_lowercase()),
                    title: entry.name.clone(),
                    subtitle: entry.target.clone().unwrap_or_default(),
                    kind: SearchKind::App,
                    score,
                    launch: entry.launch(),
                })
            })
            .collect();
        results.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.id.cmp(&b.id))
        });
        results.truncate(limit);
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(name: &str) -> AppEntry {
        AppEntry::new(
            name,
            PathBuf::from(format!(r"C:\Inicio\Programs\{name}.lnk")),
            Some(format!(r"C:\Program Files\{name}\{name}.exe")),
        )
    }

    #[test]
    fn build_index_no_falla_en_esta_maquina() {
        let entries = build_index().expect("el índice de apps no debe fallar");
        assert!(entries.len() <= MAX_APP_FILES);
        for entry in &entries {
            assert!(!entry.name.is_empty());
            assert!(entry.path.is_absolute());
        }
    }

    #[test]
    fn puntua_y_ordena_por_nombre_sin_tildes_ni_mayusculas() {
        let provider = AppsProvider::with_entries(vec![
            fake("WordPad"),
            fake("Microsoft Word"),
            fake("Código Visual"),
            fake("Calculadora"),
        ]);
        let results = provider.query("word", 10);
        assert_eq!(results.len(), 2);
        // "WordPad" empieza por la consulta y "Microsoft Word" la contiene como palabra.
        assert_eq!(results[0].title, "WordPad");
        assert_eq!(results[1].title, "Microsoft Word");
        assert!(results[0].score > results[1].score);

        let results = provider.query("codigo", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Código Visual");
        assert_eq!(results[0].kind, SearchKind::App);
        assert_eq!(results[0].launch, r"C:\Inicio\Programs\Código Visual.lnk");
        assert_eq!(
            results[0].subtitle,
            r"C:\Program Files\Código Visual\Código Visual.exe"
        );

        let results = provider.query("cv", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Código Visual");

        assert_eq!(provider.query("word", 1).len(), 1);
        assert!(provider.query("inexistente", 5).is_empty());
        assert!(provider.query("   ", 5).is_empty());
    }
}
