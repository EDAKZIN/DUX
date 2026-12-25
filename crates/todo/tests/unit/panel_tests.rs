use super::*;
use crate::TodoStore;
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
        let dir = std::env::temp_dir().join(format!("dux-todo-panel-{name}-{nanos}-{seq}"));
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

fn store_with(names: &[&str]) -> (TempDir, TodoStore) {
    let dir = TempDir::new("store");
    let mut store = TodoStore::open(dir.file("todo.json"));
    for (index, name) in names.iter().enumerate() {
        store.add(*name, 100 + index as i64).unwrap();
    }
    (dir, store)
}

fn ids(store: &TodoStore) -> Vec<String> {
    store
        .list()
        .into_iter()
        .map(|item| item.id.clone())
        .collect()
}

#[test]
fn nueva_tarea_desde_el_campo_con_enter_y_boton() {
    let (_dir, store) = store_with(&[]);
    let mut panel = TodoPanel::new(store);
    assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
    assert!(!panel.key(VK_RETURN, false, false), "vacio no crea nada");
    assert!(panel.paste("Comprar pan"));
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.store().len(), 1);
    let id = panel.selected_id().unwrap().to_string();
    assert_eq!(panel.store().get(&id).unwrap().title, "Comprar pan");
    assert_eq!(panel.new_task.edit.text(), "");
    assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
    // Boton "+ Anadir" con la logica publica.
    assert!(panel.paste("Llamar"));
    assert!(panel.add_from_input());
    assert_eq!(panel.store().len(), 2);
    assert!(!panel.add_from_input(), "campo vacio no crea");
    assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
}

#[test]
fn filtros_y_rotacion() {
    let (_dir, store) = store_with(&["A", "B"]);
    let order = ids(&store);
    let mut panel = TodoPanel::new(store);
    assert_eq!(panel.filter(), TodoFilter::All);
    assert!(panel.toggle_index(1));
    assert_eq!(panel.visible_ids(), &order[..]);
    assert!(panel.cycle_filter());
    assert_eq!(panel.filter(), TodoFilter::Pending);
    assert_eq!(panel.visible_ids(), &order[..1]);
    assert!(panel.cycle_filter());
    assert_eq!(panel.filter(), TodoFilter::Done);
    assert_eq!(panel.visible_ids(), &order[1..2]);
    assert!(!panel.set_filter(TodoFilter::Done));
    assert!(panel.cycle_filter());
    assert_eq!(panel.filter(), TodoFilter::All);
}

#[test]
fn alternar_eliminar_y_limpiar_completadas() {
    let (_dir, store) = store_with(&["A", "B", "C"]);
    let order = ids(&store);
    let mut panel = TodoPanel::new(store);
    assert!(panel.toggle_index(1));
    assert!(panel.store().get(&order[1]).unwrap().done);
    // Pendientes primero: A, C y luego la completada B.
    assert_eq!(
        panel.visible_ids(),
        &[order[0].clone(), order[2].clone(), order[1].clone()]
    );
    assert!(panel.delete_index(1));
    assert!(panel.store().get(&order[2]).is_none());
    assert_eq!(panel.store().len(), 2);
    assert_eq!(panel.clear_completed(), 1);
    assert_eq!(panel.store().len(), 1);
    assert_eq!(panel.clear_completed(), 0);
    assert_eq!(panel.visible_ids(), &[order[0].clone()]);
}

#[test]
fn eliminar_la_seleccionada_pasa_a_la_siguiente_o_vacia() {
    let (_dir, store) = store_with(&["A", "B"]);
    let order = ids(&store);
    let mut panel = TodoPanel::new(store);
    assert_eq!(panel.selected_id(), Some(order[0].as_str()));
    assert!(panel.delete_index(0));
    assert_eq!(panel.selected_id(), Some(order[1].as_str()));
    assert!(panel.delete_index(0));
    assert_eq!(panel.selected_id(), None);
    assert!(panel.store().is_empty());
    assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
}

#[test]
fn editar_detalle_prioridad_y_vencimiento() {
    let (_dir, store) = store_with(&["Tarea"]);
    let id = ids(&store)[0].clone();
    let mut panel = TodoPanel::new(store);
    assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
    // Tab: Nueva tarea -> Titulo -> Notas -> Vencimiento.
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(TodoFocus::Title));
    assert!(panel.char_input('!'));
    assert_eq!(panel.store().get(&id).unwrap().title, "Tarea!");
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.focus(), Some(TodoFocus::Notes));
    assert!(panel.paste("Detalle\nlinea 2"));
    assert_eq!(panel.store().get(&id).unwrap().notes, "Detalle\nlinea 2");

    assert!(panel.set_priority(Priority::High));
    assert_eq!(panel.store().get(&id).unwrap().priority, Priority::High);
    assert!(!panel.set_priority(Priority::High));

    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(TodoFocus::Due));
    assert!(panel.set_due_text("25/12 18:00"));
    assert!(!panel.due_invalid());
    assert!(panel.due_preview_ms().is_some());
    assert_eq!(
        panel.store().get(&id).unwrap().due_at,
        None,
        "escribir no persiste hasta aplicar"
    );
    let expected_before = dux_core::natural::parse("25/12 18:00", Local::now().naive_local())
        .and_then(|naive| Local.from_local_datetime(&naive).earliest())
        .map(|dt| dt.timestamp_millis());
    assert!(panel.key(VK_RETURN, false, false));
    let expected_after = dux_core::natural::parse("25/12 18:00", Local::now().naive_local())
        .and_then(|naive| Local.from_local_datetime(&naive).earliest())
        .map(|dt| dt.timestamp_millis());
    let due = panel.store().get(&id).unwrap().due_at.expect("aplicada");
    assert!(Some(due) == expected_before || Some(due) == expected_after);
    assert_eq!(panel.due_preview_ms(), Some(due));

    // Texto invalido: no modifica la tarea y marca error.
    assert!(panel.set_due_text("no es una fecha"));
    assert!(panel.due_invalid());
    assert!(!panel.apply_due());
    assert_eq!(panel.store().get(&id).unwrap().due_at, Some(due));

    // Vacio = sin fecha.
    assert!(panel.set_due_text(""));
    assert!(panel.apply_due());
    assert_eq!(panel.store().get(&id).unwrap().due_at, None);
    assert_eq!(panel.due_preview_ms(), None);

    // Al salir del campo con Tab se aplica el texto pendiente.
    assert!(panel.set_due_text("manana 09:00"));
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(TodoFocus::NewTask));
    assert!(panel.store().get(&id).unwrap().due_at.is_some());
}

#[test]
fn copiar_y_pegar_en_campos_enfocados() {
    let (_dir, store) = store_with(&["Hola"]);
    let id = ids(&store)[0].clone();
    let mut panel = TodoPanel::new(store);
    assert!(panel.paste("Nueva"));
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(TodoFocus::Title));
    assert!(panel.key(VK_A, true, false));
    assert_eq!(panel.copy().as_deref(), Some("Hola"));
    assert!(panel.paste("Editada"));
    assert_eq!(panel.store().get(&id).unwrap().title, "Editada");
    assert!(panel.key(VK_TAB, false, false));
    assert!(panel.paste("Notas"));
    assert_eq!(panel.store().get(&id).unwrap().notes, "Notas");
    assert!(panel.key(VK_TAB, false, false));
    assert!(panel.paste("25/12 10:00"));
    assert!(panel.key(VK_A, true, false));
    assert_eq!(panel.copy().as_deref(), Some("25/12 10:00"));
    // Ctrl+Z en el vencimiento se refleja en la vista previa.
    assert!(panel.key(VK_Z, true, false));
    assert_eq!(panel.detail_due.edit.text(), "");
    assert!(!panel.due_invalid());
    assert!(panel.key(VK_Y, true, false));
    assert_eq!(panel.detail_due.edit.text(), "25/12 10:00");
}

#[test]
fn sin_dibujar_teclas_y_rueda_no_aplican() {
    let (dir, store) = store_with(&["A"]);
    let mut panel = TodoPanel::new(store);
    assert!(!panel.wheel(120));
    assert!(!panel.key(0x20, false, false));
    let mut empty = TodoPanel::new(TodoStore::open(dir.file("vacio.json")));
    assert_eq!(empty.focus(), Some(TodoFocus::NewTask));
    assert_eq!(empty.selected_id(), None);
    assert!(!empty.key(VK_TAB, false, false), "solo hay un campo");
    assert!(!empty.key(VK_TAB, true, false));
    assert_eq!(empty.click(0.0, 0.0), None);
    assert!(!empty.set_priority(Priority::High));
    assert!(!empty.set_due_text("manana"));
    assert!(!empty.apply_due());
}

#[test]
fn is_typing_y_columnas_embebidas() {
    let (_dir, store) = store_with(&["A"]);
    let mut panel = TodoPanel::new(store);
    // Todos los campos enfocables (nueva tarea, titulo, notas, vencimiento) son de texto.
    assert!(panel.is_typing());
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus(), Some(TodoFocus::Title));
    assert!(panel.is_typing());
    // A 576 DIP de ancho (548 utiles) el detalle va en dos columnas.
    assert!(embed_two_columns(576.0 - 2.0 * EMBED_PAD));
    assert!(!embed_two_columns(459.0 - 2.0 * EMBED_PAD));
}
