use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

/// Espera a que el índice en segundo plano esté construido; falla si tarda demasiado.
fn listo(provider: &FilesProvider) {
    assert!(
        provider.wait_ready(Duration::from_secs(10)),
        "el índice de archivos no terminó a tiempo"
    );
}

fn temp_tree(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("dux-search-files-{name}-{nanos}"));
    let write = |relative: &str| {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"contenido de prueba").unwrap();
    };
    write("docs/informe_2026.pdf");
    write("docs/notas.txt");
    write("docs/sub/mas_notas.txt");
    write("src/main.rs");
    write("src/node_modules/notas_ocultas.txt");
    write("src/.git/notas_git.txt");
    write("src/target/notas_target.txt");
    write("raiz.txt");
    root
}

#[test]
fn busca_por_nombre_en_el_arbol_temporal() {
    let root = temp_tree("arbol");
    let provider = FilesProvider::new(vec![root.clone()]);
    // La primera consulta arranca el indexado en segundo plano y devuelve vacío.
    assert!(provider.query("INFORME", 10).is_empty());
    assert!(provider.is_indexing() || provider.index.version() > 0);
    listo(&provider);

    let results = provider.query("INFORME", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "informe_2026.pdf");
    assert_eq!(results[0].kind, SearchKind::File);
    assert_eq!(
        results[0].launch,
        root.join("docs").join("informe_2026.pdf").to_string_lossy()
    );
    assert_eq!(results[0].subtitle, root.join("docs").to_string_lossy());

    let results = provider.query("mas notas", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "mas_notas.txt");

    let results = provider.query("main", 10);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "main.rs");

    // Los directorios pesados se excluyen del recorrido.
    assert!(provider.query("ocultas", 10).is_empty());
    assert!(provider.query("git", 10).is_empty());
    assert!(provider.query("target", 10).is_empty());

    assert!(provider.query("   ", 10).is_empty());
    assert!(provider.query("informe", 0).is_empty());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn respeta_profundidad_limite_de_entradas_y_limite_de_tiempo() {
    let root = temp_tree("limites");
    // "mas_notas.txt" está a profundidad 3 desde la raíz (docs=1, sub=2, archivo=3).
    let provider =
        FilesProvider::new(vec![root.clone()]).with_limits(2, 100, Duration::from_secs(5));
    listo(&provider);
    assert!(provider.query("mas_notas", 10).is_empty());
    assert_eq!(provider.query("notas", 10).len(), 1);

    // Con una sola entrada visitada solo se alcanza a ver como mucho el primer archivo.
    let provider =
        FilesProvider::new(vec![root.clone()]).with_limits(10, 1, Duration::from_secs(5));
    listo(&provider);
    let results = provider.query("txt", 10);
    assert!(results.len() <= 1);

    // Tiempo agotado: no debe entrar en pánico ni devolver más que el límite.
    let provider = FilesProvider::new(vec![root.clone()]).with_limits(10, 100, Duration::ZERO);
    listo(&provider);
    assert!(provider.query("txt", 10).is_empty());

    let provider = FilesProvider::new(vec![root.clone()]);
    listo(&provider);
    assert_eq!(provider.query("txt", 2).len(), 2);
    assert!(provider.roots().len() == 1);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn raiz_inexistente_no_falla() {
    let provider = FilesProvider::new(vec![PathBuf::from(r"C:\ruta\que\no\existe\dux")]);
    listo(&provider);
    assert!(provider.query("cualquiera", 5).is_empty());
}

#[test]
fn consulta_indexada_es_rapida_y_no_bloquea_la_primera_vez() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("dux-search-files-rendimiento-{nanos}"));
    for folder in 0..12 {
        let dir = root.join(format!("carpeta_{folder:02}"));
        fs::create_dir_all(&dir).unwrap();
        for file in 0..100 {
            fs::write(
                dir.join(format!("documento_{folder:02}_{file:03}.txt")),
                b"x",
            )
            .unwrap();
        }
    }
    // Límite de tiempo amplio para que el árbol de prueba quede indexado entero aunque
    // la máquina o la compilación de depuración sean lentas.
    let provider = FilesProvider::new(vec![root.clone()]).with_limits(
        DEFAULT_MAX_DEPTH,
        DEFAULT_MAX_ENTRIES,
        Duration::from_secs(30),
    );
    let start = Instant::now();
    // La primera consulta solo arranca el indexado en segundo plano y vuelve rápido.
    let first = provider.query("documento_11_099", 50);
    let first_elapsed = start.elapsed();
    assert!(first.is_empty());
    assert!(
        first_elapsed < Duration::from_millis(20),
        "la primera consulta bloqueó: {first_elapsed:?}"
    );
    listo(&provider);

    let queries = ["documento_11_099", "documento_01", "doc", "zzz"];
    let mut total = Duration::ZERO;
    let mut max = Duration::ZERO;
    let mut count = 0u32;
    for _ in 0..5 {
        for query in queries {
            let start = Instant::now();
            let results = provider.query(query, 50);
            let elapsed = start.elapsed();
            total += elapsed;
            max = max.max(elapsed);
            count += 1;
            if query == "documento_11_099" {
                assert_eq!(results.len(), 1);
                assert_eq!(results[0].title, "documento_11_099.txt");
            }
        }
    }
    println!(
        "FilesProvider::query indexado (1200 archivos, {count} consultas): media {:?}, max {:?}",
        total / count,
        max
    );
    // La consulta solo puntúa el índice; no debe acercarse al antiguo límite de 150 ms.
    assert!(
        max < Duration::from_millis(100),
        "consulta indexada demasiado lenta: {max:?}"
    );
    fs::remove_dir_all(&root).unwrap();
}
