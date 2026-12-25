use super::*;
use crate::NoteStore;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dux-notes-panel-{name}-{nanos}-{seq}"));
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

fn store_with(names: &[&str]) -> (TempDir, NoteStore) {
    let dir = TempDir::new("store");
    let mut store = NoteStore::open(dir.file("notes.json"));
    for (index, name) in names.iter().enumerate() {
        store.add(*name, "", 100 + index as i64).unwrap();
    }
    (dir, store)
}

#[test]
fn nueva_nota_se_guarda_y_queda_seleccionada() {
    let (dir, store) = store_with(&["Primera"]);
    let mut panel = NotesPanel::new(store);
    assert_eq!(panel.focus(), Some(NotesFocus::Title));
    assert!(panel.new_note());
    assert_eq!(panel.store().len(), 2);
    let id = panel.selected_id().unwrap().to_string();
    assert!(panel.store().get(&id).is_some());
    assert_eq!(panel.focus(), Some(NotesFocus::Title));
    // Al reabrir el archivo la nota vacia persiste.
    let reopened = NoteStore::open(dir.file("notes.json"));
    assert_eq!(reopened.len(), 2);
    assert!(reopened.get(&id).is_some());
}

#[test]
fn editar_titulo_y_cuerpo_autoguarda_en_el_store() {
    let (dir, store) = store_with(&["Original"]);
    let id = store.list()[0].id.clone();
    let mut panel = NotesPanel::new(store);
    assert_eq!(panel.selected_id(), Some(id.as_str()));

    assert!(panel.char_input('!'));
    assert_eq!(panel.store().get(&id).unwrap().title, "Original!");
    // Tab pasa al cuerpo y lo editado se guarda.
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(NotesFocus::Body));
    assert!(panel.paste("Linea 1\nLinea 2"));
    let note = panel.store().get(&id).unwrap();
    assert_eq!(note.body, "Linea 1\nLinea 2");

    // Enter en el titulo pasa al cuerpo.
    panel.key(VK_TAB, false, false);
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(NotesFocus::Title));
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.focus(), Some(NotesFocus::Body));

    let reopened = NoteStore::open(dir.file("notes.json"));
    assert_eq!(reopened.get(&id).unwrap().body, "Linea 1\nLinea 2");
    assert_eq!(reopened.get(&id).unwrap().title, "Original!");
}

#[test]
fn busqueda_filtra_en_vivo_y_ajusta_seleccion() {
    let (_dir, store) = store_with(&["Receta de paella", "Informe mensual"]);
    let mut panel = NotesPanel::new(store);
    assert_eq!(panel.visible_ids().len(), 2);
    assert!(panel.set_search("paella"));
    assert_eq!(panel.visible_ids().len(), 1);
    let target = panel.visible_ids()[0].clone();
    assert_eq!(panel.selected_id(), Some(target.as_str()));
    assert!(!panel.select(1), "solo hay una nota filtrada");
    assert!(panel.set_search("no existe"));
    assert!(panel.visible_ids().is_empty());
    assert_eq!(panel.selected_id(), None);
    assert_eq!(panel.focus(), Some(NotesFocus::Search));
    assert!(panel.set_search(""));
    assert_eq!(panel.visible_ids().len(), 2);
    assert!(panel.selected_id().is_some());
}

#[test]
fn eliminar_requiere_doble_clic_y_limpia_confirmacion() {
    let (_dir, store) = store_with(&["A", "B"]);
    let mut panel = NotesPanel::new(store);
    panel.select(0);
    let first = panel.selected_id().unwrap().to_string();
    assert!(!panel.delete_selected());
    assert_eq!(panel.store().len(), 2);
    assert_eq!(panel.confirm_delete.as_deref(), Some(first.as_str()));
    // Otra accion limpia la confirmacion.
    panel.toggle_pin_selected();
    assert_eq!(panel.confirm_delete, None);
    assert!(!panel.delete_selected());
    assert_eq!(panel.store().len(), 2);
    assert!(panel.delete_selected());
    assert_eq!(panel.store().len(), 1);
    assert!(panel.store().get(&first).is_none());
    assert!(panel.selected_id().is_some());
    // Borrar la ultima deja el editor vacio y el foco en la busqueda.
    assert!(!panel.delete_selected());
    assert!(panel.delete_selected());
    assert!(panel.store().is_empty());
    assert_eq!(panel.selected_id(), None);
    assert_eq!(panel.focus(), Some(NotesFocus::Search));
}

#[test]
fn fijar_mueve_la_nota_arriba_sin_cambiar_seleccion() {
    let (_dir, store) = store_with(&["A", "B"]);
    let mut panel = NotesPanel::new(store);
    let b_id = panel.visible_ids()[1].clone();
    assert!(panel.select(1));
    assert_eq!(panel.selected_id(), Some(b_id.as_str()));
    assert!(panel.toggle_pin_selected());
    assert!(panel.store().get(&b_id).unwrap().pinned);
    assert_eq!(panel.visible_ids()[0], b_id);
    assert_eq!(panel.selected_id(), Some(b_id.as_str()));
    assert!(panel.toggle_pin_selected());
    assert!(!panel.store().get(&b_id).unwrap().pinned);
}

#[test]
fn copiar_y_pegar_en_campos_enfocados() {
    let (_dir, store) = store_with(&["Hola"]);
    let id = store.list()[0].id.clone();
    let mut panel = NotesPanel::new(store);
    // Foco inicial en el titulo; Ctrl+A selecciona todo y copy devuelve el texto.
    assert!(panel.key(VK_A, true, false));
    assert_eq!(panel.copy().as_deref(), Some("Hola"));
    assert!(panel.paste("Adios"));
    assert_eq!(panel.store().get(&id).unwrap().title, "Adios");
    assert_eq!(
        panel.copy(),
        None,
        "pegar coloca el cursor al final sin seleccion"
    );
    // Al pegar se sustituye la seleccion previa.
    assert!(panel.key(VK_HOME, false, false));
    assert!(panel.key(VK_RIGHT, false, true));
    assert_eq!(panel.copy().as_deref(), Some("A"));
    assert!(panel.paste("O"));
    assert_eq!(panel.store().get(&id).unwrap().title, "Odios");
    // Deshacer y rehacer se guardan igualmente.
    assert!(panel.key(VK_Z, true, false));
    assert_eq!(panel.store().get(&id).unwrap().title, "Adios");
    assert!(panel.key(VK_Y, true, false));
    assert_eq!(panel.store().get(&id).unwrap().title, "Odios");
    // Cuerpo y busqueda.
    assert!(panel.key(VK_TAB, false, false));
    assert!(panel.paste("Cuerpo"));
    assert_eq!(panel.store().get(&id).unwrap().body, "Cuerpo");
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(NotesFocus::Search));
    assert!(panel.paste("Odios"));
    assert_eq!(panel.visible_ids().len(), 1);
    assert!(panel.key(VK_A, true, false));
    assert_eq!(panel.copy().as_deref(), Some("Odios"));
}

#[test]
fn teclado_y_rueda_no_cambian_nada_si_no_aplica() {
    let (dir, store) = store_with(&["A"]);
    let mut panel = NotesPanel::new(store);
    assert!(!panel.wheel(120), "sin dibujar no hay viewport");
    assert!(!panel.key(0x20, false, false));
    assert!(!panel.char_input('\n'), "el titulo es de una linea");
    let mut panel = NotesPanel::new(NoteStore::open(dir.file("vacio.json")));
    assert_eq!(panel.focus(), Some(NotesFocus::Search));
    assert!(!panel.key(VK_TAB, true, false));
    assert!(panel.char_input('x'), "la busqueda si admite texto");
    assert_eq!(panel.selected_id(), None);
    assert_eq!(panel.store().len(), 0);
    assert!(!panel.paste(""));
}

#[test]
fn is_typing_y_lista_embebida() {
    let (_dir, store) = store_with(&["A"]);
    let mut panel = NotesPanel::new(store);
    // Los tres campos (busqueda, titulo, cuerpo) son de texto: con foco siempre escribe.
    assert!(panel.is_typing());
    assert!(panel.key(VK_TAB, false, false));
    assert!(panel.is_typing());
    assert!(panel.key(VK_TAB, false, false));
    assert!(panel.is_typing());
    // La lista embebida se oculta por debajo de 480 DIP.
    assert!(embed_shows_list(596.0));
    assert!(embed_shows_list(480.0));
    assert!(!embed_shows_list(479.0));
}
