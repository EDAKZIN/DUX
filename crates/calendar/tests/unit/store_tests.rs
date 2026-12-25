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
