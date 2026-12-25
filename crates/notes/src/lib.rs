//! Notas: modelo, busqueda y almacenamiento JSON atomico.
//!
//! Las marcas de tiempo (`created_at`, `updated_at`) estan en milisegundos Unix.
//! El JSON usa los nombres de campo tal cual (`snake_case`).
//! Los ids tienen la forma `n<hex(now_ms)><hex(contador)>`, unicos por proceso y
//! comprobados contra las notas existentes del almacen.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use dux_core::storage::{self, LoadResult, LoadStatus, StoreError};
use serde::{Deserialize, Serialize};

pub mod panel;
pub use panel::{NotesFocus, NotesPanel, PanelAction};

const PREVIEW_MAX_CHARS: usize = 120;
const PREVIEW_MAX_LINES: usize = 2;

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_id(now_ms: i64, taken: impl Fn(&str) -> bool) -> String {
    loop {
        let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("n{:x}{:x}", now_ms.max(0), seq);
        if !taken(&id) {
            return id;
        }
    }
}

fn search_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Nota individual. `created_at` y `updated_at` en milisegundos Unix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Note {
    /// Crea una nota sin fijar ni etiquetas, con `created_at = updated_at = now_ms`.
    pub fn new(title: impl Into<String>, body: impl Into<String>, now_ms: i64) -> Self {
        Self {
            id: next_id(now_ms, |_| false),
            title: title.into(),
            body: body.into(),
            pinned: false,
            tags: Vec::new(),
            created_at: now_ms,
            updated_at: now_ms,
        }
    }

    /// Primeras lineas no vacias del cuerpo en una sola linea, recortadas a 120 caracteres.
    pub fn preview(&self) -> String {
        let mut text = String::new();
        for line in self
            .body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(PREVIEW_MAX_LINES)
        {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(line);
        }
        if text.chars().count() <= PREVIEW_MAX_CHARS {
            return text;
        }
        let mut short: String = text.chars().take(PREVIEW_MAX_CHARS).collect();
        short.push_str("...");
        short
    }

    fn matches(&self, terms: &[String]) -> bool {
        let title = self.title.to_lowercase();
        let body = self.body.to_lowercase();
        let tags: Vec<String> = self.tags.iter().map(|tag| tag.to_lowercase()).collect();
        terms.iter().all(|term| {
            title.contains(term) || body.contains(term) || tags.iter().any(|t| t.contains(term))
        })
    }
}

fn clean_tags(tags: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for raw in tags {
        let tag = raw.trim();
        if tag.is_empty() {
            continue;
        }
        let lowered = tag.to_lowercase();
        if !cleaned
            .iter()
            .any(|existing| existing.to_lowercase() == lowered)
        {
            cleaned.push(tag.to_string());
        }
    }
    cleaned
}

/// Error de una operacion sobre el almacen de notas.
#[derive(Debug)]
pub enum NoteError {
    NotFound(String),
    Store(StoreError),
}

impl fmt::Display for NoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoteError::NotFound(id) => write!(f, "nota no encontrada: {id}"),
            NoteError::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for NoteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NoteError::Store(error) => Some(error),
            NoteError::NotFound(_) => None,
        }
    }
}

impl From<StoreError> for NoteError {
    fn from(error: StoreError) -> Self {
        NoteError::Store(error)
    }
}

/// Almacen de notas con guardado JSON atomico. Cualquier cambio se persiste al momento;
/// si falla la escritura, la lista en memoria queda como estaba.
#[derive(Debug)]
pub struct NoteStore {
    path: PathBuf,
    notes: Vec<Note>,
    status: LoadStatus,
}

impl NoteStore {
    /// Abre el archivo; si no existe o esta corrupto, empieza con la lista vacia
    /// (el corrupto se mueve a `.bad`).
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let loaded = Self::load(&path);
        Self {
            path,
            notes: loaded.data,
            status: loaded.status,
        }
    }

    /// Carga tolerante a fallos: nunca deja el almacen inutilizable.
    pub fn load(path: &Path) -> LoadResult<Vec<Note>> {
        storage::load_or_recover::<Vec<Note>>(path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn status(&self) -> &LoadStatus {
        &self.status
    }

    /// Detalle del error de carga o cuarentena, si lo hubo.
    pub fn last_error(&self) -> Option<String> {
        match &self.status {
            LoadStatus::Recovered { error, .. } | LoadStatus::Failed { error } => {
                Some(error.clone())
            }
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// Escribe la lista completa de forma atomica (`.tmp` + rename).
    pub fn save(&self) -> Result<(), StoreError> {
        storage::save(&self.path, &self.notes)
    }

    fn commit(&mut self, next: Vec<Note>) -> Result<(), StoreError> {
        let previous = std::mem::replace(&mut self.notes, next);
        match self.save() {
            Ok(()) => Ok(()),
            Err(error) => {
                self.notes = previous;
                Err(error)
            }
        }
    }

    /// Notas ordenadas: fijadas primero y, dentro de cada grupo, por `updated_at` descendente.
    pub fn list(&self) -> Vec<&Note> {
        let mut list: Vec<&Note> = self.notes.iter().collect();
        list.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| b.created_at.cmp(&a.created_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn get(&self, id: &str) -> Option<&Note> {
        self.notes.iter().find(|note| note.id == id)
    }

    /// Busca sin distinguir mayusculas en titulo, cuerpo y etiquetas.
    /// Todos los terminos separados por espacios deben aparecer; consulta vacia devuelve todo.
    pub fn search(&self, query: &str) -> Vec<&Note> {
        let terms = search_terms(query);
        self.list()
            .into_iter()
            .filter(|note| note.matches(&terms))
            .collect()
    }

    pub fn add(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        now_ms: i64,
    ) -> Result<Note, NoteError> {
        let mut note = Note::new(title, body, now_ms);
        if self.notes.iter().any(|existing| existing.id == note.id) {
            note.id = next_id(now_ms, |id| self.notes.iter().any(|n| n.id == id));
        }
        let mut next = self.notes.clone();
        next.push(note.clone());
        self.commit(next)?;
        Ok(note)
    }

    /// Actualiza titulo y cuerpo; renueva `updated_at`.
    pub fn update(
        &mut self,
        id: &str,
        title: impl Into<String>,
        body: impl Into<String>,
        now_ms: i64,
    ) -> Result<Note, NoteError> {
        let mut next = self.notes.clone();
        let note = next
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or_else(|| NoteError::NotFound(id.to_string()))?;
        note.title = title.into();
        note.body = body.into();
        note.updated_at = now_ms;
        let updated = note.clone();
        self.commit(next)?;
        Ok(updated)
    }

    /// Devuelve `true` si la nota existia y se elimino.
    pub fn delete(&mut self, id: &str) -> Result<bool, NoteError> {
        let mut next = self.notes.clone();
        let Some(position) = next.iter().position(|note| note.id == id) else {
            return Ok(false);
        };
        next.remove(position);
        self.commit(next)?;
        Ok(true)
    }

    /// Alterna el estado fijado y devuelve el valor nuevo. No modifica `updated_at`.
    pub fn toggle_pin(&mut self, id: &str) -> Result<bool, NoteError> {
        let mut next = self.notes.clone();
        let note = next
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or_else(|| NoteError::NotFound(id.to_string()))?;
        note.pinned = !note.pinned;
        let pinned = note.pinned;
        self.commit(next)?;
        Ok(pinned)
    }

    /// Reemplaza las etiquetas (recorta espacios, descarta vacias y duplica sin mayusculas).
    pub fn set_tags(
        &mut self,
        id: &str,
        tags: Vec<String>,
        now_ms: i64,
    ) -> Result<Note, NoteError> {
        let mut next = self.notes.clone();
        let note = next
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or_else(|| NoteError::NotFound(id.to_string()))?;
        note.tags = clean_tags(tags);
        note.updated_at = now_ms;
        let updated = note.clone();
        self.commit(next)?;
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("dux-notes-{name}-{nanos}-{seq}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn nueva_nota_valores_por_defecto_e_ids_unicos() {
        let first = Note::new("Titulo", "Cuerpo", 1_700_000_000_000);
        let second = Note::new("Otra", "", 1_700_000_000_000);
        assert!(first.id.starts_with('n'));
        assert_ne!(first.id, second.id);
        assert_eq!(first.created_at, 1_700_000_000_000);
        assert_eq!(first.updated_at, 1_700_000_000_000);
        assert!(!first.pinned);
        assert!(first.tags.is_empty());
    }

    #[test]
    fn preview_une_lineas_y_recorta() {
        let note = Note::new("t", "\n  primera  \n\n segunda \n tercera", 10);
        assert_eq!(note.preview(), "primera segunda");

        let long = "x".repeat(150);
        let note = Note::new("t", long, 10);
        let preview = note.preview();
        assert_eq!(preview.chars().count(), PREVIEW_MAX_CHARS + 3);
        assert!(preview.ends_with("..."));

        let multibyte = "á".repeat(130);
        let note = Note::new("t", multibyte, 10);
        assert_eq!(note.preview().chars().count(), PREVIEW_MAX_CHARS + 3);

        let empty = Note::new("t", "   \n\n ", 10);
        assert_eq!(empty.preview(), "");
    }

    #[test]
    fn archivo_ausente_empieza_vacio_y_guarda_al_momento() {
        let dir = TempDir::new("ausente");
        let path = dir.file("notes.json");
        let mut store = NoteStore::open(&path);
        assert!(store.is_empty());
        assert_eq!(store.status(), &LoadStatus::Missing);

        let note = store.add("Compra", "Pan y leche", 100).unwrap();
        assert!(path.exists());
        assert!(!dir.file("notes.json.tmp").exists());

        let reopened = NoteStore::open(&path);
        assert_eq!(reopened.status(), &LoadStatus::Loaded);
        assert_eq!(reopened.len(), 1);
        assert_eq!(reopened.get(&note.id), Some(&note));
    }

    #[test]
    fn archivo_corrupto_se_cuarentena_y_empieza_vacio() {
        let dir = TempDir::new("corrupto");
        let path = dir.file("notes.json");
        fs::write(&path, "{ no es json").unwrap();

        let store = NoteStore::open(&path);
        assert!(store.is_empty());
        assert!(store.last_error().is_some());
        assert!(matches!(store.status(), LoadStatus::Recovered { .. }));
        assert!(!path.exists());
        assert!(dir.file("notes.json.bad").exists());
    }

    #[test]
    fn lista_fijadas_primero_y_por_updated_at_descendente() {
        let dir = TempDir::new("orden");
        let mut store = NoteStore::open(dir.file("notes.json"));
        let a = store.add("a", "", 100).unwrap();
        let b = store.add("b", "", 200).unwrap();
        let _c = store.add("c", "", 300).unwrap();
        store.update(&a.id, "a2", "", 500).unwrap();

        let titles: Vec<&str> = store.list().iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, vec!["a2", "c", "b"]);

        assert!(store.toggle_pin(&b.id).unwrap());
        let titles: Vec<&str> = store.list().iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, vec!["b", "a2", "c"]);
        assert_eq!(store.get(&b.id).unwrap().updated_at, 200);

        assert!(!store.toggle_pin(&b.id).unwrap());
        let titles: Vec<&str> = store.list().iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, vec!["a2", "c", "b"]);
    }

    #[test]
    fn busqueda_ignora_mayusculas_y_busca_en_titulo_cuerpo_y_etiquetas() {
        let dir = TempDir::new("busqueda");
        let mut store = NoteStore::open(dir.file("notes.json"));
        let a = store
            .add("Receta de PAELLA", "Arroz y azafran", 10)
            .unwrap();
        store
            .set_tags(&a.id, vec!["Cocina".into(), "finde".into()], 20)
            .unwrap();
        store.add("Trabajo", "Revisar correo", 30).unwrap();

        assert_eq!(store.search("paella").len(), 1);
        assert_eq!(store.search("AZAFRAN").len(), 1);
        assert_eq!(store.search("cocina").len(), 1);
        assert_eq!(store.search("paella arroz").len(), 1);
        assert_eq!(store.search("paella correo").len(), 0);
        assert_eq!(store.search("  ").len(), 2);
        assert_eq!(store.search("").len(), 2);
    }

    #[test]
    fn actualizar_eliminar_y_etiquetas() {
        let dir = TempDir::new("operaciones");
        let mut store = NoteStore::open(dir.file("notes.json"));
        let note = store.add("Titulo", "Cuerpo", 10).unwrap();

        let updated = store.update(&note.id, "Nuevo", "Texto", 50).unwrap();
        assert_eq!(updated.title, "Nuevo");
        assert_eq!(updated.created_at, 10);
        assert_eq!(updated.updated_at, 50);

        let tagged = store
            .set_tags(
                &note.id,
                vec!["  rust ".into(), "".into(), "RUST".into(), "dux".into()],
                60,
            )
            .unwrap();
        assert_eq!(tagged.tags, vec!["rust", "dux"]);
        assert_eq!(tagged.updated_at, 60);

        assert!(matches!(
            store.update("inexistente", "x", "y", 1),
            Err(NoteError::NotFound(_))
        ));
        assert!(matches!(
            store.toggle_pin("inexistente"),
            Err(NoteError::NotFound(_))
        ));
        assert!(matches!(
            store.set_tags("inexistente", vec![], 1),
            Err(NoteError::NotFound(_))
        ));

        assert!(store.delete(&note.id).unwrap());
        assert!(!store.delete(&note.id).unwrap());
        assert!(store.is_empty());
        let reopened = NoteStore::open(dir.file("notes.json"));
        assert!(reopened.is_empty());
    }

    #[test]
    fn error_al_guardar_no_deja_cambios_en_memoria() {
        let dir = TempDir::new("error");
        // El archivo de destino es un directorio: la carga falla y el guardado tambien.
        let path = dir.file("notes.json");
        fs::create_dir(&path).unwrap();
        let mut store = NoteStore::open(&path);
        assert!(store.is_empty());
        assert!(matches!(store.status(), LoadStatus::Failed { .. }));
        assert!(store.add("No persistible", "", 10).is_err());
        assert!(store.is_empty());
    }
}
