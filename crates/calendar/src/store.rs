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
mod tests {
    use super::*;
    use crate::model::EventSource;
    use crate::time::local_to_ms;
    use chrono::NaiveDate;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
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
            let dir = std::env::temp_dir().join(format!("dux-calendar-{name}-{nanos}-{seq}"));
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

    fn local_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        let date = NaiveDate::from_ymd_opt(y, m, d).unwrap();
        local_to_ms(date.and_hms_opt(h, min, 0).unwrap())
    }

    #[test]
    fn nuevo_evento_valores_por_defecto_e_ids_unicos() {
        let first = CalendarEvent::new("Reunion", 1_000, 2_000);
        let second = CalendarEvent::new("Otra", 1_000, 500);
        assert!(first.id.starts_with('e'));
        assert_ne!(first.id, second.id);
        assert_eq!(first.start, 1_000);
        assert_eq!(first.end, 2_000);
        assert_eq!(second.end, 1_000);
        assert!(!first.all_day);
        assert_eq!(first.source, EventSource::Local);
        assert_eq!(first.duration_ms(), 1_000);
        assert_eq!(first.reminder_at(), None);
        assert!(!first.is_recurring());
    }

    #[test]
    fn recordatorio_y_duracion() {
        let mut event = CalendarEvent::new("Cita", 10_000_000, 10_000_000);
        event.reminder_minutes_before = Some(15);
        assert_eq!(event.reminder_at(), Some(10_000_000 - 15 * 60_000));
        event.rrule = Some("FREQ=DAILY".into());
        assert!(event.is_recurring());
    }

    #[test]
    fn archivo_ausente_empieza_vacio_y_persiste() {
        let dir = TempDir::new("persistencia");
        let path = dir.file("calendar.json");
        let mut store = CalendarStore::open(&path);
        assert!(store.is_empty());
        assert_eq!(store.status(), &LoadStatus::Missing);

        let event = store
            .add(CalendarEvent::new("Entrega", 1_000, 2_000))
            .unwrap();
        assert!(path.exists());
        assert!(!dir.file("calendar.json.tmp").exists());

        let reopened = CalendarStore::open(&path);
        assert_eq!(reopened.status(), &LoadStatus::Loaded);
        assert_eq!(reopened.get(&event.id), Some(&event));

        // Un id repetido al anadir no pisa el evento existente.
        let duplicate = store.add(event.clone()).unwrap();
        assert_ne!(duplicate.id, event.id);
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn corrupto_se_cuarentena() {
        let dir = TempDir::new("corrupto");
        let path = dir.file("calendar.json");
        fs::write(&path, "no json").unwrap();
        let store = CalendarStore::open(&path);
        assert!(store.is_empty());
        assert!(store.last_error().is_some());
        assert!(dir.file("calendar.json.bad").exists());
        assert!(!path.exists());
    }

    #[test]
    fn crud_y_orden_por_inicio() {
        let dir = TempDir::new("crud");
        let mut store = CalendarStore::open(dir.file("calendar.json"));
        let tarde = store
            .add(CalendarEvent::new("Tarde", 5_000, 6_000))
            .unwrap();
        let pronto = store
            .add(CalendarEvent::new("Pronto", 1_000, 4_000))
            .unwrap();

        let titles: Vec<&str> = store.list().into_iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, vec!["Pronto", "Tarde"]);

        let mut edited = tarde.clone();
        edited.title = "Tarde editada".into();
        edited.end = 1_500;
        store.update(edited).unwrap();
        assert_eq!(store.get(&tarde.id).unwrap().title, "Tarde editada");

        let mut missing = pronto;
        missing.id = "inexistente".into();
        assert!(matches!(
            store.update(missing),
            Err(CalendarError::NotFound(_))
        ));

        assert!(store.delete(&tarde.id).unwrap());
        assert!(!store.delete(&tarde.id).unwrap());
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn consultas_por_rango_dia_y_proximos() {
        let dir = TempDir::new("rangos");
        let mut store = CalendarStore::open(dir.file("calendar.json"));

        let day = local_ms(2026, 3, 15, 9, 0);
        let day_end = local_ms(2026, 3, 16, 0, 0);
        let manana = local_ms(2026, 3, 16, 10, 0);

        let en_curso = store
            .add(CalendarEvent::new("En curso", day, day + 3_600_000))
            .unwrap();
        // Termina justo a la medianoche anterior: no debe entrar en el dia.
        let day_start = local_day_bounds(day).0;
        store
            .add(CalendarEvent::new(
                "Antes",
                day_start - 3_600_000,
                day_start,
            ))
            .unwrap();
        let cero = store
            .add(CalendarEvent::new("Instante", day + 5_000, day + 5_000))
            .unwrap();
        let manana_event = store
            .add(CalendarEvent::new("Manana", manana, manana + 3_600_000))
            .unwrap();

        let ids = |list: Vec<&CalendarEvent>| -> Vec<String> {
            list.into_iter().map(|e| e.id.clone()).collect()
        };

        assert_eq!(
            ids(store.events_between(day, day_end)),
            vec![en_curso.id.clone(), cero.id.clone()]
        );
        // Rango vacio o invertido: nada.
        assert_eq!(ids(store.events_between(day, day)), Vec::<String>::new());
        assert_eq!(
            ids(store.events_between(day_end, day)),
            Vec::<String>::new()
        );
        assert_eq!(
            ids(store.events_on_day(day)),
            vec![en_curso.id.clone(), cero.id.clone()]
        );
        assert_eq!(
            ids(store.events_on_day(manana)),
            vec![manana_event.id.clone()]
        );
        // Un evento que ya empezo no es "proximo", aunque siga en curso.
        assert_eq!(
            ids(store.upcoming(day + 1, 3_600_000)),
            vec![cero.id.clone()]
        );
        assert_eq!(ids(store.upcoming(day, 0)), Vec::<String>::new());
        assert_eq!(
            ids(store.upcoming(day, manana - day + 1)),
            vec![
                en_curso.id.clone(),
                cero.id.clone(),
                manana_event.id.clone()
            ]
        );
    }

    #[test]
    fn error_al_guardar_no_deja_cambios_en_memoria() {
        let dir = TempDir::new("error");
        let path = dir.file("calendar.json");
        fs::create_dir(&path).unwrap();
        let mut store = CalendarStore::open(&path);
        assert!(matches!(store.status(), LoadStatus::Failed { .. }));
        assert!(store.add(CalendarEvent::new("x", 1, 2)).is_err());
        assert!(store.is_empty());
    }
}
