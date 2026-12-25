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
