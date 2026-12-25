use super::*;
use std::sync::{Mutex, OnceLock};

fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let guard = LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _ = dux_core::i18n::set_language("es");
    guard
}

#[test]
fn busca_por_nombre_traducido_y_prioriza_sobre_descripcion() {
    let _guard = lock();
    // Claves reales del catálogo: "Isla" como nombre y un texto que menciona "isla".
    let provider = ToolNameProvider::new(vec![
        ToolEntry::new("demo.isla", "settings.island", "settings.general.hint"),
        ToolEntry::new("demo.otra", "settings.title", "settings.island.hint"),
    ]);
    let results = provider.query("isla", 10);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].launch, "tool:demo.isla");
    assert_eq!(results[1].launch, "tool:demo.otra");
    assert!(results[0].score > results[1].score);
    assert_eq!(results[0].kind, SearchKind::Tool);
    assert_eq!(results[0].title, "Isla");
    assert!(results[1].subtitle.contains("isla"));
}

#[test]
fn busca_por_id_y_respeta_el_limite() {
    let _guard = lock();
    let provider = ToolNameProvider::new(vec![
        ToolEntry::new(
            "image.convert",
            "clave.inexistente.a",
            "clave.inexistente.b",
        ),
        ToolEntry::new("image.resize", "clave.inexistente.c", "clave.inexistente.d"),
    ]);
    let results = provider.query("convert", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].launch, "tool:image.convert");
    assert_eq!(results[0].id, "tool:image.convert");

    let results = provider.query("image", 10);
    assert_eq!(results.len(), 2);
    assert_eq!(provider.query("image", 1).len(), 1);
    assert!(provider.query("palabras", 5).is_empty());
    assert!(provider.query("image", 0).is_empty());
    assert!(provider.query("   ", 5).is_empty());
}

#[test]
fn id_con_separadores_se_compara_como_palabras() {
    assert_eq!(id_as_text("image.convert"), "image convert");
    assert_eq!(id_as_text("simple"), "simple");
}
