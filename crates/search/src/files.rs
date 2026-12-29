//! Proveedor de archivos: índice en memoria de carpetas configuradas construido en
//! segundo plano; las consultas solo puntúan el índice (sin recorrer el disco).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

use crate::index::{IndexState, IndexedProvider};
use crate::text::{fold, score_match_folded};

/// Profundidad máxima de recorrido por defecto (hijos directos = 1).
pub const DEFAULT_MAX_DEPTH: usize = 3;

/// Número máximo de entradas visitadas al construir el índice. El escaneo corre en
/// segundo plano: se deja margen para recorrer varias carpetas personales grandes.
pub const DEFAULT_MAX_ENTRIES: usize = 30_000;

/// Tiempo máximo de recorrido al construir el índice. Con 150 ms el recorrido se
/// agotaba antes de bajar a las subcarpetas de Documentos.
pub const DEFAULT_MAX_TIME: Duration = Duration::from_secs(3);

const HEAVY_DIRS: &[&str] = &["node_modules", ".git", "target"];
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;

fn is_hidden_or_system(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

fn is_heavy_dir(name: &str) -> bool {
    HEAVY_DIRS
        .iter()
        .any(|heavy| name.eq_ignore_ascii_case(heavy))
}

/// Archivo indexado con los textos ya normalizados para puntuar sin asignaciones.
#[derive(Clone, Debug)]
struct IndexedFile {
    id: String,
    title: String,
    subtitle: String,
    launch: String,
    folded_name: String,
    folded_stem: Option<String>,
}

impl IndexedFile {
    fn from_path(path: &Path) -> Option<Self> {
        let file_name = path.file_name().and_then(|name| name.to_str())?;
        let folded_name = fold(file_name);
        if folded_name.is_empty() {
            return None;
        }
        let folded_stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(fold)
            .filter(|stem| !stem.is_empty());
        let subtitle = path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();
        let launch = path.to_string_lossy().into_owned();
        Some(Self {
            id: format!("file:{}", launch.to_lowercase()),
            title: file_name.to_string(),
            subtitle,
            launch,
            folded_name,
            folded_stem,
        })
    }
}

/// Proveedor que busca archivos por nombre en una lista de carpetas raíz.
#[derive(Clone, Debug)]
pub struct FilesProvider {
    roots: Vec<PathBuf>,
    max_depth: usize,
    max_entries: usize,
    max_time: Duration,
    files: Arc<RwLock<Vec<IndexedFile>>>,
    index: Arc<IndexState>,
}

impl FilesProvider {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            max_depth: DEFAULT_MAX_DEPTH,
            max_entries: DEFAULT_MAX_ENTRIES,
            max_time: DEFAULT_MAX_TIME,
            files: Arc::new(RwLock::new(Vec::new())),
            index: Arc::new(IndexState::new()),
        }
    }

    /// Ajusta los límites de recorrido; útil para pruebas o carpetas grandes. Debe
    /// llamarse antes de la primera consulta o de [`FilesProvider::refresh`].
    pub fn with_limits(mut self, max_depth: usize, max_entries: usize, max_time: Duration) -> Self {
        self.max_depth = max_depth;
        self.max_entries = max_entries;
        self.max_time = max_time;
        self
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Verdadero mientras el índice se está construyendo en segundo plano.
    pub fn is_indexing(&self) -> bool {
        self.index.is_indexing()
    }

    /// Inicia una reconstrucción del índice en segundo plano; no bloquea. Devuelve falso
    /// si ya había una en curso. Mientras se reconstruye se sigue usando el índice anterior.
    pub fn refresh(&self) -> bool {
        if !self.index.begin() {
            return false;
        }
        let roots = self.roots.clone();
        let max_depth = self.max_depth;
        let max_entries = self.max_entries;
        let max_time = self.max_time;
        let files = Arc::clone(&self.files);
        let index = Arc::clone(&self.index);
        let spawned = std::thread::Builder::new()
            .name("dux-search-files".into())
            .spawn(move || {
                let built = scan(&roots, max_depth, max_entries, max_time);
                *files.write().unwrap_or_else(|error| error.into_inner()) = built;
                index.finish();
            });
        if spawned.is_err() {
            self.index.abort();
            return false;
        }
        true
    }

    /// Espera hasta `timeout` a que el índice esté construido; útil para pruebas y
    /// herramientas. Si aún no se había iniciado, lo arranca.
    pub fn wait_ready(&self, timeout: Duration) -> bool {
        self.ensure_index();
        let deadline = Instant::now() + timeout;
        loop {
            if self.index.version() > 0 && !self.index.is_indexing() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn ensure_index(&self) {
        if self.index.version() == 0 && !self.index.is_indexing() {
            self.refresh();
        }
    }
}

struct Scan {
    max_depth: usize,
    max_entries: usize,
    max_time: Duration,
    start: Instant,
    visited: usize,
    files: Vec<IndexedFile>,
}

impl Scan {
    fn expired(&self) -> bool {
        self.visited >= self.max_entries || self.start.elapsed() >= self.max_time
    }

    fn visit_dir(&mut self, dir: &Path, depth: usize) {
        if depth > self.max_depth || self.expired() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if self.expired() {
                return;
            }
            self.visited += 1;
            let path = entry.path();
            // Los atributos ya vienen en la entrada de directorio: evita una consulta extra
            // al disco por cada archivo (en Windows no atraviesa enlaces simbólicos).
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if is_hidden_or_system(&metadata) {
                continue;
            }
            let file_type = metadata.file_type();
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                let heavy = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(is_heavy_dir);
                if !heavy {
                    self.visit_dir(&path, depth + 1);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            if let Some(file) = IndexedFile::from_path(&path) {
                self.files.push(file);
            }
        }
    }
}

fn scan(
    roots: &[PathBuf],
    max_depth: usize,
    max_entries: usize,
    max_time: Duration,
) -> Vec<IndexedFile> {
    let mut scan = Scan {
        max_depth,
        max_entries,
        max_time,
        start: Instant::now(),
        visited: 0,
        files: Vec::new(),
    };
    for root in roots {
        if scan.expired() {
            break;
        }
        let Ok(metadata) = fs::symlink_metadata(root) else {
            continue;
        };
        if metadata.file_type().is_dir() {
            scan.visit_dir(root, 1);
        }
    }
    scan.files
}

impl IndexedProvider for FilesProvider {
    fn index_state(&self) -> Arc<IndexState> {
        Arc::clone(&self.index)
    }

    fn refresh_index(&self) -> bool {
        self.refresh()
    }
}

impl SearchProvider for FilesProvider {
    fn kind(&self) -> SearchKind {
        SearchKind::File
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        let trimmed = text.trim();
        if limit == 0 || trimmed.is_empty() || self.roots.is_empty() {
            return Vec::new();
        }
        self.ensure_index();
        let folded_query = fold(trimmed);
        if folded_query.is_empty() {
            return Vec::new();
        }
        let files = self.files.read().unwrap_or_else(|error| error.into_inner());
        let mut matches: Vec<(f32, &IndexedFile)> = Vec::new();
        for file in files.iter() {
            let by_name = score_match_folded(&folded_query, &file.folded_name);
            let by_stem = file
                .folded_stem
                .as_deref()
                .and_then(|stem| score_match_folded(&folded_query, stem));
            let Some(score) = by_name.into_iter().chain(by_stem).reduce(f32::max) else {
                continue;
            };
            matches.push((score, file));
        }
        matches.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.title.cmp(&b.1.title))
                .then_with(|| a.1.launch.cmp(&b.1.launch))
        });
        matches.truncate(limit);
        matches
            .into_iter()
            .map(|(score, file)| SearchResult {
                id: file.id.clone(),
                title: file.title.clone(),
                subtitle: file.subtitle.clone(),
                kind: SearchKind::File,
                score,
                launch: file.launch.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/unit/files_tests.rs"]
mod tests;
