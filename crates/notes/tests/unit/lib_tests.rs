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
