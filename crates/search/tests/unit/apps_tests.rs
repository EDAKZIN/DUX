use super::*;

fn fake(name: &str) -> AppEntry {
    AppEntry::new(
        name,
        PathBuf::from(format!(r"C:\Inicio\Programs\{name}.lnk")),
        Some(format!(r"C:\Program Files\{name}\{name}.exe")),
    )
}

#[test]
fn build_index_no_falla_en_esta_maquina() {
    let entries = build_index().expect("el índice de apps no debe fallar");
    assert!(entries.len() <= MAX_APP_FILES);
    for entry in &entries {
        assert!(!entry.name.is_empty());
        assert!(entry.path.is_absolute());
    }
}

#[test]
fn puntua_y_ordena_por_nombre_sin_tildes_ni_mayusculas() {
    let provider = AppsProvider::with_entries(vec![
        fake("WordPad"),
        fake("Microsoft Word"),
        fake("Código Visual"),
        fake("Calculadora"),
    ]);
    let results = provider.query("word", 10);
    assert_eq!(results.len(), 2);
    // "WordPad" empieza por la consulta y "Microsoft Word" la contiene como palabra.
    assert_eq!(results[0].title, "WordPad");
    assert_eq!(results[1].title, "Microsoft Word");
    assert!(results[0].score > results[1].score);

    let results = provider.query("codigo", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Código Visual");
    assert_eq!(results[0].kind, SearchKind::App);
    assert_eq!(results[0].launch, r"C:\Inicio\Programs\Código Visual.lnk");
    assert_eq!(
        results[0].subtitle,
        r"C:\Program Files\Código Visual\Código Visual.exe"
    );

    let results = provider.query("cv", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Código Visual");

    assert_eq!(provider.query("word", 1).len(), 1);
    assert!(provider.query("inexistente", 5).is_empty());
    assert!(provider.query("   ", 5).is_empty());
}

#[test]
fn new_no_bloquea_y_publica_el_indice_al_terminar() {
    let start = Instant::now();
    let provider = AppsProvider::new();
    let elapsed = start.elapsed();
    println!("AppsProvider::new volvió en {elapsed:?}");
    assert!(
        elapsed < Duration::from_millis(100),
        "AppsProvider::new bloqueó el hilo de UI: {elapsed:?}"
    );
    assert!(provider.wait_ready(Duration::from_secs(10)));
    assert_eq!(provider.len(), provider.entries().len());
    assert!(provider.len() <= MAX_APP_FILES);
    assert!(!provider.is_indexing());
}
