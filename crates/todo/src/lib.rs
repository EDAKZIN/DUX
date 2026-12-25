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
#[path = "../tests/unit/lib_tests.rs"]
mod tests;
