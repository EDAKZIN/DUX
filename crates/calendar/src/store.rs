//! Almacen de eventos con persistencia JSON atomica y consultas por rango.

use std::fmt;
use std::path::{Path, PathBuf};

use dux_core::storage::{self, LoadResult, LoadStatus, StoreError};

use crate::model::CalendarEvent;
use crate::next_id;
use crate::time::{local_day_bounds, overlaps};

/// Error de una operacion sobre el almacen de eventos.
#[derive(Debug)]
pub enum CalendarError {
    NotFound(String),
    Store(StoreError),
}

impl fmt::Display for CalendarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalendarError::NotFound(id) => write!(f, "evento no encontrado: {id}"),
            CalendarError::Store(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for CalendarError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CalendarError::Store(error) => Some(error),
            CalendarError::NotFound(_) => None,
        }
    }
}

impl From<StoreError> for CalendarError {
    fn from(error: StoreError) -> Self {
        CalendarError::Store(error)
    }
}

/// Almacen de eventos con guardado JSON atomico. Cualquier cambio se persiste al momento;
/// si falla la escritura, la lista en memoria queda como estaba.
#[derive(Debug)]
pub struct CalendarStore {
    path: PathBuf,
    events: Vec<CalendarEvent>,
    status: LoadStatus,
}

impl CalendarStore {
    /// Abre el archivo; si no existe o esta corrupto, empieza con la lista vacia
    /// (el corrupto se mueve a `.bad`).
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let loaded = Self::load(&path);
        Self {
            path,
            events: loaded.data,
            status: loaded.status,
        }
    }

    /// Carga tolerante a fallos: nunca deja el almacen inutilizable.
    pub fn load(path: &Path) -> LoadResult<Vec<CalendarEvent>> {
        storage::load_or_recover::<Vec<CalendarEvent>>(path)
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
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Escribe la lista completa de forma atomica (`.tmp` + rename).
    pub fn save(&self) -> Result<(), StoreError> {
        storage::save(&self.path, &self.events)
    }

    fn commit(&mut self, next: Vec<CalendarEvent>) -> Result<(), StoreError> {
        let previous = std::mem::replace(&mut self.events, next);
        match self.save() {
            Ok(()) => Ok(()),
            Err(error) => {
                self.events = previous;
                Err(error)
            }
        }
    }

    /// Eventos ordenados por inicio ascendente, luego fin y id.
    pub fn list(&self) -> Vec<&CalendarEvent> {
        let mut list: Vec<&CalendarEvent> = self.events.iter().collect();
        list.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then_with(|| a.end.cmp(&b.end))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }

    pub fn get(&self, id: &str) -> Option<&CalendarEvent> {
        self.events.iter().find(|event| event.id == id)
    }

    /// Anade un evento. Si el id ya existe, genera uno nuevo para no pisar el anterior.
    pub fn add(&mut self, mut event: CalendarEvent) -> Result<CalendarEvent, CalendarError> {
        event.end = event.end.max(event.start);
        if self.events.iter().any(|existing| existing.id == event.id) {
            event.id = next_id('e', event.start, |id| {
                self.events.iter().any(|existing| existing.id == id)
            });
        }
        let mut next = self.events.clone();
        next.push(event.clone());
        self.commit(next)?;
        Ok(event)
    }

    /// Reemplaza el evento existente con el mismo `id`.
    pub fn update(&mut self, mut event: CalendarEvent) -> Result<CalendarEvent, CalendarError> {
        let mut next = self.events.clone();
        let slot = next
            .iter_mut()
            .find(|existing| existing.id == event.id)
            .ok_or_else(|| CalendarError::NotFound(event.id.clone()))?;
        event.end = event.end.max(event.start);
        *slot = event.clone();
        self.commit(next)?;
        Ok(event)
    }

    /// Devuelve `true` si el evento existia y se elimino.
    pub fn delete(&mut self, id: &str) -> Result<bool, CalendarError> {
        let mut next = self.events.clone();
        let Some(position) = next.iter().position(|event| event.id == id) else {
            return Ok(false);
        };
        next.remove(position);
        self.commit(next)?;
        Ok(true)
    }

    /// Eventos que se solapan con `[from, to)`, ordenados por inicio.
    /// No expande recurrencias: para eso usar `expand_range` sobre `list()`.
    pub fn events_between(&self, from: i64, to: i64) -> Vec<&CalendarEvent> {
        self.list()
            .into_iter()
            .filter(|event| overlaps(event.start, event.end, from, to))
            .collect()
    }

    /// Eventos que se solapan con el dia local que contiene `day_ms`.
    pub fn events_on_day(&self, day_ms: i64) -> Vec<&CalendarEvent> {
        let (from, to) = local_day_bounds(day_ms);
        self.events_between(from, to)
    }

    /// Eventos que empiezan en `[now, now + horizon)`, ordenados por inicio.
    /// No incluye eventos ya iniciados antes de `now`.
    pub fn upcoming(&self, now: i64, horizon: i64) -> Vec<&CalendarEvent> {
        let limit = now.saturating_add(horizon.max(0));
        if limit <= now {
            return Vec::new();
        }
        self.list()
            .into_iter()
            .filter(|event| event.start >= now && event.start < limit)
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/unit/store_tests.rs"]
mod tests;
