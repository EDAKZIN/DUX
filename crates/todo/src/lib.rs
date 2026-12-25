//! Tareas: modelo, orden, busqueda y almacenamiento JSON atomico.
//!
//! Las marcas de tiempo (`due_at`, `created_at`, `completed_at`) estan en milisegundos Unix.
//! El JSON usa `snake_case`: campos tal cual y prioridades `"low"`, `"normal"`, `"high"`.
//! Los ids tienen la forma `t<hex(now_ms)><hex(contador)>`, unicos por proceso y
//! comprobados contra las tareas existentes del almacen.

use std::cmp::Ordering;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use dux_core::storage::{self, LoadResult, LoadStatus, StoreError};
use serde::{Deserialize, Serialize};

pub mod panel;
pub use panel::{PanelAction, TodoFilter, TodoFocus, TodoPanel};

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_id(now_ms: i64, taken: impl Fn(&str) -> bool) -> String {
    loop {
        let seq = ID_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
        let id = format!("t{:x}{:x}", now_ms.max(0), seq);
        if !taken(&id) {
            return id;
        }
    }
}

/// Prioridad de una tarea. Por defecto `Normal`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

impl Priority {
    fn rank(self) -> u8 {
        match self {
            Priority::Low => 0,
            Priority::Normal => 1,
            Priority::High => 2,
        }
    }
}

/// Tarea individual. `created_at`, `due_at` y `completed_at` en milisegundos Unix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub due_at: Option<i64>,
    pub created_at: i64,
    #[serde(default)]
    pub completed_at: Option<i64>,
    #[serde(default)]
    pub priority: Priority,
}

impl TodoItem {
    /// Crea una tarea pendiente, sin notas, sin vencimiento y con prioridad normal.
    pub fn new(title: impl Into<String>, now_ms: i64) -> Self {
        Self {
            id: next_id(now_ms, |_| false),
            title: title.into(),
            notes: String::new(),
            done: false,
            due_at: None,
            created_at: now_ms,
            completed_at: None,
            priority: Priority::Normal,
        }
    }

    fn matches(&self, terms: &[String]) -> bool {
        let title = self.title.to_lowercase();
        let notes = self.notes.to_lowercase();
        terms
            .iter()
            .all(|term| title.contains(term) || notes.contains(term))
    }
}

fn search_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Orden de la lista: pendientes antes que completadas. Las pendientes van por
/// vencimiento ascendente (sin fecha al final), prioridad descendente y creacion;
/// las completadas, por `completed_at` descendente.
fn compare_items(a: &TodoItem, b: &TodoItem) -> Ordering {
    if a.done != b.done {
        return a.done.cmp(&b.done);
    }
    if a.done {
        return b
            .completed_at
            .cmp(&a.completed_at)
            .then_with(|| a.id.cmp(&b.id));
    }
    let due = match (a.due_at, b.due_at) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    due.then_with(|| b.priority.rank().cmp(&a.priority.rank()))
        .then_with(|| a.created_at.cmp(&b.created_at))
        .then_with(|| a.id.cmp(&b.id))
}

/// Error de una operacion sobre el almacen de tareas.
#[derive(Debug)]
pub enum TodoError {
    NotFound(String),
    Store(StoreError),
}

impl fmt::Display for TodoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TodoError::NotFound(id) => write!(f, "tarea no encontrada: {id}"),
            TodoError::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for TodoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TodoError::Store(error) => Some(error),
            TodoError::NotFound(_) => None,
        }
    }
}

impl From<StoreError> for TodoError {
    fn from(error: StoreError) -> Self {
        TodoError::Store(error)
    }
}

/// Almacen de tareas con guardado JSON atomico. Cualquier cambio se persiste al momento;
/// si falla la escritura, la lista en memoria queda como estaba.
#[derive(Debug)]
pub struct TodoStore {
    path: PathBuf,
    items: Vec<TodoItem>,
    status: LoadStatus,
}

impl TodoStore {
    /// Abre el archivo; si no existe o esta corrupto, empieza con la lista vacia
    /// (el corrupto se mueve a `.bad`).
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let loaded = Self::load(&path);
        Self {
            path,
            items: loaded.data,
            status: loaded.status,
        }
    }

    /// Carga tolerante a fallos: nunca deja el almacen inutilizable.
    pub fn load(path: &Path) -> LoadResult<Vec<TodoItem>> {
        storage::load_or_recover::<Vec<TodoItem>>(path)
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
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Escribe la lista completa de forma atomica (`.tmp` + rename).
    pub fn save(&self) -> Result<(), StoreError> {
        storage::save(&self.path, &self.items)
    }

    fn commit(&mut self, next: Vec<TodoItem>) -> Result<(), StoreError> {
        let previous = std::mem::replace(&mut self.items, next);
        match self.save() {
            Ok(()) => Ok(()),
            Err(error) => {
                self.items = previous;
                Err(error)
            }
        }
    }

    /// Lista ordenada: pendientes antes que completadas; pendientes por vencimiento
    /// (sin fecha al final) y prioridad descendente; completadas por `completed_at` descendente.
    pub fn list(&self) -> Vec<&TodoItem> {
        let mut list: Vec<&TodoItem> = self.items.iter().collect();
        list.sort_by(|a, b| compare_items(a, b));
        list
    }

    pub fn get(&self, id: &str) -> Option<&TodoItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Tareas pendientes en orden de lista.
    pub fn pending(&self) -> Vec<&TodoItem> {
        self.list().into_iter().filter(|item| !item.done).collect()
    }

    /// Pendientes con `due_at < now_ms`.
    pub fn overdue(&self, now_ms: i64) -> Vec<&TodoItem> {
        self.pending()
            .into_iter()
            .filter(|item| item.due_at.is_some_and(|due| due < now_ms))
            .collect()
    }

    /// Pendientes que vencen entre `now_ms` y `now_ms + horizon_ms` (ambos inclusive).
    /// Con un horizonte negativo devuelve una lista vacia.
    pub fn due_soon(&self, now_ms: i64, horizon_ms: i64) -> Vec<&TodoItem> {
        if horizon_ms < 0 {
            return Vec::new();
        }
        let limit = now_ms.saturating_add(horizon_ms);
        self.pending()
            .into_iter()
            .filter(|item| item.due_at.is_some_and(|due| due >= now_ms && due <= limit))
            .collect()
    }

    /// Busca sin distinguir mayusculas en titulo y notas (incluye completadas).
    /// Todos los terminos separados por espacios deben aparecer; consulta vacia devuelve todo.
    pub fn search(&self, query: &str) -> Vec<&TodoItem> {
        let terms = search_terms(query);
        self.list()
            .into_iter()
            .filter(|item| item.matches(&terms))
            .collect()
    }

    pub fn add(&mut self, title: impl Into<String>, now_ms: i64) -> Result<TodoItem, TodoError> {
        let mut item = TodoItem::new(title, now_ms);
        if self.items.iter().any(|existing| existing.id == item.id) {
            item.id = next_id(now_ms, |id| self.items.iter().any(|i| i.id == id));
        }
        let mut next = self.items.clone();
        next.push(item.clone());
        self.commit(next)?;
        Ok(item)
    }

    /// Reemplaza la tarea existente con el mismo `id` por todos sus campos.
    pub fn update(&mut self, item: TodoItem) -> Result<TodoItem, TodoError> {
        let mut next = self.items.clone();
        let slot = next
            .iter_mut()
            .find(|existing| existing.id == item.id)
            .ok_or_else(|| TodoError::NotFound(item.id.clone()))?;
        *slot = item.clone();
        self.commit(next)?;
        Ok(item)
    }

    /// Devuelve `true` si la tarea existia y se elimino.
    pub fn delete(&mut self, id: &str) -> Result<bool, TodoError> {
        let mut next = self.items.clone();
        let Some(position) = next.iter().position(|item| item.id == id) else {
            return Ok(false);
        };
        next.remove(position);
        self.commit(next)?;
        Ok(true)
    }

    /// Alterna completada/pendiente. Al completar guarda `completed_at = now_ms`;
    /// al descompletar lo limpia.
    pub fn toggle(&mut self, id: &str, now_ms: i64) -> Result<TodoItem, TodoError> {
        let mut next = self.items.clone();
        let item = next
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| TodoError::NotFound(id.to_string()))?;
        if item.done {
            item.done = false;
            item.completed_at = None;
        } else {
            item.done = true;
            item.completed_at = Some(now_ms);
        }
        let updated = item.clone();
        self.commit(next)?;
        Ok(updated)
    }

    /// Fija o limpia (`None`) la fecha de vencimiento.
    pub fn set_due(&mut self, id: &str, due_ms: Option<i64>) -> Result<TodoItem, TodoError> {
        let mut next = self.items.clone();
        let item = next
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| TodoError::NotFound(id.to_string()))?;
        item.due_at = due_ms;
        let updated = item.clone();
        self.commit(next)?;
        Ok(updated)
    }

    /// Elimina todas las tareas completadas y devuelve cuantas se borraron.
    pub fn clear_completed(&mut self) -> Result<usize, TodoError> {
        let next: Vec<TodoItem> = self
            .items
            .iter()
            .filter(|item| !item.done)
            .cloned()
            .collect();
        let removed = self.items.len() - next.len();
        if removed == 0 {
            return Ok(0);
        }
        self.commit(next)?;
        Ok(removed)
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
            let seq = TEMP_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
            let dir = std::env::temp_dir().join(format!("dux-todo-{name}-{nanos}-{seq}"));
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
    fn nueva_tarea_valores_por_defecto_e_ids_unicos() {
        let first = TodoItem::new("Comprar", 1_700_000_000_000);
        let second = TodoItem::new("Llamar", 1_700_000_000_000);
        assert!(first.id.starts_with('t'));
        assert_ne!(first.id, second.id);
        assert_eq!(first.created_at, 1_700_000_000_000);
        assert!(!first.done);
        assert_eq!(first.priority, Priority::Normal);
        assert_eq!(first.due_at, None);
        assert_eq!(first.completed_at, None);
        assert!(first.notes.is_empty());
    }

    #[test]
    fn prioridades_se_serializan_en_snake_case() {
        let json = serde_json::to_string(&Priority::High).unwrap();
        assert_eq!(json, "\"high\"");
        let parsed: Priority = serde_json::from_str("\"low\"").unwrap();
        assert_eq!(parsed, Priority::Low);
        assert_eq!(Priority::default(), Priority::Normal);
    }

    #[test]
    fn lista_ordenada_pendientes_por_vencimiento_y_prioridad_luego_completadas() {
        let dir = TempDir::new("orden");
        let mut store = TodoStore::open(dir.file("todo.json"));

        let sin_fecha = store.add("sin fecha", 10).unwrap();
        let pronto_baja = store.add("pronto baja", 20).unwrap();
        let pronto_alta = store.add("pronto alta", 30).unwrap();
        let pronto_normal = store.add("pronto normal", 40).unwrap();
        let tarde = store.add("tarde", 50).unwrap();

        store.set_due(&pronto_baja.id, Some(1_000)).unwrap();
        store.set_due(&pronto_alta.id, Some(1_000)).unwrap();
        store.set_due(&pronto_normal.id, Some(1_000)).unwrap();
        store.set_due(&tarde.id, Some(2_000)).unwrap();

        let mut alta = store.get(&pronto_alta.id).unwrap().clone();
        alta.priority = Priority::High;
        store.update(alta).unwrap();
        let mut baja = store.get(&pronto_baja.id).unwrap().clone();
        baja.priority = Priority::Low;
        store.update(baja).unwrap();

        let completada_vieja = store.add("completada vieja", 60).unwrap();
        let completada_nueva = store.add("completada nueva", 70).unwrap();
        store.toggle(&completada_vieja.id, 500).unwrap();
        store.toggle(&completada_nueva.id, 900).unwrap();

        let titles: Vec<&str> = store.list().into_iter().map(|i| i.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "pronto alta",
                "pronto normal",
                "pronto baja",
                "tarde",
                "sin fecha",
                "completada nueva",
                "completada vieja",
            ]
        );
        assert_eq!(store.pending().len(), 5);
        assert_eq!(sin_fecha.due_at, None);
    }

    #[test]
    fn toggle_marca_y_limpia_completed_at() {
        let dir = TempDir::new("toggle");
        let mut store = TodoStore::open(dir.file("todo.json"));
        let item = store.add("Tarea", 100).unwrap();

        let done = store.toggle(&item.id, 250).unwrap();
        assert!(done.done);
        assert_eq!(done.completed_at, Some(250));

        let undone = store.toggle(&item.id, 300).unwrap();
        assert!(!undone.done);
        assert_eq!(undone.completed_at, None);

        assert!(matches!(
            store.toggle("inexistente", 1),
            Err(TodoError::NotFound(_))
        ));
    }

    #[test]
    fn vencidas_y_proximas_a_vencer() {
        let dir = TempDir::new("vencimientos");
        let mut store = TodoStore::open(dir.file("todo.json"));
        let pasada = store.add("pasada", 1).unwrap();
        let justo_ahora = store.add("ahora", 2).unwrap();
        let cercana = store.add("cercana", 3).unwrap();
        let limite = store.add("limite", 4).unwrap();
        let lejana = store.add("lejana", 5).unwrap();
        let hecha = store.add("hecha", 6).unwrap();

        store.set_due(&pasada.id, Some(999)).unwrap();
        store.set_due(&justo_ahora.id, Some(1_000)).unwrap();
        store.set_due(&cercana.id, Some(1_500)).unwrap();
        store.set_due(&limite.id, Some(2_000)).unwrap();
        store.set_due(&lejana.id, Some(2_001)).unwrap();
        store.set_due(&hecha.id, Some(1_200)).unwrap();
        store.toggle(&hecha.id, 900).unwrap();

        let overdue: Vec<&str> = store
            .overdue(1_000)
            .iter()
            .map(|i| i.title.as_str())
            .collect();
        assert_eq!(overdue, vec!["pasada"]);

        let soon: Vec<&str> = store
            .due_soon(1_000, 1_000)
            .iter()
            .map(|i| i.title.as_str())
            .collect();
        assert_eq!(soon, vec!["ahora", "cercana", "limite"]);

        assert!(store.due_soon(1_000, -5).is_empty());
        let ahora: Vec<&str> = store
            .due_soon(1_000, 0)
            .iter()
            .map(|i| i.title.as_str())
            .collect();
        assert_eq!(ahora, vec!["ahora"]);
    }

    #[test]
    fn buscar_actualizar_eliminar_y_limpiar_completadas() {
        let dir = TempDir::new("operaciones");
        let mut store = TodoStore::open(dir.file("todo.json"));
        let primera = store.add("Estudiar RUST", 10).unwrap();
        let segunda = store.add("Regar plantas", 20).unwrap();

        let mut editada = store.get(&primera.id).unwrap().clone();
        editada.title = "Estudiar Rust".into();
        editada.notes = "Capitulo de ownership".into();
        store.update(editada).unwrap();

        assert_eq!(store.search("ownership").len(), 1);
        assert_eq!(store.search("rust capitulo").len(), 1);
        assert_eq!(store.search("plantas").len(), 1);
        assert_eq!(store.search("").len(), 2);

        store.toggle(&primera.id, 50).unwrap();
        assert_eq!(store.clear_completed().unwrap(), 1);
        assert_eq!(store.clear_completed().unwrap(), 0);
        assert_eq!(store.list().len(), 1);
        assert!(store.get(&primera.id).is_none());
        assert!(store.get(&segunda.id).is_some());

        assert!(store.delete(&segunda.id).unwrap());
        assert!(!store.delete(&segunda.id).unwrap());
        assert!(store.is_empty());

        assert!(matches!(
            store.set_due("inexistente", Some(1)),
            Err(TodoError::NotFound(_))
        ));
        let mut fantasma = TodoItem::new("x", 1);
        fantasma.id = "inexistente".into();
        assert!(matches!(
            store.update(fantasma),
            Err(TodoError::NotFound(_))
        ));
    }

    #[test]
    fn persiste_y_recupera_corruptos() {
        let dir = TempDir::new("persistencia");
        let path = dir.file("todo.json");

        let mut store = TodoStore::open(&path);
        assert_eq!(store.status(), &LoadStatus::Missing);
        let item = store.add("Persistente", 10).unwrap();
        store.set_due(&item.id, Some(99)).unwrap();
        store.toggle(&item.id, 20).unwrap();

        let reopened = TodoStore::open(&path);
        assert_eq!(reopened.status(), &LoadStatus::Loaded);
        let loaded = reopened.get(&item.id).unwrap();
        assert!(loaded.done);
        assert_eq!(loaded.due_at, Some(99));
        assert_eq!(loaded.completed_at, Some(20));

        let corrupt = dir.file("corrupto.json");
        fs::write(&corrupt, "[{\"id\": 3}]").unwrap();
        let recovered = TodoStore::open(&corrupt);
        assert!(recovered.is_empty());
        assert!(recovered.last_error().is_some());
        assert!(dir.file("corrupto.json.bad").exists());
        assert!(!corrupt.exists());
    }

    #[test]
    fn error_al_guardar_no_deja_cambios_en_memoria() {
        let dir = TempDir::new("error");
        let path = dir.file("todo.json");
        fs::create_dir(&path).unwrap();
        let mut store = TodoStore::open(&path);
        assert!(matches!(store.status(), LoadStatus::Failed { .. }));
        assert!(store.add("No persistible", 10).is_err());
        assert!(store.is_empty());
    }
}
