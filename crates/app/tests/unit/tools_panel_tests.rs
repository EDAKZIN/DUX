use super::*;
use dux_core::i18n::translate;

fn translate_es(key: &str) -> String {
    translate("es", key)
}

fn temp_recent(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "dux-tools-panel-{name}-{}.json",
        std::process::id()
    ))
}

fn panel(name: &str) -> ToolsPanel {
    let registry = ToolRegistry::with_builtin();
    ToolsPanel::new(&registry, Vec::new(), temp_recent(name), None)
}

#[test]
fn catalogo_filtra_por_nombre_descripcion_id_y_categoria() {
    let registry = ToolRegistry::with_builtin();
    let descriptors = registry.descriptors();
    let total = descriptors.len();
    let all = filter_catalog(&descriptors, &[], &[], "", None, &translate_es);
    assert_eq!(all.len(), total);

    // Nombre traducido ("Contador de palabras"); otras categorias pueden mencionarla.
    let by_name = filter_catalog(&descriptors, &[], &[], "palabras", None, &translate_es);
    assert!(by_name.contains(&"text.word_count"));
    assert!(by_name.iter().all(|id| {
        let Some(descriptor) = descriptors.iter().find(|d| d.id == *id) else {
            return false;
        };
        translate_es(descriptor.name_key)
            .to_lowercase()
            .contains("palabras")
            || translate_es(descriptor.description_key)
                .to_lowercase()
                .contains("palabras")
            || descriptor.id.to_lowercase().contains("palabras")
    }));

    // Id ("dev.json.format" contiene "json.format").
    let by_id = filter_catalog(&descriptors, &[], &[], "json.format", None, &translate_es);
    assert_eq!(by_id, vec!["dev.json.format"]);

    // Categoria: solo herramientas de Texto, y sin resultados de Desarrollo.
    let text = filter_catalog(
        &descriptors,
        &[],
        &[],
        "",
        Some(Category::Text),
        &translate_es,
    );
    assert!(!text.is_empty());
    assert!(text.contains(&"text.uppercase"));
    assert!(!text.contains(&"dev.json.format"));

    // Sin coincidencias.
    let none = filter_catalog(&descriptors, &[], &[], "zzz-no-existe", None, &translate_es);
    assert!(none.is_empty());
}

#[test]
fn favoritos_y_recientes_van_primero_sin_duplicados() {
    let registry = ToolRegistry::with_builtin();
    let descriptors = registry.descriptors();
    let favorites = vec!["text.diff".to_string(), "text.word_count".to_string()];
    let recent = vec!["text.word_count".to_string(), "text.uppercase".to_string()];
    let ordered = filter_catalog(&descriptors, &favorites, &recent, "", None, &translate_es);
    assert_eq!(ordered.len(), descriptors.len());
    assert_eq!(
        &ordered[..3],
        &["text.diff", "text.word_count", "text.uppercase"]
    );
    let mut unique = ordered.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ordered.len());
    // Filtrado por categoria: los favoritos de otra categoria no aparecen.
    let text = filter_catalog(
        &descriptors,
        &favorites,
        &recent,
        "",
        Some(Category::Calc),
        &translate_es,
    );
    assert!(!text.is_empty());
    assert!(!text.contains(&"text.diff"));
}

#[test]
fn columnas_y_scroll_de_la_cuadricula() {
    assert_eq!(grid_columns(0.0, 196.0, 8.0), 1);
    assert_eq!(grid_columns(190.0, 196.0, 8.0), 1);
    assert_eq!(grid_columns(196.0, 196.0, 8.0), 1);
    assert_eq!(grid_columns(400.0, 196.0, 8.0), 2);
    // Ancho de la isla (648): cuadricula de ~470 -> dos columnas.
    assert_eq!(
        grid_columns(
            648.0 - PAD - SIDEBAR_W - SIDEBAR_GAP - PAD - SCROLLBAR_W,
            196.0,
            8.0
        ),
        2
    );
    assert_eq!(grid_columns(610.0, 196.0, 8.0), 3);

    let (rows, scroll) = grid_metrics(0, 2, 56.0, 8.0, 260.0);
    assert_eq!((rows, scroll), (0, 0.0));
    let (rows, scroll) = grid_metrics(8, 2, 56.0, 8.0, 260.0);
    assert_eq!(rows, 4);
    assert_eq!(scroll, 0.0);
    let (rows, scroll) = grid_metrics(112, 2, 56.0, 8.0, 260.0);
    assert_eq!(rows, 56);
    let content = 56.0 * 56.0 + 55.0 * 8.0;
    assert!((scroll - (content - 260.0)).abs() < 0.01);
}

#[test]
fn ajuste_de_lineas_del_resultado() {
    let measure = |s: &str| s.chars().count() as f32 * 10.0;
    let (lines, truncated) = wrap_lines("hola mundo pruebita", 50.0, 10, &measure);
    assert_eq!(lines, vec!["hola", "mundo", "prueb", "ita"]);
    assert!(!truncated);

    let (lines, truncated) = wrap_lines("una\ndos\ntres", 100.0, 2, &measure);
    assert_eq!(lines, vec!["una", "dos"]);
    assert!(truncated);

    let (lines, truncated) = wrap_lines("", 100.0, 5, &measure);
    assert!(lines.is_empty());
    assert!(!truncated);

    let (lines, truncated) = wrap_lines("a\n\nb", 100.0, 5, &measure);
    assert_eq!(lines, vec!["a", "", "b"]);
    assert!(!truncated);

    // Cabe justo en una linea.
    let (lines, _) = wrap_lines("abcde", 50.0, 5, &measure);
    assert_eq!(lines, vec!["abcde"]);
}

#[test]
fn abrir_volver_conserva_el_filtro() {
    let mut panel = panel("nav");
    assert!(panel.selected_id.is_none(), "arranca en el catalogo");
    assert_eq!(panel.filtered.len(), panel.descriptors.len());

    panel.category_filter = Some(Category::Text);
    panel.search.edit.set_text("json");
    panel.refresh_filtered();
    let _ = panel.filtered.len();
    panel.search.edit.set_text("");
    panel.refresh_filtered();
    assert!(!panel.filtered.is_empty());
    let id = panel.filtered[0];
    panel.open_tool(id);
    assert_eq!(panel.selected_id, Some(id));
    assert!(panel.form.is_some());
    assert!(!panel.is_typing());
    panel.back_to_catalog();
    assert!(panel.selected_id.is_none());
    assert!(panel.form.is_none());
    assert_eq!(panel.category_filter, Some(Category::Text));
    assert!(panel.filtered.contains(&id));
    // El catalogo sigue filtrado por la categoria elegida.
    let text_count = panel
        .descriptors
        .iter()
        .filter(|descriptor| descriptor.categories.contains(&Category::Text))
        .count();
    assert_eq!(panel.filtered.len(), text_count);
}

#[test]
fn select_tool_abre_y_limpia_filtros_si_hace_falta() {
    let mut panel = panel("select");
    panel.search.edit.set_text("zzz-no-existe");
    panel.refresh_filtered();
    assert!(panel.filtered.is_empty());
    assert!(panel.select_tool("text.word_count"));
    assert_eq!(panel.selected_id, Some("text.word_count"));
    assert_eq!(panel.search.edit.text(), "");
    assert!(panel.category_filter.is_none());
    assert!(panel.filtered.contains(&"text.word_count"));
    assert!(!panel.select_tool("no.existe"));
    assert_eq!(panel.selected_id, Some("text.word_count"));
}

#[test]
fn favoritos_se_reordenan_y_se_avisan() {
    let registry = ToolRegistry::with_builtin();
    let mut panel = ToolsPanel::new(
        &registry,
        vec!["text.diff".to_string()],
        temp_recent("fav"),
        None,
    );
    assert_eq!(panel.filtered[0], "text.diff");
    panel.toggle_favorite("text.uppercase");
    assert_eq!(panel.filtered[0], "text.uppercase");
    assert_eq!(panel.filtered[1], "text.diff");
    panel.toggle_favorite("text.uppercase");
    assert_eq!(panel.filtered[0], "text.diff");
    assert_eq!(
        panel.take_favorites_change(),
        Some(vec!["text.diff".to_string()])
    );
    assert!(panel.take_favorites_change().is_none());
}

#[test]
fn ejecutar_y_volver_al_catalogo() {
    let mut panel = panel("run");
    panel.open_tool("text.word_count");
    panel
        .form
        .as_mut()
        .expect("formulario")
        .set_value("text", "hola mundo");
    panel.execute_selected();
    let request = panel.take_run_request().expect("peticion de ejecucion");
    assert_eq!(request.id, "text.word_count");
    assert_eq!(request.input.text("text"), "hola mundo");
    assert!(panel.is_running_view());
    assert!(panel.wants_ticks());
    panel.set_progress(Some(0.5), Some("mitad".into()));
    panel.set_result(Ok(ToolOutput::text("Palabras: 2")));
    assert!(panel.is_result_view());
    assert!(!panel.wants_ticks());
    assert_eq!(panel.result_text().as_deref(), Some("Palabras: 2"));
    assert_eq!(panel.copy(), Some("Palabras: 2".to_string()));
    // Enter en resultado no ejecuta de nuevo.
    panel.execute_selected();
    assert!(panel.is_result_view());

    panel.back_to_catalog();
    assert!(panel.selected_id.is_none());
    assert!(!panel.is_result_view());
    assert!(panel.copy().is_none());

    // Reabrir tras volver empieza limpio.
    panel.open_tool("text.word_count");
    assert!(!panel.is_result_view());
    assert_eq!(panel.result_text(), None);
}

#[test]
fn cancelar_solo_se_pide_si_esta_soportado() {
    let mut panel = panel("cancel");
    panel.open_tool("text.word_count");
    panel.execute_selected();
    assert!(!panel.take_cancel_request());
    panel.set_cancel_supported(true);
    panel.cancel_requested = true;
    assert!(panel.take_cancel_request());
    assert!(!panel.take_cancel_request());
}

#[test]
fn paleta_por_categoria_y_variantes_por_herramienta() {
    let esperados = [
        (Category::Text, Rgba(0x9D, 0xB8, 0xFF, 255)),
        (Category::Dev, Rgba(0xC4, 0xB5, 0xFD, 255)),
        (Category::Calc, Rgba(0xFC, 0xD3, 0x4D, 255)),
        (Category::Files, Rgba(0x7D, 0xD3, 0xFC, 255)),
        (Category::Image, Rgba(0xF9, 0xA8, 0xD4, 255)),
        (Category::Audio, Rgba(0x86, 0xEF, 0xAC, 255)),
        (Category::Video, Rgba(0xFD, 0xBA, 0x74, 255)),
        (Category::Pdf, Rgba(0xFC, 0xA5, 0xA5, 255)),
        (Category::Network, Rgba(0x5E, 0xEA, 0xD4, 255)),
        (Category::Misc, Rgba(0xCB, 0xD5, 0xE1, 255)),
    ];
    for (category, color) in esperados {
        assert_eq!(category_color(category), color);
        assert_eq!(category_accent(category, false), color);
        // En tema claro se oscurece ~62 %: cada canal queda al 38 %.
        let light = category_accent(category, true);
        assert_eq!(light, ink(color, true));
        assert_eq!(light.0, (u16::from(color.0) * 38 / 100) as u8);
        assert!(light.0 < color.0 && light.1 < color.1 && light.2 < color.2);
        assert_eq!(light.3, 255);
    }
    assert_ne!(
        ink(Rgba(200, 200, 200, 255), true),
        Rgba(200, 200, 200, 255)
    );
    assert_eq!(
        ink(Rgba(200, 200, 200, 100), false),
        Rgba(200, 200, 200, 255)
    );

    // Variantes de luminosidad: 85/100/115 %, deterministas por id.
    let base = Rgba(100, 200, 100, 255);
    assert_eq!(shade(base, 85), Rgba(85, 170, 85, 255));
    assert_eq!(shade(base, 100), base);
    assert_eq!(shade(base, 115), Rgba(115, 230, 115, 255));
    assert_eq!(
        shade(Rgba(250, 250, 250, 255), 115),
        Rgba(255, 255, 255, 255)
    );
    for id in ["text.word_count", "dev.json.format", "video.scale"] {
        assert_eq!(tool_variant(id), tool_variant(id));
        assert!(tool_variant(id) < 3);
    }
    // El catalogo usa las tres variantes dentro de una misma categoria.
    let registry = ToolRegistry::with_builtin();
    let mut variantes = std::collections::BTreeSet::new();
    for descriptor in registry.descriptors() {
        if descriptor.categories == [Category::Video] {
            variantes.insert(tool_variant(descriptor.id));
        }
    }
    assert_eq!(variantes.len(), 3, "Video deberia usar las tres variantes");
    // El acento de una herramienta es el color de su categoria con su variante.
    let descriptor = registry
        .descriptors()
        .into_iter()
        .find(|descriptor| descriptor.id == "image.convert")
        .unwrap();
    let expected = ink(
        shade(
            category_color(Category::Image),
            VARIANT_PERCENTS[tool_variant("image.convert")],
        ),
        false,
    );
    assert_eq!(descriptor_accent(&descriptor, false), expected);
    let light = descriptor_accent(&descriptor, true);
    assert!(light.0 < expected.0 && light.1 < expected.1 && light.2 < expected.2);
}

#[test]
fn glifos_por_categoria() {
    assert_eq!(category_icon(Category::Text), "\u{E8D2}");
    assert_eq!(category_icon(Category::Dev), "\u{E943}");
    assert_eq!(category_icon(Category::Calc), "\u{E8EF}");
    assert_eq!(category_icon(Category::Files), "\u{E8B7}");
    assert_eq!(category_icon(Category::Image), "\u{EB9F}");
    assert_eq!(category_icon(Category::Audio), "\u{E8D6}");
    assert_eq!(category_icon(Category::Video), "\u{E714}");
    assert_eq!(category_icon(Category::Pdf), "\u{E8A5}");
    assert_eq!(category_icon(Category::Network), "\u{E774}");
    assert_eq!(category_icon(Category::Misc), "\u{E7C3}");
}

#[test]
fn soltar_rutas_rellena_el_primer_campo_de_archivo() {
    let mut panel = panel("drop");
    let paths = vec![
        r"C:\fotos\uno.png".to_string(),
        r"C:\fotos\dos.png".to_string(),
    ];
    // Sin herramienta abierta no hace nada.
    assert!(!panel.accept_dropped_paths(&paths));
    // Herramienta sin campos de archivo: intenta cargar el texto, pero las rutas de
    // ejemplo no existen en disco y no se toca el campo.
    assert!(panel.select_tool("dev.color.convert"));
    assert!(!panel.accept_dropped_paths(&paths));
    assert_eq!(panel.form.as_ref().unwrap().value("color"), Some(""));
    // File: toma solo la primera ruta.
    assert!(panel.select_tool("image.convert"));
    assert!(!panel.accept_dropped_paths(&[]));
    assert!(panel.accept_dropped_paths(&paths));
    assert_eq!(
        panel.form.as_ref().unwrap().value("file"),
        Some(r"C:\fotos\uno.png")
    );
    // Files: une todas con salto de linea e ignora las vacias.
    assert!(panel.select_tool("image.batch_convert"));
    assert!(panel.accept_dropped_paths(&[
        r"C:\fotos\uno.png".to_string(),
        "  ".to_string(),
        r"C:\fotos\dos.png".to_string(),
    ]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("files"),
        Some("C:\\fotos\\uno.png\nC:\\fotos\\dos.png")
    );
    // Folder: el primer campo de ruta de files.change_extension es la carpeta.
    assert!(panel.select_tool("files.change_extension"));
    assert!(panel.accept_dropped_paths(&[r"C:\fotos".to_string()]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("folder"),
        Some(r"C:\fotos")
    );
    // Con resultado visible no se toca el formulario oculto.
    panel.execute_selected();
    panel.set_result(Ok(ToolOutput::text("hecho")));
    assert!(!panel.accept_dropped_paths(&paths));
    assert_eq!(
        panel.form.as_ref().unwrap().value("folder"),
        Some(r"C:\fotos")
    );
}

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("dux-tools-panel-{name}-{}.tmp", std::process::id()));
    fs::write(&path, bytes).expect("archivo temporal");
    path
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn soltar_texto_carga_el_contenido_en_formateadores_y_texto() {
    let json = temp_file("json", b"{\n  \"a\": 1\n}\n");
    let mut panel = panel("drop-text");
    assert!(panel.select_tool("dev.json.format"));
    assert!(panel.accept_dropped_paths(&[path_string(&json)]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("json"),
        Some("{\n  \"a\": 1\n}\n")
    );
    // No se ejecuta la herramienta y los demas campos no se tocan.
    assert!(panel.take_run_request().is_none());
    assert!(!panel.wants_ticks());
    assert_eq!(panel.form.as_ref().unwrap().value("indent"), Some("2"));

    let xml = temp_file("xml", b"<a><b>1</b></a>");
    assert!(panel.select_tool("dev.xml.format"));
    assert!(panel.accept_dropped_paths(&[path_string(&xml)]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("xml"),
        Some("<a><b>1</b></a>")
    );

    let yaml = temp_file("yaml", b"a: 1\n");
    assert!(panel.select_tool("dev.yaml.to_json"));
    assert!(panel.accept_dropped_paths(&[path_string(&yaml)]));
    assert_eq!(panel.form.as_ref().unwrap().value("yaml"), Some("a: 1\n"));

    // Varios Multiline (text.diff): se llena el primero.
    let left = temp_file("diff", b"uno\ndos");
    assert!(panel.select_tool("text.diff"));
    assert!(panel.accept_dropped_paths(&[path_string(&left)]));
    assert_eq!(panel.form.as_ref().unwrap().value("left"), Some("uno\ndos"));
    assert_eq!(panel.form.as_ref().unwrap().value("right"), Some(""));

    assert!(panel.select_tool("text.uppercase"));
    assert!(panel.accept_dropped_paths(&[path_string(&left)]));
    assert_eq!(panel.form.as_ref().unwrap().value("text"), Some("uno\ndos"));

    // Varios archivos soltados: en un campo de texto manda el primero.
    let first = temp_file("first", b"primero");
    let second = temp_file("second", b"segundo");
    assert!(panel.select_tool("dev.base64.encode"));
    assert!(panel.accept_dropped_paths(&[path_string(&first), path_string(&second)]));
    assert_eq!(panel.form.as_ref().unwrap().value("text"), Some("primero"));

    for file in [json, xml, yaml, left, first, second] {
        let _ = fs::remove_file(file);
    }
}

#[test]
fn soltar_texto_en_convertidor_con_solo_campo_text() {
    let color = temp_file("color", b"#FF0000");
    let mut panel = panel("drop-color");
    assert!(panel.select_tool("dev.color.convert"));
    assert!(panel.accept_dropped_paths(&[path_string(&color)]));
    assert_eq!(panel.form.as_ref().unwrap().value("color"), Some("#FF0000"));
    let _ = fs::remove_file(color);
}

#[test]
fn leer_texto_soltado_aplica_limite_codificacion_y_rechaza_binarios() {
    let text = temp_file("read-text", b"hola\r\nmundo");
    assert_eq!(
        read_dropped_text(&path_string(&text), 1024).as_deref(),
        Some("hola\r\nmundo")
    );
    // Limite superado: se rechaza tanto antes como justo en el borde.
    assert_eq!(read_dropped_text(&path_string(&text), 5), None);
    assert_eq!(
        read_dropped_text(&path_string(&text), 11).as_deref(),
        Some("hola\r\nmundo")
    );

    // Binario: NUL en los primeros bytes.
    let binary = temp_file("binary", b"PK\x03\x04\x00\x01\x02texto");
    assert_eq!(read_dropped_text(&path_string(&binary), 1024), None);

    // BOM UTF-8: se descarta y se conserva el resto tal cual.
    let utf8_bom = temp_file("utf8-bom", b"\xEF\xBB\xBFhola");
    assert_eq!(
        read_dropped_text(&path_string(&utf8_bom), 1024).as_deref(),
        Some("hola")
    );

    // UTF-16 LE/BE con BOM (llevan NUL y aun asi se aceptan y decodifican).
    let mut utf16_le = vec![0xFF, 0xFE];
    for unit in "hola".encode_utf16() {
        utf16_le.extend_from_slice(&unit.to_le_bytes());
    }
    let le = temp_file("utf16-le", &utf16_le);
    assert_eq!(
        read_dropped_text(&path_string(&le), 1024).as_deref(),
        Some("hola")
    );
    let mut utf16_be = vec![0xFE, 0xFF];
    for unit in "hola".encode_utf16() {
        utf16_be.extend_from_slice(&unit.to_be_bytes());
    }
    let be = temp_file("utf16-be", &utf16_be);
    assert_eq!(
        read_dropped_text(&path_string(&be), 1024).as_deref(),
        Some("hola")
    );

    // UTF-8 invalido sin NUL: sustitucion lossy en lugar de descartar.
    let latin = temp_file("latin", b"caf\xE9");
    assert_eq!(
        read_dropped_text(&path_string(&latin), 1024).as_deref(),
        Some("caf\u{FFFD}")
    );

    // Inexistente, carpeta y archivo vacio.
    assert_eq!(read_dropped_text(r"C:\no-existe-dux-xyz.txt", 1024), None);
    assert_eq!(
        read_dropped_text(&path_string(&std::env::temp_dir()), 1024),
        None
    );
    let empty = temp_file("empty", b"");
    assert_eq!(
        read_dropped_text(&path_string(&empty), 1024).as_deref(),
        Some("")
    );

    for file in [text, binary, utf8_bom, le, be, latin, empty] {
        let _ = fs::remove_file(file);
    }
}

#[test]
fn soltar_en_herramienta_sin_texto_binario_grande_o_en_resultado_no_cambia_nada() {
    let mut panel = panel("drop-reject");
    let text = temp_file("reject-text", b"contenido");
    let binary = temp_file("reject-binary", b"abc\x00def");

    // Herramientas sin campos de texto (solo entero o solo eleccion).
    assert!(panel.select_tool("misc.random_names"));
    assert!(!panel.accept_dropped_paths(&[path_string(&text)]));
    assert_eq!(panel.form.as_ref().unwrap().value("count"), Some("10"));
    assert!(panel.select_tool("network.speed_test"));
    assert!(!panel.accept_dropped_paths(&[path_string(&text)]));

    // Binario, inexistente o sin rutas: no toca el campo.
    assert!(panel.select_tool("dev.json.format"));
    assert!(!panel.accept_dropped_paths(&[path_string(&binary)]));
    assert_eq!(panel.form.as_ref().unwrap().value("json"), Some(""));
    assert!(!panel.accept_dropped_paths(&[r"C:\no-existe-dux-xyz.json".to_string()]));
    assert_eq!(panel.form.as_ref().unwrap().value("json"), Some(""));
    assert!(!panel.accept_dropped_paths(&[]));

    // Archivo mayor que el limite maximo real (4 MiB).
    let dir = std::env::temp_dir().join(format!("dux-tools-panel-big-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("carpeta temporal");
    let big = dir.join("grande.txt");
    let big_bytes = vec![b'a'; (MAX_DROPPED_TEXT_BYTES + 1) as usize];
    fs::write(&big, &big_bytes).expect("archivo grande");
    assert!(!panel.accept_dropped_paths(&[path_string(&big)]));
    assert_eq!(panel.form.as_ref().unwrap().value("json"), Some(""));
    let _ = fs::remove_dir_all(&dir);

    // Ejecutando y con resultado visible no se toca el formulario.
    assert!(panel.accept_dropped_paths(&[path_string(&text)]));
    panel.execute_selected();
    assert!(panel.is_running_view());
    assert!(!panel.accept_dropped_paths(&[path_string(&binary)]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("json"),
        Some("contenido")
    );
    panel.set_result(Ok(ToolOutput::text("ok")));
    assert!(panel.is_result_view());
    assert!(!panel.accept_dropped_paths(&[path_string(&text)]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("json"),
        Some("contenido")
    );

    for file in [text, binary] {
        let _ = fs::remove_file(file);
    }
}

#[test]
fn campo_de_contenido_prioriza_multilinea_y_excluye_rutas_y_claves_auxiliares() {
    let registry = ToolRegistry::with_builtin();
    let descriptors = registry.descriptors();
    let field_key = |id: &str| {
        descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .and_then(|descriptor| content_field(descriptor).map(|field| field.key))
    };
    assert_eq!(field_key("dev.json.format"), Some("json"));
    assert_eq!(field_key("dev.xml.format"), Some("xml"));
    assert_eq!(field_key("dev.yaml.to_json"), Some("yaml"));
    assert_eq!(field_key("dev.base64.encode"), Some("text"));
    assert_eq!(field_key("dev.sha256"), Some("text"));
    assert_eq!(field_key("text.diff"), Some("left"));
    assert_eq!(field_key("text.find_replace"), Some("text"));
    assert_eq!(field_key("dev.color.convert"), Some("color"));
    assert_eq!(field_key("misc.random_names"), None);
    assert_eq!(field_key("network.speed_test"), None);
    // Con campos de ruta manda la ruta aunque haya un multilinea (lista de archivos).
    assert_eq!(field_key("image.convert"), None);
    assert_eq!(field_key("files.bulk_rename"), None);
    assert_eq!(field_key("audio.concat"), None);

    // Un Text auxiliar (patron/nombre) no cuenta; el primer Text de contenido si.
    let auxiliar = ToolDescriptor {
        id: "test.aux",
        name_key: "test.aux.title",
        description_key: "test.aux.description",
        categories: &[Category::Misc],
        fields: Box::leak(Box::new([
            ToolField::new("pattern", FieldKind::Text, "test.aux.pattern"),
            ToolField::new("name", FieldKind::Text, "test.aux.name"),
        ])),
        custom_view: false,
    };
    assert!(content_field(&auxiliar).is_none());
    let solo_texto = ToolDescriptor {
        fields: Box::leak(Box::new([
            ToolField::new("pattern", FieldKind::Text, "test.aux.pattern"),
            ToolField::new("value", FieldKind::Text, "test.aux.value"),
        ])),
        ..auxiliar
    };
    assert_eq!(
        content_field(&solo_texto).map(|field| field.key),
        Some("value")
    );
}
