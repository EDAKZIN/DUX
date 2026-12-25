//! Proveedor de archivos: recorre carpetas configuradas por nombre (sin leer contenido).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

use crate::text::score_match;

/// Profundidad máxima de recorrido por defecto (hijos directos = 1).
pub const DEFAULT_MAX_DEPTH: usize = 3;

/// Número máximo de entradas visitadas por consulta.
pub const DEFAULT_MAX_ENTRIES: usize = 3000;

/// Tiempo máximo de recorrido por consulta.
pub const DEFAULT_MAX_TIME: Duration = Duration::from_millis(150);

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

/// Proveedor que busca archivos por nombre en una lista de carpetas raíz.
#[derive(Clone, Debug)]
pub struct FilesProvider {
    roots: Vec<PathBuf>,
    max_depth: usize,
    max_entries: usize,
    max_time: Duration,
}

impl FilesProvider {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            max_depth: DEFAULT_MAX_DEPTH,
            max_entries: DEFAULT_MAX_ENTRIES,
            max_time: DEFAULT_MAX_TIME,
        }
    }

    /// Ajusta los límites de recorrido; útil para pruebas o carpetas grandes.
    pub fn with_limits(mut self, max_depth: usize, max_entries: usize, max_time: Duration) -> Self {
        self.max_depth = max_depth;
        self.max_entries = max_entries;
        self.max_time = max_time;
        self
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }
}

struct Walk<'a> {
    provider: &'a FilesProvider,
    query: &'a str,
    start: Instant,
    visited: usize,
    matches: Vec<SearchResult>,
}

impl Walk<'_> {
    fn expired(&self) -> bool {
        self.visited >= self.provider.max_entries || self.start.elapsed() >= self.provider.max_time
    }

    fn visit_dir(&mut self, dir: &Path, depth: usize) {
        if depth > self.provider.max_depth || self.expired() {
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
            let Ok(metadata) = fs::symlink_metadata(&path) else {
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
            self.check_file(&path);
        }
    }

    fn check_file(&mut self, path: &Path) {
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            return;
        };
        let by_name = score_match(self.query, file_name);
        let by_stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| score_match(self.query, stem));
        let Some(score) = by_name.into_iter().chain(by_stem).reduce(f32::max) else {
            return;
        };
        let subtitle = path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();
        let launch = path.to_string_lossy().into_owned();
        self.matches.push(SearchResult {
            id: format!("file:{}", launch.to_lowercase()),
            title: file_name.to_string(),
            subtitle,
            kind: SearchKind::File,
            score,
            launch,
        });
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
        let mut walk = Walk {
            provider: self,
            query: trimmed,
            start: Instant::now(),
            visited: 0,
            matches: Vec::new(),
        };
        for root in &self.roots {
            if walk.expired() {
                break;
            }
            let Ok(metadata) = fs::symlink_metadata(root) else {
                continue;
            };
            if metadata.file_type().is_dir() {
                walk.visit_dir(root, 1);
            }
        }
        walk.matches.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.launch.cmp(&b.launch))
        });
        walk.matches.truncate(limit);
        walk.matches
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_tree(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dux-search-files-{name}-{nanos}"));
        let write = |relative: &str| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"contenido de prueba").unwrap();
        };
        write("docs/informe_2026.pdf");
        write("docs/notas.txt");
        write("docs/sub/mas_notas.txt");
        write("src/main.rs");
        write("src/node_modules/notas_ocultas.txt");
        write("src/.git/notas_git.txt");
        write("src/target/notas_target.txt");
        write("raiz.txt");
        root
    }

    #[test]
    fn busca_por_nombre_en_el_arbol_temporal() {
        let root = temp_tree("arbol");
        let provider = FilesProvider::new(vec![root.clone()]);

        let results = provider.query("INFORME", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "informe_2026.pdf");
        assert_eq!(results[0].kind, SearchKind::File);
        assert_eq!(
            results[0].launch,
            root.join("docs").join("informe_2026.pdf").to_string_lossy()
        );
        assert_eq!(results[0].subtitle, root.join("docs").to_string_lossy());

        let results = provider.query("mas notas", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "mas_notas.txt");

        let results = provider.query("main", 10);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "main.rs");

        // Los directorios pesados se excluyen del recorrido.
        assert!(provider.query("ocultas", 10).is_empty());
        assert!(provider.query("git", 10).is_empty());
        assert!(provider.query("target", 10).is_empty());

        assert!(provider.query("   ", 10).is_empty());
        assert!(provider.query("informe", 0).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn respeta_profundidad_limite_de_entradas_y_limite_de_tiempo() {
        let root = temp_tree("limites");
        // "mas_notas.txt" está a profundidad 3 desde la raíz (docs=1, sub=2, archivo=3).
        let provider =
            FilesProvider::new(vec![root.clone()]).with_limits(2, 100, Duration::from_secs(5));
        assert!(provider.query("mas_notas", 10).is_empty());
        assert_eq!(provider.query("notas", 10).len(), 1);

        // Con una sola entrada visitada solo se alcanza a ver como mucho el primer archivo.
        let provider =
            FilesProvider::new(vec![root.clone()]).with_limits(10, 1, Duration::from_secs(5));
        let results = provider.query("txt", 10);
        assert!(results.len() <= 1);

        // Tiempo agotado: no debe entrar en pánico ni devolver más que el límite.
        let provider = FilesProvider::new(vec![root.clone()]).with_limits(10, 100, Duration::ZERO);
        assert!(provider.query("txt", 10).is_empty());

        let provider = FilesProvider::new(vec![root.clone()]);
        assert_eq!(provider.query("txt", 2).len(), 2);
        assert!(provider.roots().len() == 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn raiz_inexistente_no_falla() {
        let provider = FilesProvider::new(vec![PathBuf::from(r"C:\ruta\que\no\existe\dux")]);
        assert!(provider.query("cualquiera", 5).is_empty());
    }
}
