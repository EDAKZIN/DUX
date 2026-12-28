use super::*;
use dux_contracts::result::{
    BarRowView, FileItemView, KeyValueGroup, KeyValueRow, PaletteColor, StatItem,
};
use dux_core::i18n::translate;
use dux_ui::form::{VK_END, VK_HOME};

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
    panel.open_tool("network.speed_test");
    panel.execute_selected();
    assert!(panel.is_running_view());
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
    // Un segundo arrastre suma a la lista en vez de reemplazarla.
    assert!(panel.accept_dropped_paths(&[r"C:\fotos\tres.png".to_string()]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("files"),
        Some("C:\\fotos\\uno.png\nC:\\fotos\\dos.png\nC:\\fotos\\tres.png")
    );
    // Rutas repetidas (aunque cambien mayusculas o barra) no se duplican ni tocan el campo.
    assert!(!panel.accept_dropped_paths(&[
        r"c:\FOTOS\UNO.PNG".to_string(),
        r"C:/fotos/dos.png".to_string(),
    ]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("files"),
        Some("C:\\fotos\\uno.png\nC:\\fotos\\dos.png\nC:\\fotos\\tres.png")
    );
    // Mezcla de nuevas, repetidas y vacias: solo se agregan las nuevas.
    assert!(panel.accept_dropped_paths(&[
        r"C:\fotos\dos.png".to_string(),
        r"C:\fotos\cuatro.png".to_string(),
        "   ".to_string(),
    ]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("files"),
        Some("C:\\fotos\\uno.png\nC:\\fotos\\dos.png\nC:\\fotos\\tres.png\nC:\\fotos\\cuatro.png")
    );
    // Folder: el primer campo de ruta de files.change_extension es la carpeta.
    assert!(panel.select_tool("files.change_extension"));
    assert!(panel.accept_dropped_paths(&[r"C:\fotos".to_string()]));
    assert_eq!(
        panel.form.as_ref().unwrap().value("folder"),
        Some(r"C:\fotos")
    );
    // En la vista unica el formulario sigue visible con resultado: soltar otra ruta la
    // sustituye y marca el resultado como desactualizado.
    panel.execute_selected();
    panel.set_result(Ok(ToolOutput::text("hecho")));
    assert!(panel.accept_dropped_paths(&paths));
    assert_eq!(
        panel.form.as_ref().unwrap().value("folder"),
        Some(r"C:\fotos\uno.png")
    );
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.is_result_view());
}

#[test]
fn soltar_rutas_acumula_en_las_siete_herramientas_de_varios_archivos() {
    let mut panel = panel("drop-accumulate");
    for id in [
        "pdf.merge",
        "image.to_pdf",
        "image.batch_convert",
        "files.join",
        "video.concat",
        "audio.concat",
        "video.make_gif",
    ] {
        assert!(panel.select_tool(id), "{id} debe existir");
        assert_eq!(
            panel.form.as_ref().unwrap().value("files"),
            Some(""),
            "{id}"
        );
        let first = format!(r"C:\entrada\{id}-uno.bin");
        let second = format!(r"C:\entrada\{id}-dos.bin");
        // Primer drop: la lista empieza con un archivo.
        assert!(
            panel.accept_dropped_paths(std::slice::from_ref(&first)),
            "{id} primer drop"
        );
        assert_eq!(
            panel.form.as_ref().unwrap().value("files"),
            Some(first.as_str()),
            "{id} tras primer drop"
        );
        // Segundo drop con otro archivo: se acumula, no reemplaza.
        assert!(
            panel.accept_dropped_paths(std::slice::from_ref(&second)),
            "{id} segundo drop"
        );
        let expected = format!("{first}\n{second}");
        assert_eq!(
            panel.form.as_ref().unwrap().value("files"),
            Some(expected.as_str()),
            "{id} tras segundo drop"
        );
        // Repetir una ruta (aunque cambien mayúsculas o barra) no duplica ni toca el campo.
        let duplicate = second.replace('\\', "/").to_uppercase();
        assert!(!panel.accept_dropped_paths(&[duplicate]), "{id} duplicado");
        assert_eq!(
            panel.form.as_ref().unwrap().value("files"),
            Some(expected.as_str()),
            "{id} tras duplicado"
        );
    }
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
    // No se ejecuta al instante: programa la ejecucion automatica (Live) y los demas
    // campos no se tocan.
    assert!(panel.take_run_request().is_none());
    assert!(panel.wants_ticks());
    assert!(panel.auto_deadline.is_some());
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

    // La vista unica mantiene el formulario editable con resultado; un binario se sigue
    // rechazando y otro texto valido sustituye el contenido.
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
    let other = temp_file("reject-other", b"otro");
    assert!(panel.accept_dropped_paths(&[path_string(&other)]));
    assert_eq!(panel.form.as_ref().unwrap().value("json"), Some("otro"));

    for file in [text, binary, other] {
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
        run_mode: RunMode::Manual,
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

// ---------------------------------------------------------------------------
// Vistas tipadas de resultado, scroll y toggle texto/vista
// ---------------------------------------------------------------------------

fn render_panel(panel: &mut ToolsPanel, theme: &Theme, width: f32, height: f32) -> bool {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(width as u32, height as u32) else {
        return false;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return false;
    };
    let mut draw_error: Option<String> = None;
    let _ = target.draw(|rt| {
        dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
            painter.rounded_rect(Rect::new(0.0, 0.0, width, height), 0.0, theme.window)?;
            if let Err(error) = panel.draw_embedded(painter, theme, (width, height)) {
                draw_error = Some(error.to_string());
            }
            Ok(())
        })
    });
    if let Some(error) = draw_error {
        panic!("el panel falló al pintar: {error}");
    }
    true
}

fn sample_stats() -> ResultView {
    ResultView::Stats(StatsView {
        items: vec![
            StatItem::new("Palabras", "1 248").hero(),
            StatItem::new("Caracteres", "6 234"),
            StatItem::new("Líneas", "42"),
            StatItem::new("Párrafos", "7"),
        ],
    })
}

fn sample_speed(server: Option<&str>) -> ResultView {
    ResultView::SpeedTest(SpeedTestView {
        download_mbps: 93.4,
        upload_mbps: 41.2,
        latency_ms: 12.3,
        server: server.map(str::to_string),
    })
}

fn sample_bars() -> ResultView {
    let rows = [
        ("Descargas", "4,8 GB", 0.80),
        ("Vídeos", "2,1 GB", 0.35),
        ("Imágenes", "1,4 GB", 0.23),
        ("Documentos", "0,7 GB", 0.12),
        ("Otros", "0,3 GB", 0.05),
    ]
    .into_iter()
    .map(|(label, value, frac)| BarRowView {
        label: label.into(),
        value: value.into(),
        frac,
    })
    .collect();
    ResultView::Bars(BarsView {
        title: Some("Uso por carpeta".into()),
        rows,
    })
}

fn sample_key_values() -> ResultView {
    ResultView::KeyValues(KeyValuesView {
        groups: vec![
            KeyValueGroup {
                title: "Vídeo".into(),
                rows: vec![
                    KeyValueRow::new("Contenedor", "MP4 (H.264 + AAC)"),
                    KeyValueRow::new("Resolución", "1920 × 1080").mono(),
                    KeyValueRow::new("Duración", "00:01:34.20").mono(),
                ],
            },
            KeyValueGroup {
                title: "Audio".into(),
                rows: vec![
                    KeyValueRow::new("Códec", "AAC LC").mono(),
                    KeyValueRow::new("Canales", "Estéreo (2)"),
                ],
            },
        ],
    })
}

fn sample_table(rows: usize) -> ResultView {
    let mut data = Vec::with_capacity(rows);
    for index in 0..rows {
        data.push(vec![
            format!("archivo_{index:02}.png"),
            format!("{} KB", 120 + index * 37),
            format!("−{} %", 30 + index % 50),
        ]);
    }
    ResultView::Table(TableView {
        columns: vec!["Archivo".into(), "Peso".into(), "Reducción".into()],
        rows: data,
        mono_columns: vec![1, 2],
    })
}

fn sample_code(lines: usize) -> ResultView {
    let mut source = String::from("{\n  \"herramienta\": \"dev.json.format\",\n");
    for index in 0..lines {
        source.push_str(&format!("  \"clave_{index:02}\": {index},\n"));
    }
    source.push_str("  \"ok\": true\n}\n");
    ResultView::Code(CodeView {
        title: Some("salida.json".into()),
        source,
    })
}

fn sample_diff(rows: usize) -> ResultView {
    let mut unified = String::new();
    for index in 0..rows {
        match index % 3 {
            0 => unified.push_str(&format!("= linea igual {index}\n")),
            1 => unified.push_str(&format!("- linea vieja {index}\n")),
            _ => unified.push_str(&format!("+ linea nueva {index}\n")),
        }
    }
    ResultView::Diff(DiffView {
        title: Some("cambios.txt".into()),
        unified,
    })
}

fn sample_files() -> ResultView {
    ResultView::Files(FilesView {
        items: vec![
            FileItemView {
                name: "banner.png".into(),
                detail: "1,84 MB · PNG".into(),
                glyph: None,
            },
            FileItemView {
                name: r"C:\salida\hero@2x.webp".into(),
                detail: "420 KB · WEBP".into(),
                glyph: Some(kit::file_glyph("hero.webp").to_string()),
            },
            FileItemView {
                name: "informe.pdf".into(),
                detail: "320 KB · PDF".into(),
                glyph: None,
            },
        ],
        folder: Some(r"C:\salida".into()),
    })
}

fn sample_color() -> ResultView {
    ResultView::Color(ColorView {
        red: 59,
        green: 130,
        blue: 246,
        hex: "#3B82F6".into(),
        rgb: "rgb(59, 130, 246)".into(),
        hsl: Some("hsl(217, 91%, 60%)".into()),
        extra: vec![KeyValueRow::new("HSV", "217°, 76%, 96%").mono()],
    })
}

fn sample_palette() -> ResultView {
    let colors = [
        ("#3B82F6", [59, 130, 246], 32.0),
        ("#86EFAC", [134, 239, 172], 22.0),
        ("#C4B5FD", [196, 181, 253], 14.0),
        ("#FDE68A", [253, 230, 138], 11.0),
        ("#F9A8D4", [249, 168, 212], 9.0),
        ("#FCD34D", [252, 211, 77], 6.0),
        ("#93C5FD", [147, 197, 253], 4.0),
        ("#6B7280", [107, 114, 128], 2.0),
    ]
    .into_iter()
    .map(|(hex, rgb, percent)| PaletteColor {
        hex: hex.into(),
        rgb,
        percent,
    })
    .collect();
    ResultView::Palette(PaletteView {
        title: Some("Paleta de la imagen".into()),
        colors,
    })
}

fn sample_views() -> Vec<(&'static str, &'static str, ResultView)> {
    vec![
        (
            "network.speed_test",
            "velocidad",
            sample_speed(Some("Mi Fibra ISP (Piura, Peru)")),
        ),
        ("text.word_count", "stats", sample_stats()),
        ("text.diff", "diff", sample_diff(14)),
        ("dev.color.convert", "color", sample_color()),
        ("dev.json.format", "code", sample_code(18)),
        ("files.change_extension", "files", sample_files()),
        ("dev.json.format", "keyvalues", sample_key_values()),
        ("dev.json.format", "table", sample_table(16)),
        ("image.palette", "palette", sample_palette()),
        ("dev.json.format", "bars", sample_bars()),
    ]
}

fn region_for(panel: &ToolsPanel, id: &str) -> Option<Rect> {
    panel
        .regions
        .iter()
        .rev()
        .find(|region| region.id == id)
        .map(|region| region.rect)
}

fn click_region(panel: &mut ToolsPanel, id: &str) -> Option<ToolsAction> {
    let rect = region_for(panel, id)?;
    panel.click(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

#[test]
fn cada_vista_tipada_se_pinta_sin_panico_en_ambos_temas() {
    for (tool_id, _, view) in sample_views() {
        for theme in [Theme::dark(), Theme::light()] {
            for (width, height) in [(648.0, 342.0), (460.0, 342.0)] {
                let mut panel = panel("views-render");
                assert!(panel.select_tool(tool_id));
                panel.set_result(Ok(
                    ToolOutput::text("respaldo\nlinea 2\nlinea 3").with_view(view.clone())
                ));
                render_panel(&mut panel, &theme, width, height);
                assert!(panel.is_result_view());
            }
        }
    }
    // Anchos y altos pequeños: los layouts compactos tampoco deben fallar.
    for (tool_id, _, view) in sample_views() {
        let mut panel = panel("views-tiny");
        assert!(panel.select_tool(tool_id));
        panel.set_result(Ok(ToolOutput::text("x").with_view(view)));
        render_panel(&mut panel, &Theme::dark(), 240.0, 220.0);
        assert!(panel.is_result_view());
    }
}

#[test]
fn medidor_de_velocidad_elige_tope_adaptativo() {
    assert_eq!(speed_gauge_max(0.0), 100.0);
    assert_eq!(speed_gauge_max(-5.0), 100.0);
    assert_eq!(speed_gauge_max(f32::NAN), 100.0);
    assert_eq!(speed_gauge_max(100.0), 100.0);
    assert_eq!(speed_gauge_max(100.1), 300.0);
    assert_eq!(speed_gauge_max(300.0), 300.0);
    assert_eq!(speed_gauge_max(300.1), 600.0);
    assert_eq!(speed_gauge_max(600.0), 600.0);
    assert_eq!(speed_gauge_max(600.1), 1000.0);
    assert_eq!(speed_gauge_max(1000.0), 1000.0);
    assert_eq!(speed_gauge_max(1000.1), 2500.0);
    assert_eq!(speed_gauge_max(2500.0), 2500.0);
    assert_eq!(speed_gauge_max(2500.1), 3000.0);
    assert_eq!(speed_gauge_max(3200.0), 4000.0);
    assert_eq!(speed_gauge_max(10_000.0), 10_000.0);
    assert_eq!(speed_gauge_max(10_001.0), 15_000.0);
}

#[test]
fn layout_de_velocidad_dos_medidores_y_kpis_compactos() {
    let view = SpeedTestView {
        download_mbps: 934.0,
        upload_mbps: 806.0,
        latency_ms: 3.8,
        server: Some("Mi Fibra ISP (Piura, Peru)".into()),
    };
    // Cuerpo del resultado a 648x324: 600x164.
    let main = speed_test_layout(&view, 600.0, 164.0);
    assert!(main.side_by_side);
    assert_eq!(main.download, Rect::new(0.0, 0.0, 295.0, 116.0));
    assert_eq!(main.upload, Rect::new(305.0, 0.0, 295.0, 116.0));
    assert_eq!(main.latency, Rect::new(0.0, 124.0, 295.0, 40.0));
    assert_eq!(main.server, Some(Rect::new(305.0, 124.0, 295.0, 40.0)));
    assert!((main.content_h - 164.0).abs() < 0.01);
    assert!(!rects_overlap(main.download, main.upload));
    assert!(!rects_overlap(main.download, main.latency));
    assert!(!rects_overlap(main.upload, main.latency));
    assert!(!rects_overlap(main.latency, main.server.unwrap()));
    assert!(main.download.y + main.download.h <= main.latency.y);

    // Cuerpo del resultado a 680x398: 632x238 (los medidores crecen en alto).
    let wide = speed_test_layout(&view, 632.0, 238.0);
    assert!(wide.side_by_side);
    assert_eq!(wide.download, Rect::new(0.0, 0.0, 311.0, 190.0));
    assert_eq!(wide.upload, Rect::new(321.0, 0.0, 311.0, 190.0));
    assert_eq!(wide.latency, Rect::new(0.0, 198.0, 311.0, 40.0));
    assert_eq!(wide.server, Some(Rect::new(321.0, 198.0, 311.0, 40.0)));
    assert!((wide.content_h - 238.0).abs() < 0.01);
    assert!(!rects_overlap(wide.download, wide.upload));
    assert!(!rects_overlap(wide.download, wide.latency));
    assert!(!rects_overlap(wide.upload, wide.latency));
    assert!(!rects_overlap(wide.latency, wide.server.unwrap()));
    assert!(wide.download.y + wide.download.h <= wide.latency.y);

    // Ambos medidores caben con la misma geometria y sin salirse de su columna.
    for layout in [main, wide] {
        let download = speed_gauge_geometry(layout.download).expect("medidor de bajada");
        let upload = speed_gauge_geometry(layout.upload).expect("medidor de subida");
        assert_eq!(download.radius, upload.radius);
        assert_eq!(download.center.1, upload.center.1);
        assert!(download.radius >= 60.0);
        for (geo, slot) in [(download, layout.download), (upload, layout.upload)] {
            let half = geo.radius + geo.thickness / 2.0;
            assert!(geo.center.0 - half >= slot.x - 0.01);
            assert!(geo.center.0 + half <= slot.x + slot.w + 0.01);
            assert!(geo.center.1 - half >= slot.y - 0.01);
            assert!(
                geo.center.1 + geo.radius * 0.342 + geo.thickness / 2.0 + 16.0
                    <= slot.y + slot.h + 0.01
            );
        }
        assert!(download.radius > 0.0 && upload.radius > 0.0);
    }
    let main_radius = speed_gauge_geometry(main.download).unwrap().radius;
    let wide_radius = speed_gauge_geometry(wide.download).unwrap().radius;
    assert!(wide_radius > main_radius);

    // Sin servidor: la latencia ocupa la fila completa y no hay tarjeta de servidor.
    let mut without_server = view.clone();
    without_server.server = None;
    let no_server = speed_test_layout(&without_server, 600.0, 164.0);
    assert!((no_server.content_h - 164.0).abs() < 0.01);
    assert_eq!(no_server.latency, Rect::new(0.0, 124.0, 600.0, 40.0));
    assert_eq!(no_server.server, None);
    let blank_server = SpeedTestView {
        server: Some("   ".into()),
        ..without_server.clone()
    };
    assert_eq!(speed_test_layout(&blank_server, 600.0, 164.0).server, None);

    // Ancho intermedio con servidor: medidores lado a lado y KPIs apiladas.
    let middle = speed_test_layout(&view, 380.0, 164.0);
    assert!(middle.side_by_side);
    assert_eq!(middle.download, Rect::new(0.0, 0.0, 185.0, 96.0));
    assert_eq!(middle.upload, Rect::new(195.0, 0.0, 185.0, 96.0));
    assert_eq!(middle.latency, Rect::new(0.0, 104.0, 380.0, 40.0));
    assert_eq!(middle.server, Some(Rect::new(0.0, 150.0, 380.0, 40.0)));
    assert!((middle.content_h - 190.0).abs() < 0.01);
    assert!(middle.content_h > 164.0);
    assert!(!rects_overlap(middle.download, middle.upload));
    assert!(!rects_overlap(middle.latency, middle.server.unwrap()));

    // Muy estrecho: los dos medidores se apilan y todo queda dentro del ancho.
    let narrow = speed_test_layout(&view, 200.0, 300.0);
    assert!(!narrow.side_by_side);
    assert_eq!(narrow.download, Rect::new(0.0, 0.0, 200.0, 108.0));
    assert_eq!(narrow.upload, Rect::new(0.0, 116.0, 200.0, 108.0));
    assert_eq!(narrow.latency, Rect::new(0.0, 232.0, 200.0, 40.0));
    assert_eq!(narrow.server, Some(Rect::new(0.0, 278.0, 200.0, 40.0)));
    assert!((narrow.content_h - 318.0).abs() < 0.01);
    assert!(!rects_overlap(narrow.download, narrow.upload));
    assert!(!rects_overlap(narrow.upload, narrow.latency));
    assert!(speed_gauge_geometry(narrow.download).is_some());
    assert!(speed_gauge_geometry(narrow.upload).is_some());

    // Anchos invalidos o nulos: layout vacio; el medidor exige un minimo.
    assert_eq!(speed_test_layout(&view, 0.0, 0.0), SpeedLayout::default());
    assert_eq!(
        speed_test_layout(&view, f32::NAN, f32::NAN),
        SpeedLayout::default()
    );
    assert!(speed_gauge_geometry(Rect::new(0.0, 0.0, 10.0, 10.0)).is_none());
}

#[test]
fn velocidad_resultado_completo_en_dos_tamanos_y_temas() {
    let view = || SpeedTestView {
        download_mbps: 934.0,
        upload_mbps: 806.0,
        latency_ms: 3.8,
        server: Some("Mi Fibra ISP (Piura, Peru)".into()),
    };
    for theme in [Theme::dark(), Theme::light()] {
        for (width, height) in [(648.0, 324.0), (680.0, 398.0)] {
            let mut panel = panel("speed-render");
            assert!(panel.select_tool("network.speed_test"));
            panel.set_result(Ok(ToolOutput::text(
                "Bajada: 934.0 Mbps · Subida: 806.0 Mbps · Latencia: 3.8 ms\nServidor: Mi Fibra ISP (Piura, Peru)",
            )
            .with_view(ResultView::SpeedTest(view()))));
            assert!(render_panel(&mut panel, &theme, width, height));
            assert!(panel.is_result_view());
            assert_eq!(panel.form_area, Rect::default());
            let inner_w = width - 48.0;
            assert_eq!(panel.result_area.x, 24.0);
            assert!((panel.result_area.w - inner_w).abs() < 0.01);
            assert!((panel.result_area.h - (height - 122.0)).abs() < 0.01);
            // El cuerpo real del resultado (sin cabecera) llena su alto sin scroll.
            let body_h = height - 160.0;
            let layout = speed_test_layout(&view(), inner_w, body_h);
            assert!((layout.content_h - body_h).abs() < 0.01);
            assert!(panel.result_max_scroll <= 0.01);
            assert!(speed_gauge_geometry(layout.download).is_some());
            assert!(speed_gauge_geometry(layout.upload).is_some());

            let no_server = SpeedTestView {
                server: None,
                ..view()
            };
            let without = speed_test_layout(&no_server, inner_w, body_h);
            assert_eq!(without.server, None);
            assert!((without.content_h - body_h).abs() < 0.01);
        }
    }
}

#[test]
fn herramientas_sin_campos_no_tienen_panel_lateral() {
    let cases = [
        (
            "network.speed_test",
            sample_speed(Some("Mi Fibra ISP (Piura, Peru)")),
        ),
        ("system.color_picker", sample_color()),
        ("system.pixel_meter", sample_stats()),
        ("system.screen_ruler", sample_stats()),
    ];
    for (tool_id, view) in cases {
        for theme in [Theme::dark(), Theme::light()] {
            let mut panel = panel("sin-campos");
            assert!(panel.select_tool(tool_id));
            // Antes de ejecutar: estado vacio a ancho completo y Ejecutar en el pie.
            assert!(render_panel(&mut panel, &theme, 648.0, 324.0));
            assert_eq!(panel.form_area, Rect::default(), "{tool_id}");
            assert_eq!(panel.result_area, Rect::default(), "{tool_id}");
            let execute = region_for(&panel, EXECUTE_ID).expect("boton Ejecutar");
            assert!(execute.y >= 324.0 - 12.0 - 34.0 - 0.01);
            assert!(execute.x + execute.w <= 648.0 - 12.0 + 0.01);

            // Ejecutando: progreso a ancho completo y Cancelar en el pie.
            panel.set_cancel_supported(true);
            panel.execute_selected();
            let request = panel.take_run_request().expect("peticion en curso");
            panel.set_progress(Some(0.42), Some("Midiendo".into()));
            assert!(render_panel(&mut panel, &theme, 648.0, 324.0));
            assert_eq!(panel.form_area, Rect::default(), "{tool_id}");
            assert_eq!(
                panel.result_area,
                Rect::new(24.0, 60.0, 600.0, 202.0),
                "{tool_id}"
            );
            assert!(region_for(&panel, CANCEL_ID).is_some());

            // Con resultado: la vista ocupa el mismo ancho interior completo.
            assert!(panel.set_result_for(
                request.run_id,
                Ok(ToolOutput::text("respaldo de texto").with_view(view.clone()))
            ));
            assert!(render_panel(&mut panel, &theme, 648.0, 324.0));
            assert_eq!(panel.form_area, Rect::default(), "{tool_id}");
            assert_eq!(
                panel.result_area,
                Rect::new(24.0, 60.0, 600.0, 202.0),
                "{tool_id}"
            );
            assert!(region_for(&panel, RAW_TOGGLE_ID).is_some());
            assert!(region_for(&panel, COPY_ID).is_some());
            assert!(region_for(&panel, EXECUTE_ID).is_some());
        }
    }
}

#[test]
fn layout_de_stats_es_responsive_y_respeta_el_hero() {
    let single = StatsView {
        items: vec![StatItem::new("Palabras", "5")],
    };
    let layout = stats_layout(&single, 600.0);
    assert_eq!(layout.slots.len(), 1);
    assert!(layout.slots[0].hero);
    assert_eq!(layout.slots[0].rect, Rect::new(0.0, 0.0, 600.0, 90.0));
    assert_eq!(layout.content_h, 90.0);

    // Héroe (600, ancho >= 480: 90) + 3 compactos en una fila de 3 columnas de 66.
    let hero_and_three = StatsView {
        items: vec![
            StatItem::new("Palabras", "1 248").hero(),
            StatItem::new("Caracteres", "6 234"),
            StatItem::new("Líneas", "42"),
            StatItem::new("Párrafos", "7"),
        ],
    };
    let layout = stats_layout(&hero_and_three, 600.0);
    assert_eq!(layout.slots.len(), 4);
    assert!(layout.slots[0].hero);
    assert_eq!(layout.slots[0].rect, Rect::new(0.0, 0.0, 600.0, 90.0));
    let card_w = (600.0 - 16.0) / 3.0;
    for (position, slot) in layout.slots[1..].iter().enumerate() {
        assert!(!slot.hero);
        assert_eq!(slot.index, position + 1);
        assert!((slot.rect.w - card_w).abs() < 0.01);
        assert_eq!(slot.rect.h, 66.0);
        assert_eq!(slot.rect.y, 98.0);
        assert!((slot.rect.x - position as f32 * (card_w + 8.0)).abs() < 0.01);
    }
    assert!((layout.content_h - 164.0).abs() < 0.01);

    // En 600x164 (cuerpo típico sin campos) el héroe y una fila de compactos caben exactos.
    assert!(layout.content_h <= 164.0 + 0.01);

    // Héroe + 5 compactos en ancho 400 (< 480): alturas reducidas (74 y 58) y 2 columnas.
    let many = StatsView {
        items: vec![
            StatItem::new("Palabras", "10").hero(),
            StatItem::new("A", "1"),
            StatItem::new("B", "2"),
            StatItem::new("C", "3"),
            StatItem::new("D", "4"),
            StatItem::new("E", "5"),
        ],
    };
    let layout = stats_layout(&many, 400.0);
    assert_eq!(layout.slots.len(), 6);
    assert_eq!(layout.slots[0].rect, Rect::new(0.0, 0.0, 400.0, 74.0));
    assert_eq!(layout.slots[1].rect, Rect::new(0.0, 82.0, 196.0, 58.0));
    assert_eq!(layout.slots[2].rect, Rect::new(204.0, 82.0, 196.0, 58.0));
    assert_eq!(layout.slots[3].rect, Rect::new(0.0, 148.0, 196.0, 58.0));
    assert_eq!(layout.slots[4].rect, Rect::new(204.0, 148.0, 196.0, 58.0));
    assert_eq!(layout.slots[5].rect, Rect::new(0.0, 214.0, 196.0, 58.0));
    assert!((layout.content_h - 272.0).abs() < 0.01);

    // A 352 (cuerpo estrecho de 648x324) el héroe y la primera fila de 2 caben en 141.
    let narrow = stats_layout(&hero_and_three, 352.0);
    assert!((narrow.slots[0].rect.h - 74.0).abs() < 0.01);
    assert_eq!(narrow.slots[1].rect.y, 82.0);
    assert!((narrow.slots[1].rect.h - 58.0).abs() < 0.01);
    assert!((narrow.slots[1].rect.y + narrow.slots[1].rect.h - 140.0).abs() < 0.01);
    assert!(narrow.content_h > 141.0);

    // Todos compactos sin héroe: rejilla uniforme de 4 columnas y 2 filas a 600.
    let compact_six = StatsView {
        items: (0..6)
            .map(|index| StatItem::new(format!("Dato {index}"), index.to_string()))
            .collect(),
    };
    let layout = stats_layout(&compact_six, 600.0);
    assert_eq!(layout.slots.len(), 6);
    assert!(layout.slots.iter().all(|slot| !slot.hero));
    let card_w = (600.0 - 24.0) / 4.0;
    assert!((layout.slots[0].rect.w - card_w).abs() < 0.01);
    assert_eq!(layout.slots[0].rect.h, 66.0);
    assert_eq!(layout.slots[1].rect.x, card_w + 8.0);
    assert_eq!(layout.slots[3].rect.y, 0.0);
    assert_eq!(layout.slots[4].rect.y, 74.0);
    assert_eq!(layout.slots[4].rect.x, 0.0);
    assert!((layout.content_h - 140.0).abs() < 0.01);

    // Menos de 320 DIP: una sola columna con tarjetas compactas de 58 y separación 8.
    let layout = stats_layout(&compact_six, 319.0);
    assert!(layout.slots.iter().all(|slot| slot.rect.x == 0.0));
    assert!((layout.slots[1].rect.y - 66.0).abs() < 0.01);
    assert!((layout.slots[0].rect.w - 319.0).abs() < 0.01);
    assert!((layout.slots[0].rect.h - 58.0).abs() < 0.01);
    assert!((layout.content_h - (6.0 * 58.0 + 5.0 * 8.0)).abs() < 0.01);

    // Columnas por ancho: 2 desde 320 y hasta 4 desde 557 con el mínimo de 132 + 8.
    assert_eq!(stats_columns(319.0), 1);
    assert_eq!(stats_columns(320.0), 2);
    assert_eq!(stats_columns(415.0), 3);
    assert_eq!(stats_columns(416.0), 3);
    assert_eq!(stats_columns(557.0), 4);
    assert_eq!(stats_columns(558.0), 4);
    assert_eq!(stats_columns(2000.0), 4);
    let layout = stats_layout(&compact_six, 430.0);
    assert_eq!(layout.slots[2].rect.y, 0.0);
    assert_eq!(layout.slots[3].rect.y, 66.0);
    assert_eq!(
        stats_layout(&StatsView::default(), 600.0),
        StatsLayout::default()
    );
}

#[test]
fn scroll_de_vistas_con_rueda_teclas_y_limites() {
    let mut panel = panel("scroll-views");
    assert!(panel.select_tool("dev.json.format"));
    let view = sample_table(24);
    panel.set_result(Ok(ToolOutput::text("respaldo").with_view(view.clone())));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    let max = panel.result_max_scroll;
    assert!(max > 300.0, "max: {max}");
    assert!(panel.result_page > 50.0, "page: {}", panel.result_page);
    assert_eq!(panel.result_scroll, 0.0);

    // Rueda: 60 px por muesca; en el tope superior no cambia y devuelve false.
    assert!(!panel.wheel(120));
    assert!(panel.wheel(-120));
    assert!((panel.result_scroll - 60.0).abs() < 0.01);
    assert!(panel.wheel(120));
    assert_eq!(panel.result_scroll, 0.0);

    // Flechas: 24 px por paso en vistas que no son de líneas.
    assert!(panel.key(0x28, false, false));
    assert!((panel.result_scroll - 24.0).abs() < 0.01);
    assert!(panel.key(0x28, false, false));
    assert!((panel.result_scroll - 48.0).abs() < 0.01);
    assert!(panel.key(0x26, false, false));
    assert!((panel.result_scroll - 24.0).abs() < 0.01);

    // RePág/AvPág: alto visible menos una línea (24 px).
    let page_step = (panel.result_page - 24.0).max(24.0);
    assert!(panel.key(0x22, false, false));
    assert!((panel.result_scroll - (24.0 + page_step)).abs() < 0.01);
    assert!(panel.key(0x21, false, false));
    assert!((panel.result_scroll - 24.0).abs() < 0.01);

    // Fin e Inicio con clamp exacto a los límites.
    assert!(panel.key(0x23, false, false));
    assert_eq!(panel.result_scroll, panel.result_max_scroll);
    assert!(!panel.key(0x23, false, false));
    assert!(!panel.key(0x28, false, false));
    assert!(!panel.wheel(-120));
    assert!(panel.key(0x24, false, false));
    assert_eq!(panel.result_scroll, 0.0);
    assert!(!panel.key(0x24, false, false));
    assert!(!panel.key(0x21, false, false));

    // Un resultado nuevo reinicia el scroll y el máximo.
    assert!(panel.wheel(-120));
    assert!(panel.result_scroll > 0.0);
    panel.set_result(Ok(ToolOutput::text("otro").with_view(view.clone())));
    assert_eq!(panel.result_scroll, 0.0);
    assert_eq!(panel.result_max_scroll, 0.0);
    assert_eq!(panel.result_page, 0.0);
}

#[test]
fn scroll_de_contenido_corto_no_se_mueve() {
    let mut panel = panel("scroll-short");
    assert!(panel.select_tool("text.word_count"));
    // Una sola tarjeta hero cabe de sobra en la zona de resultado de la vista unica.
    let small = ResultView::Stats(StatsView {
        items: vec![StatItem::new("Palabras", "5").hero()],
    });
    panel.set_result(Ok(ToolOutput::text("Palabras: 5").with_view(small)));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(panel.result_max_scroll, 0.0);
    assert!(!panel.wheel(-120));
    assert!(!panel.wheel(120));
    assert!(!panel.key(0x28, false, false));
    assert!(!panel.key(0x22, false, false));
    assert!(!panel.key(0x23, false, false));
    assert_eq!(panel.result_scroll, 0.0);
}

#[test]
fn scroll_de_codigo_y_diff_va_por_lineas() {
    let line_h = kit::CODE_LINE_H;
    let mut code_panel = panel("scroll-code");
    assert!(code_panel.select_tool("dev.json.format"));
    code_panel.set_result(Ok(
        ToolOutput::text("codigo\nlargo").with_view(sample_code(60))
    ));
    render_panel(&mut code_panel, &Theme::dark(), 648.0, 342.0);
    assert!(code_panel.result_max_scroll > line_h * 10.0);
    assert!((code_panel.result_max_scroll / line_h).fract().abs() < 0.001);
    assert!(code_panel.key(0x28, false, false));
    assert!((code_panel.result_scroll - line_h).abs() < 0.01);
    assert!(code_panel.wheel(-120));
    assert!((code_panel.result_scroll - 4.0 * line_h).abs() < 0.01);
    assert!(code_panel.key(0x22, false, false));
    let step = code_panel.result_scroll - 4.0 * line_h;
    assert!(step >= line_h);
    assert!((step / line_h).fract().abs() < 0.001, "paso: {step}");
    assert!(code_panel.key(0x23, false, false));
    assert_eq!(code_panel.result_scroll, code_panel.result_max_scroll);
    assert!(code_panel.key(0x26, false, false));
    assert!((code_panel.result_scroll - (code_panel.result_max_scroll - line_h)).abs() < 0.01);
    assert!(code_panel.key(0x24, false, false));
    assert_eq!(code_panel.result_scroll, 0.0);

    // Diff: mismas líneas monoespaciadas, rueda de 3 líneas por muesca.
    let mut diff_panel = panel("scroll-diff");
    assert!(diff_panel.select_tool("text.diff"));
    diff_panel.set_result(Ok(ToolOutput::text("diff").with_view(sample_diff(60))));
    render_panel(&mut diff_panel, &Theme::dark(), 648.0, 342.0);
    assert!(diff_panel.result_max_scroll > line_h * 10.0);
    assert!((diff_panel.result_max_scroll / line_h).fract().abs() < 0.001);
    assert!(diff_panel.wheel(-120));
    assert!((diff_panel.result_scroll - 3.0 * line_h).abs() < 0.01);
    assert!(diff_panel.key(0x28, false, false));
    assert!((diff_panel.result_scroll - 4.0 * line_h).abs() < 0.01);
    assert!(diff_panel.key(0x23, false, false));
    assert_eq!(diff_panel.result_scroll, diff_panel.result_max_scroll);
}

#[test]
fn toggle_entre_vista_y_texto_respeta_acciones_y_reinicia_scroll() {
    let mut panel = panel("toggle");
    assert!(panel.select_tool("dev.json.format"));
    let backup = "texto plano de respaldo\nlinea 2\nlinea 3\nlinea 4\nlinea 5\nlinea 6\nlinea 7\nlinea 8\nlinea 9\nlinea 10\nlinea 11\nlinea 12";
    panel.set_result(Ok(ToolOutput::text(backup).with_view(sample_table(20))));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);

    // Acciones existentes: copiar (secundaria) y conmutar; "Guardar como" ya no existe.
    assert!(region_for(&panel, COPY_ID).is_some());
    assert!(region_for(&panel, OPEN_ID).is_none());
    assert!(panel.regions.iter().all(|region| region.id != "tools.save"));
    assert_eq!(panel.copy(), Some(backup.to_string()));

    let toggle = region_for(&panel, RAW_TOGGLE_ID).expect("enlace Ver como texto");
    assert!(
        toggle.w <= 200.0 && toggle.h <= 28.0,
        "enlace discreto: {toggle:?}"
    );
    assert!(panel.wheel(-120));
    assert!(panel.result_scroll > 0.0);

    // Primer clic: pasa a texto plano y reinicia el scroll.
    assert!(click_region(&mut panel, RAW_TOGGLE_ID).is_none());
    assert!(panel.show_raw);
    assert_eq!(panel.result_scroll, 0.0);
    assert_eq!(panel.result_max_scroll, 0.0);
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, RAW_TOGGLE_ID).is_some());
    assert_eq!(panel.copy(), Some(backup.to_string()));
    assert!(panel.wheel(-120));
    assert!(panel.result_scroll > 0.0);

    // Segundo clic: vuelve a la vista y reinicia el scroll.
    assert!(click_region(&mut panel, RAW_TOGGLE_ID).is_none());
    assert!(!panel.show_raw);
    assert_eq!(panel.result_scroll, 0.0);
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.result_max_scroll > 0.0);

    // Un resultado nuevo vuelve a mostrar la vista (no conserva el modo texto).
    assert!(click_region(&mut panel, RAW_TOGGLE_ID).is_none());
    assert!(panel.show_raw);
    panel.set_result(Ok(ToolOutput::text(backup).with_view(sample_table(6))));
    assert!(!panel.show_raw);
    assert_eq!(panel.result_scroll, 0.0);
}

#[test]
fn toggle_solo_aparece_con_vista_y_texto_no_vacios() {
    // Vista con texto vacío: sin enlace de alternar; se pinta la vista.
    let mut empty_text = panel("toggle-empty");
    assert!(empty_text.select_tool("dev.json.format"));
    empty_text.set_result(Ok(ToolOutput::text("").with_view(sample_table(3))));
    render_panel(&mut empty_text, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&empty_text, RAW_TOGGLE_ID).is_none());
    assert!(region_for(&empty_text, COPY_ID).is_none());

    // Vista sin texto: sin enlace; los archivos siguen siendo clicables.
    let mut no_text = panel("toggle-none");
    assert!(no_text.select_tool("files.change_extension"));
    no_text.set_result(Ok(ToolOutput::files(vec![PathBuf::from(
        r"C:\salida\a.png",
    )])
    .with_view(sample_files())));
    render_panel(&mut no_text, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&no_text, RAW_TOGGLE_ID).is_none());
    assert!(region_for(&no_text, COPY_ID).is_none());
    assert!(region_for(&no_text, FILE_ID).is_some());

    // Solo texto (sin vista): comportamiento de siempre, sin enlace de alternar.
    let mut legacy = panel("toggle-legacy");
    assert!(legacy.select_tool("dev.json.format"));
    let long_text = (1..=40)
        .map(|n| format!("linea {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    legacy.set_result(Ok(ToolOutput::text(&long_text)));
    render_panel(&mut legacy, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&legacy, RAW_TOGGLE_ID).is_none());
    assert!(region_for(&legacy, COPY_ID).is_some());
    assert!(legacy.result_max_scroll > 0.0);
    assert!(legacy.wheel(-120));
    assert!((legacy.result_scroll - LINE_H * 3.0).abs() < 0.01);
    assert!(legacy.key(0x28, false, false));
    assert!((legacy.result_scroll - LINE_H * 4.0).abs() < 0.01);
    assert!(legacy.key(0x23, false, false));
    assert_eq!(legacy.result_scroll, legacy.result_max_scroll);
    assert!(legacy.key(0x24, false, false));
    assert_eq!(legacy.result_scroll, 0.0);

    // Error: tarjeta de error de siempre, sin vista ni enlace.
    let mut error = panel("toggle-error");
    assert!(error.select_tool("dev.json.format"));
    error.set_result(Err("JSON inválido en la línea 3".into()));
    render_panel(&mut error, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&error, RAW_TOGGLE_ID).is_none());
    assert!(region_for(&error, COPY_ID).is_none());
    assert_eq!(error.copy(), None);
}

#[test]
fn vista_de_archivos_integra_enlaces_y_carpeta_clicables() {
    let mut files_panel = panel("files-view");
    assert!(files_panel.select_tool("files.change_extension"));
    let output = ToolOutput::mixed(
        Some("Cambiados 3 archivos".into()),
        vec![
            PathBuf::from(r"C:\salida\banner.png"),
            PathBuf::from(r"C:\salida\hero.webp"),
        ],
        Some(PathBuf::from(r"C:\fotos\salida")),
    )
    .with_view(sample_files());
    files_panel.set_result(Ok(output));
    render_panel(&mut files_panel, &Theme::dark(), 648.0, 342.0);
    let file_regions: Vec<Rect> = files_panel
        .regions
        .iter()
        .filter(|region| region.id == FILE_ID)
        .map(|region| region.rect)
        .collect();
    assert_eq!(file_regions.len(), 2);
    let folder = region_for(&files_panel, FOLDER_ID).expect("fila de carpeta");
    assert!(file_regions.iter().all(|row| row.y + row.h <= folder.y));

    // El primer archivo de la vista abre el primer archivo de salida.
    let first = file_regions[0];
    assert_eq!(
        files_panel.click(first.x + first.w / 2.0, first.y + first.h / 2.0),
        Some(ToolsAction::Open(r"C:\salida\banner.png".into()))
    );
    // La carpeta de salida del resultado tiene prioridad sobre la de la vista.
    assert_eq!(
        click_region(&mut files_panel, FOLDER_ID),
        Some(ToolsAction::Open(r"C:\fotos\salida".into()))
    );

    // Sin output.folder: se usa view.folder y sigue siendo clicable.
    let mut only_view_folder = panel("files-folder");
    assert!(only_view_folder.select_tool("files.change_extension"));
    only_view_folder.set_result(Ok(ToolOutput::files(Vec::new()).with_view(sample_files())));
    render_panel(&mut only_view_folder, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&only_view_folder, FILE_ID).is_none());
    assert_eq!(
        click_region(&mut only_view_folder, FOLDER_ID),
        Some(ToolsAction::Open(r"C:\salida".into()))
    );

    // Si output.files trae más archivos que la vista, se añaden al final y son clicables.
    let mut extras = panel("files-extra");
    assert!(extras.select_tool("files.change_extension"));
    extras.set_result(Ok(ToolOutput::mixed(
        None,
        vec![
            PathBuf::from(r"C:\salida\banner.png"),
            PathBuf::from(r"C:\salida\hero.webp"),
            PathBuf::from(r"C:\salida\informe.pdf"),
            PathBuf::from(r"C:\salida\extra.txt"),
        ],
        None,
    )
    .with_view(sample_files())));
    render_panel(&mut extras, &Theme::dark(), 648.0, 342.0);
    // La lista tiene scroll en la vista unica: Fin lleva al ultimo archivo (el extra).
    assert!(extras.key(0x23, false, false));
    render_panel(&mut extras, &Theme::dark(), 648.0, 342.0);
    let last = extras
        .regions
        .iter()
        .rfind(|region| region.id == FILE_ID)
        .map(|region| region.rect)
        .expect("archivo extra");
    assert_eq!(
        extras.click(last.x + last.w / 2.0, last.y + last.h / 2.0),
        Some(ToolsAction::Open(r"C:\salida\extra.txt".into()))
    );
}

#[test]
fn enlaces_de_archivos_se_conservan_bajo_otras_vistas() {
    let mut panel = panel("links-view");
    assert!(panel.select_tool("dev.json.format"));
    panel.set_result(Ok(ToolOutput::mixed(
        Some("Listo".into()),
        vec![PathBuf::from(r"C:\salida\a.json")],
        Some(PathBuf::from(r"C:\salida")),
    )
    .with_view(sample_table(4))));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, FILE_ID).is_some());
    assert!(region_for(&panel, FOLDER_ID).is_some());
    assert_eq!(
        click_region(&mut panel, FILE_ID),
        Some(ToolsAction::Open(r"C:\salida\a.json".into()))
    );
    assert_eq!(
        click_region(&mut panel, FOLDER_ID),
        Some(ToolsAction::Open(r"C:\salida".into()))
    );
}

#[test]
fn view_invalida_en_error_no_se_pinta() {
    // Un error nunca tiene vista: se queda en la tarjeta de error con su texto.
    let mut panel = panel("error-no-view");
    assert!(panel.select_tool("dev.json.format"));
    panel.set_result(Err("fallo controlado".into()));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.active_view().is_none());
    assert!(region_for(&panel, RAW_TOGGLE_ID).is_none());
    assert_eq!(panel.copy(), None);
}

#[test]
#[ignore = "genera capturas de las vistas en capturas-tools-views/"]
fn tools_views_demo_capturas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-tools-views");
    fs::create_dir_all(&dir).expect("crear carpeta de capturas");

    let draw_sheet = |theme: &Theme, name: &str| {
        let cell_w = 648u32;
        let cell_h = 342u32;
        let gap = 12u32;
        let cols = 2u32;
        let views = sample_views();
        let rows = (views.len() as u32).div_ceil(cols);
        let sheet_w = cols * cell_w + (cols + 1) * gap;
        let sheet_h = rows * cell_h + (rows + 1) * gap;
        let target = BitmapTarget::new(sheet_w, sheet_h).expect("bitmap hoja");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, sheet_w as f32, sheet_h as f32),
                        0.0,
                        theme.window,
                    )?;
                    for (index, (tool_id, _, view)) in views.iter().enumerate() {
                        let col = index as u32 % cols;
                        let row = index as u32 / cols;
                        let x = (gap + col * (cell_w + gap)) as f32;
                        let y = (gap + row * (cell_h + gap)) as f32;
                        painter.rounded_rect(
                            Rect::new(x, y, cell_w as f32, cell_h as f32),
                            16.0,
                            theme.surface_top,
                        )?;
                        let mut panel = panel("captura-hoja");
                        assert!(panel.select_tool(tool_id));
                        panel.set_result(Ok(ToolOutput::text(
                            "respaldo de texto\nsegunda linea\ntercera linea",
                        )
                        .with_view(view.clone())));
                        painter.with_transform(1.0, x, y, |painter| {
                            panel.draw_embedded(painter, theme, (cell_w as f32, cell_h as f32))
                        })?;
                    }
                    Ok(())
                })
            })
            .expect("pintar hoja");
        target.save_png(&dir.join(name)).expect("guardar hoja");
    };
    draw_sheet(&Theme::dark(), "hoja-oscuro.png");
    draw_sheet(&Theme::light(), "hoja-claro.png");

    let save_panel = |name: &str, theme: &Theme, panel: &mut ToolsPanel| {
        let width = 648u32;
        let height = 342u32;
        let target = BitmapTarget::new(width, height).expect("bitmap panel");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        0.0,
                        theme.window,
                    )?;
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        22.0,
                        theme.surface_top,
                    )?;
                    panel.draw_embedded(painter, theme, (width as f32, height as f32))
                })
            })
            .expect("pintar panel");
        target
            .save_png(&dir.join(name))
            .expect("guardar captura de panel");
    };

    // Pilotos reales (contadores, diff y color) y velocidad sintética en los dos temas.
    let registry = ToolRegistry::with_builtin();
    let ctx = dux_tools::SimpleContext::new(std::env::temp_dir());
    let pilots: Vec<(&str, &str, ToolInput)> = vec![
        (
            "text.word_count",
            "piloto-word-count",
            ToolInput::new().with(
                "text",
                "DUX es una caja de herramientas rápida y ligera.\nCada utilidad vive dentro de la isla.",
            ),
        ),
        (
            "text.char_count",
            "piloto-char-count",
            ToolInput::new().with("text", "Hola mundo\ncon dos líneas"),
        ),
        (
            "text.diff",
            "piloto-diff",
            ToolInput::new()
                .with(
                    "left",
                    "uno\ndos\ntres\ncuatro\ncinco\nseis\nsiete\nuno\ndos\ntres\ncuatro\ncinco\nseis\nsiete\n",
                )
                .with(
                    "right",
                    "uno\nDOS\ntres\ncuatro\ncinco\nseis\nsiete\nocho\nnueve\ndiez\notra\nmas\nlinea\nfinal\n",
                ),
        ),
        (
            "dev.color.convert",
            "piloto-color",
            ToolInput::new().with("color", "#3b82f6"),
        ),
    ];
    for theme in [Theme::dark(), Theme::light()] {
        let suffix = if theme.is_light { "claro" } else { "oscuro" };
        for (tool_id, name, input) in &pilots {
            let tool = registry.get(tool_id).expect("herramienta piloto");
            let output = tool.run(input, &ctx).expect("ejecutar piloto");
            assert!(
                output.view.is_some(),
                "el piloto {tool_id} debe exportar vista"
            );
            let mut panel = panel("captura-piloto");
            assert!(panel.select_tool(tool_id));
            panel.set_result(Ok(output));
            save_panel(&format!("{name}-{suffix}.png"), &theme, &mut panel);
        }
        let mut panel = panel("captura-speed");
        assert!(panel.select_tool("network.speed_test"));
        panel.set_result(Ok(ToolOutput::text(
            "Bajada: 93.4 Mbps · Subida: 41.2 Mbps · Latencia: 12.3 ms\nServidor: Mi Fibra ISP (Piura, Peru)",
        )
        .with_view(sample_speed(Some("Mi Fibra ISP (Piura, Peru)")))));
        save_panel(
            &format!("piloto-speedtest-{suffix}.png"),
            &theme,
            &mut panel,
        );
    }
}

// ---------------------------------------------------------------------------
// Teclado en pantalla de calculadoras (calc.basic / calc.scientific)
// ---------------------------------------------------------------------------

fn keypad_region_count(panel: &ToolsPanel) -> usize {
    panel
        .regions
        .iter()
        .filter(|region| region.id == KEYPAD_ID)
        .count()
}

fn keypad_extra_for(tool_id: &str, label: &str) -> u64 {
    let spec = keypad_spec(tool_id).expect("teclado de la calculadora");
    (0..)
        .map_while(|index| keypad_key_at(spec, index).map(|key| (index, key)))
        .find(|(_, key)| key.label == label)
        .map(|(index, _)| index as u64)
        .unwrap_or_else(|| panic!("tecla {label} en {tool_id}"))
}

fn keypad_rect(panel: &ToolsPanel, extra: u64) -> Option<Rect> {
    panel
        .regions
        .iter()
        .rev()
        .find(|region| region.id == KEYPAD_ID && region.extra == extra)
        .map(|region| region.rect)
}

fn click_keypad_index(panel: &mut ToolsPanel, index: u64) -> Option<ToolsAction> {
    let rect = keypad_rect(panel, index).expect("tecla sin region");
    panel.click(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn click_keypad(panel: &mut ToolsPanel, tool_id: &str, label: &str) -> Option<ToolsAction> {
    let extra = keypad_extra_for(tool_id, label);
    click_keypad_index(panel, extra)
}

fn expression(panel: &ToolsPanel) -> Option<&str> {
    panel.form.as_ref()?.value("expression")
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn teclado_solo_en_calculadoras_y_siempre_en_la_vista_unica() {
    for (tool_id, keys) in [("calc.basic", 22usize), ("calc.scientific", 35)] {
        let mut panel = panel("keypad-visible");
        assert!(panel.select_tool(tool_id));
        render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
        let mut extras: Vec<u64> = panel
            .regions
            .iter()
            .filter(|region| region.id == KEYPAD_ID)
            .map(|region| region.extra)
            .collect();
        extras.sort_unstable();
        assert_eq!(extras, (0..keys as u64).collect::<Vec<_>>(), "{tool_id}");
        // Live: no hay boton Ejecutar.
        assert!(region_for(&panel, EXECUTE_ID).is_none(), "{tool_id}");

        // Al ejecutar y con resultado, el teclado sigue en la misma vista.
        panel.form.as_mut().unwrap().set_value("expression", "2+2");
        panel.on_form_changed();
        panel.execute_selected();
        render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
        assert_eq!(keypad_region_count(&panel), keys);
        panel.set_result(Ok(ToolOutput::text("4")));
        render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
        assert_eq!(keypad_region_count(&panel), keys);
        assert!(panel.is_result_view());
        assert!(panel.form.is_some());
    }

    for tool_id in [
        "text.word_count",
        "dev.json.format",
        "calc.percentage",
        "calc.discount",
    ] {
        let mut panel = panel("keypad-ausente");
        assert!(panel.select_tool(tool_id));
        render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
        assert_eq!(keypad_region_count(&panel), 0, "{tool_id}");
    }
}

#[test]
fn teclado_basico_inserta_respeta_caret_borra_limpia_y_ejecuta() {
    let mut panel = panel("keypad-basic");
    panel.set_cancel_supported(true);
    assert!(panel.select_tool("calc.basic"));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(expression(&panel), Some(""));
    assert!(region_for(&panel, EXECUTE_ID).is_none());

    // Insercion al final y foco en el campo de expresion.
    assert!(click_keypad(&mut panel, "calc.basic", "7").is_none());
    assert_eq!(expression(&panel), Some("7"));
    assert_eq!(panel.form.as_ref().unwrap().focused(), Some("expression"));
    assert!(panel.is_typing());
    assert!(click_keypad(&mut panel, "calc.basic", "×").is_none());
    assert!(click_keypad(&mut panel, "calc.basic", "8").is_none());
    assert_eq!(expression(&panel), Some("7×8"));

    // Respeta la posicion del cursor: Inicio y luego una tecla inserta delante.
    assert!(panel.key(VK_HOME, false, false));
    assert!(click_keypad(&mut panel, "calc.basic", "(").is_none());
    assert_eq!(expression(&panel), Some("(7×8"));
    // El teclado fisico sigue funcionando en el campo enfocado.
    assert!(panel.char_input('9'));
    assert_eq!(expression(&panel), Some("(97×8"));
    assert!(panel.key(VK_BACK, false, false));
    assert_eq!(expression(&panel), Some("(7×8"));

    // Borrar con la tecla del teclado en pantalla.
    assert!(click_keypad(&mut panel, "calc.basic", "⌫").is_none());
    assert_eq!(expression(&panel), Some("7×8"));
    assert!(panel.key(VK_END, false, false));
    assert!(click_keypad(&mut panel, "calc.basic", "⌫").is_none());
    assert_eq!(expression(&panel), Some("7×"));

    // C limpia solo la expresion y conserva el foco.
    assert!(click_keypad(&mut panel, "calc.basic", "C").is_none());
    assert_eq!(expression(&panel), Some(""));
    assert_eq!(panel.form.as_ref().unwrap().focused(), Some("expression"));

    // Secuencia completa: 2 + 3 × 4 y "=" ejecuta ya sin esperar al debounce.
    for label in ["2", "+", "3", "×", "4"] {
        assert!(click_keypad(&mut panel, "calc.basic", label).is_none());
    }
    assert_eq!(expression(&panel), Some("2+3×4"));
    assert!(click_keypad(&mut panel, "calc.basic", "=").is_none());
    let request = panel.take_run_request().expect("peticion al pulsar =");
    assert_eq!(request.id, "calc.basic");
    assert_eq!(request.input.text("expression"), "2+3×4");
    assert!(panel.is_running_view());
    assert!(panel.take_run_request().is_none());
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, CANCEL_ID).is_some());

    // El resultado convive con el formulario y el teclado en la misma vista.
    panel.set_result(Ok(ToolOutput::text("14")));
    assert!(panel.is_result_view());
    assert!(panel.form.is_some());
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(keypad_region_count(&panel), 22);
    assert_eq!(expression(&panel), Some("2+3×4"));
    assert!(region_for(&panel, CANCEL_ID).is_none());

    // C limpia la expresion y, al quedar vacia, tambien el resultado (Live no ejecuta vacio).
    assert!(click_keypad(&mut panel, "calc.basic", "C").is_none());
    assert_eq!(expression(&panel), Some(""));
    assert!(!panel.is_result_view());
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(keypad_region_count(&panel), 22);
    // Las teclas siguen respondiendo tras limpiar.
    assert!(click_keypad(&mut panel, "calc.basic", "%").is_none());
    assert_eq!(expression(&panel), Some("%"));
    assert!(click_keypad(&mut panel, "calc.basic", "C").is_none());
    assert!(click_keypad(&mut panel, "calc.basic", "^").is_none());
    assert_eq!(expression(&panel), Some("^"));
}

#[test]
fn teclado_cientifico_funciones_constantes_y_vista() {
    let mut panel = panel("keypad-sci");
    assert!(panel.select_tool("calc.scientific"));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(keypad_region_count(&panel), 35);

    // sin(30) en grados (por defecto) da 0.5 al ejecutar con "=".
    for label in ["sin", "3", "0", ")"] {
        assert!(click_keypad(&mut panel, "calc.scientific", label).is_none());
    }
    assert_eq!(expression(&panel), Some("sin(30)"));
    assert!(click_keypad(&mut panel, "calc.scientific", "=").is_none());
    let request = panel.take_run_request().expect("peticion cientifica");
    assert_eq!(request.id, "calc.scientific");
    assert_eq!(request.input.text("expression"), "sin(30)");
    assert_eq!(request.input.text("angle"), "deg");
    let registry = ToolRegistry::with_builtin();
    let ctx = dux_tools::SimpleContext::new(std::env::temp_dir());
    let output = registry
        .get(request.id)
        .expect("calculadora cientifica")
        .run(&request.input, &ctx)
        .expect("evaluar sin(30)");
    assert_eq!(output.text.as_deref(), Some("0.5"));
    panel.set_result(Ok(output));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(keypad_region_count(&panel), 35);
    assert_eq!(expression(&panel), Some("sin(30)"));

    // El toggle de vista del resultado (vista/texto) no interfiere con el teclado.
    assert!(region_for(&panel, RAW_TOGGLE_ID).is_some());
    assert!(click_region(&mut panel, RAW_TOGGLE_ID).is_none());
    assert!(panel.show_raw);
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(keypad_region_count(&panel), 35);
    assert!(click_region(&mut panel, RAW_TOGGLE_ID).is_none());
    assert!(!panel.show_raw);

    // La expresion sigue intacta y C limpia el campo y el resultado.
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert_eq!(expression(&panel), Some("sin(30)"));
    assert!(click_keypad(&mut panel, "calc.scientific", "C").is_none());
    assert_eq!(expression(&panel), Some(""));
    assert!(!panel.is_result_view());

    // Cada tecla Insert escribe exactamente el texto que espera el evaluador.
    let spec = keypad_spec("calc.scientific").expect("teclado cientifico");
    let mut inserted = 0usize;
    for index in 0..keypad_region_count(&panel) {
        let key = keypad_key_at(spec, index).expect("tecla");
        if !matches!(key.action, KeypadAction::Insert(_)) {
            continue;
        }
        inserted += 1;
        panel.form.as_mut().unwrap().set_value("expression", "");
        assert!(
            keypad_extra_for("calc.scientific", key.label) == index as u64,
            "indice de {}",
            key.label
        );
        assert!(click_keypad_index(&mut panel, index as u64).is_none());
        let expected = match key.action {
            KeypadAction::Insert(text) => text,
            _ => unreachable!(),
        };
        assert_eq!(expression(&panel), Some(expected), "tecla {}", key.label);
        assert_eq!(panel.form.as_ref().unwrap().focused(), Some("expression"));
    }
    assert_eq!(inserted, 32);

    // x^y, pi, e y raiz se insertan con su texto evaluable.
    for (labels, expected) in [
        (&["2", "x^y", "3"][..], "2^3"),
        (&["π"][..], "pi"),
        (&["e"][..], "e"),
        (&["√", "1", "6", ")"][..], "sqrt(16)"),
        (&["ln", "e", ")"][..], "ln(e)"),
        (&["abs", "−", "5", ")"][..], "abs(−5)"),
        (&["cbrt", "8", ")"][..], "cbrt(8)"),
        (&["asin", "1", ")"][..], "asin(1)"),
    ] {
        assert!(click_keypad(&mut panel, "calc.scientific", "C").is_none());
        for label in labels {
            assert!(click_keypad(&mut panel, "calc.scientific", label).is_none());
        }
        assert_eq!(expression(&panel), Some(expected));
    }
}

#[test]
fn teclado_cabe_sin_solapes_en_tamanos_embebidos() {
    for (width, height) in [
        (648.0, 342.0),
        (648.0, 324.0),
        (628.0, 294.0),
        (700.0, 360.0),
        (460.0, 342.0),
    ] {
        for tool_id in ["calc.basic", "calc.scientific"] {
            for theme in [Theme::dark(), Theme::light()] {
                let mut panel = panel("keypad-layout");
                assert!(panel.select_tool(tool_id));
                render_panel(&mut panel, &theme, width, height);
                let expected = if tool_id == "calc.basic" { 22 } else { 35 };
                let keypad: Vec<Rect> = panel
                    .regions
                    .iter()
                    .filter(|region| region.id == KEYPAD_ID)
                    .map(|region| region.rect)
                    .collect();
                assert_eq!(keypad.len(), expected, "{tool_id} {width}x{height}");

                // Live sin ejecucion no tiene pie: la tarjeta llega hasta el margen inferior.
                let inner_top = CONTENT_TOP + 8.0;
                let inner_bottom = height - PAD - 8.0;
                let inner_left = PAD + 12.0;
                let inner_right = width - PAD - 12.0;
                assert!(region_for(&panel, EXECUTE_ID).is_none(), "{tool_id}");
                for rect in &keypad {
                    assert!(rect.w >= 28.0, "{tool_id} {width}x{height}: {rect:?}");
                    assert!(rect.h >= 24.0, "{tool_id} {width}x{height}: {rect:?}");
                    assert!(rect.x >= inner_left - 0.5, "izquierda {rect:?}");
                    assert!(rect.x + rect.w <= inner_right + 0.5, "derecha {rect:?}");
                    assert!(rect.y >= inner_top - 0.5, "cabecera {rect:?}");
                    assert!(
                        rect.y + rect.h <= inner_bottom + 0.5,
                        "borde inferior {tool_id} {width}x{height}: {rect:?}"
                    );
                }
                for (i, first) in keypad.iter().enumerate() {
                    for second in &keypad[i + 1..] {
                        assert!(!rects_overlap(*first, *second), "teclas solapadas");
                    }
                }

                // El campo de expresion (y el selector de angulo) quedan a la izquierda,
                // sin solaparse con las teclas.
                let form = panel.form.as_ref().unwrap();
                let field_regions: Vec<Rect> = form
                    .hits()
                    .regions()
                    .iter()
                    .filter(|region| region.id == dux_ui::form::FORM_FIELD)
                    .map(|region| region.rect)
                    .collect();
                assert_eq!(
                    field_regions.len(),
                    if tool_id == "calc.basic" { 1 } else { 2 }
                );
                for field in &field_regions {
                    for rect in &keypad {
                        assert!(!rects_overlap(*field, *rect), "{tool_id} campo/tecla");
                    }
                }
            }
        }
    }

    // Areas pequenas no deben provocar panico ni dibujar fuera de la tarjeta.
    for (width, height) in [(460.0, 260.0), (360.0, 230.0), (300.0, 220.0)] {
        for tool_id in ["calc.basic", "calc.scientific"] {
            let mut panel = panel("keypad-tiny");
            assert!(panel.select_tool(tool_id));
            render_panel(&mut panel, &Theme::dark(), width, height);
            let inner_bottom = height - PAD - 8.0;
            for region in panel.regions.iter().filter(|region| region.id == KEYPAD_ID) {
                assert!(
                    region.rect.y + region.rect.h <= inner_bottom + 0.5,
                    "teclado fuera de la tarjeta en {tool_id} {width}x{height}: {:?}",
                    region.rect
                );
            }
        }
    }
}

#[test]
#[ignore = "genera capturas del teclado en capturas-keypad/"]
fn tools_keypad_demo_capturas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-keypad");
    fs::create_dir_all(&dir).expect("crear carpeta de capturas");

    let save = |name: &str, theme: &Theme, tool_id: &str, expr: &str, width: u32, height: u32| {
        let mut panel = panel("captura-keypad");
        assert!(panel.select_tool(tool_id));
        if !expr.is_empty() {
            let form = panel.form.as_mut().expect("formulario");
            form.set_value("expression", expr);
            form.focus_field("expression");
        }
        let target = BitmapTarget::new(width, height).expect("bitmap");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        0.0,
                        theme.window,
                    )?;
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        22.0,
                        theme.surface_top,
                    )?;
                    panel.draw_embedded(painter, theme, (width as f32, height as f32))
                })
            })
            .expect("pintar panel");
        target.save_png(&dir.join(name)).expect("guardar captura");
    };

    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        save(
            &format!("calc-basic-{suffix}.png"),
            &theme,
            "calc.basic",
            "",
            648,
            342,
        );
        save(
            &format!("calc-scientific-{suffix}.png"),
            &theme,
            "calc.scientific",
            "",
            648,
            342,
        );
    }
    save(
        "calc-basic-ejemplo-oscuro.png",
        &Theme::dark(),
        "calc.basic",
        "2+3×4",
        648,
        342,
    );
    save(
        "calc-scientific-ejemplo-oscuro.png",
        &Theme::dark(),
        "calc.scientific",
        "sin(30)+sqrt(16)",
        648,
        342,
    );
    for (width, height) in [(628, 294), (700, 360)] {
        save(
            &format!("calc-basic-{width}x{height}.png"),
            &Theme::dark(),
            "calc.basic",
            "12×8",
            width,
            height,
        );
        save(
            &format!("calc-scientific-{width}x{height}.png"),
            &Theme::dark(),
            "calc.scientific",
            "2^3+pi",
            width,
            height,
        );
    }
}

// ---------------------------------------------------------------------------
// Flujo unico: modos de ejecucion, debounce, stale y resultado en la misma vista
// ---------------------------------------------------------------------------

fn set_field(panel: &mut ToolsPanel, key: &str, value: &str) {
    panel
        .form
        .as_mut()
        .expect("formulario")
        .set_value(key, value);
    panel.on_form_changed();
}

fn expire_auto_deadline(panel: &mut ToolsPanel) {
    assert!(panel.auto_deadline.is_some(), "no hay debounce pendiente");
    panel.auto_deadline = Some(Instant::now() - Duration::from_millis(1));
}

fn form_key(panel: &ToolsPanel) -> Option<u64> {
    let descriptor = panel.selected_descriptor()?;
    panel.current_key(&descriptor)
}

#[test]
fn live_se_ejecuta_solo_tras_el_debounce_y_no_repite_la_misma_entrada() {
    let mut live = panel("live-debounce");
    assert!(live.select_tool("text.word_count"));
    // Sin texto no se ejecuta ni programa nada.
    assert!(!live.wants_ticks());
    render_panel(&mut live, &Theme::dark(), 648.0, 342.0);
    assert!(live.take_run_request().is_none());
    assert!(region_for(&live, EXECUTE_ID).is_none());

    set_field(&mut live, "text", "hola mundo");
    assert!(live.wants_ticks());
    assert!(live.auto_deadline.is_some());
    // Antes de vencer el debounce no hay peticion aunque se llame a tick.
    live.tick();
    assert!(live.take_run_request().is_none());
    assert!(!live.take_cancel_request());

    expire_auto_deadline(&mut live);
    live.tick();
    let request = live.take_run_request().expect("peticion Live");
    assert_eq!(request.id, "text.word_count");
    assert_eq!(request.input.text("text"), "hola mundo");
    assert!(live.is_running_view());
    assert!(live.set_result_for(request.run_id, Ok(ToolOutput::text("Palabras: 2"))));
    assert!(live.is_result_view());
    assert!(!live.wants_ticks());
    assert_eq!(live.result_text().as_deref(), Some("Palabras: 2"));

    // La misma entrada no se vuelve a encolar ni a ejecutar.
    set_field(&mut live, "text", "hola mundo");
    assert!(!live.wants_ticks());
    assert!(live.take_run_request().is_none());
    live.tick();
    assert!(live.take_run_request().is_none());

    // Al cambiar el texto si se programa otra ejecucion.
    set_field(&mut live, "text", "hola mundo dos");
    assert!(live.wants_ticks());

    // Escribir con el teclado fisico tambien programa el debounce.
    let mut typed = panel("live-char");
    assert!(typed.select_tool("text.word_count"));
    assert!(typed.form.as_mut().unwrap().focus_field("text"));
    assert!(typed.char_input('a'));
    assert!(typed.auto_deadline.is_some());
    assert!(typed.wants_ticks());

    // Una Live con defaults validos arranca sola al abrirse.
    let mut generator = panel("live-open");
    assert!(generator.select_tool("dev.uuid.generate"));
    assert!(generator.wants_ticks());
    expire_auto_deadline(&mut generator);
    generator.tick();
    let request = generator.take_run_request().expect("uuid al abrir");
    assert_eq!(request.id, "dev.uuid.generate");
}

#[test]
fn live_ejecuta_en_tiempo_real_tras_el_debounce() {
    let mut panel = panel("live-real");
    assert!(panel.select_tool("dev.color.convert"));
    set_field(&mut panel, "color", "#3b82f6");
    assert!(panel.wants_ticks());
    panel.tick();
    assert!(panel.take_run_request().is_none());
    std::thread::sleep(Duration::from_millis(190));
    panel.tick();
    let request = panel.take_run_request().expect("color Live tras 190 ms");
    assert_eq!(request.id, "dev.color.convert");
    assert_eq!(request.input.text("color"), "#3b82f6");
}

#[test]
fn instant_se_ejecuta_al_elegir_archivo_o_cambiar_campo() {
    let mut probe = panel("instant");
    assert!(probe.select_tool("video.probe"));
    assert!(!probe.wants_ticks());
    render_panel(&mut probe, &Theme::dark(), 648.0, 342.0);
    assert!(probe.take_run_request().is_none());
    assert!(region_for(&probe, EXECUTE_ID).is_none());

    set_field(&mut probe, "file", r"C:\videos\demo.mp4");
    assert!(probe.auto_deadline.is_some());
    assert!(probe.take_run_request().is_none());
    expire_auto_deadline(&mut probe);
    probe.tick();
    let request = probe.take_run_request().expect("probe instant");
    assert_eq!(request.id, "video.probe");
    assert_eq!(request.input.text("file"), r"C:\videos\demo.mp4");
    assert!(probe.is_running_view());
    assert!(probe.set_result_for(request.run_id, Ok(ToolOutput::text("duración 10 s"))));
    assert!(probe.is_result_view());

    // Cambiar el archivo programa otra ejecucion con otro run_id.
    set_field(&mut probe, "file", r"C:\videos\otro.mp4");
    assert!(probe.auto_deadline.is_some());
    expire_auto_deadline(&mut probe);
    probe.tick();
    let request2 = probe.take_run_request().expect("segundo probe");
    assert_eq!(request2.input.text("file"), r"C:\videos\otro.mp4");
    assert!(request2.run_id > request.run_id);
    // El resultado viejo no pisa al nuevo.
    assert!(!probe.set_result_for(request.run_id, Ok(ToolOutput::text("viejo"))));
    assert!(probe.set_result_for(request2.run_id, Ok(ToolOutput::text("nuevo"))));
    assert_eq!(probe.result_text().as_deref(), Some("nuevo"));

    // Un campo Instant (no solo el archivo) tambien relanza al cambiar.
    let mut palette = panel("instant-field");
    assert!(palette.select_tool("image.palette"));
    set_field(&mut palette, "file", r"C:\fotos\a.png");
    expire_auto_deadline(&mut palette);
    palette.tick();
    let first = palette.take_run_request().expect("paleta inicial");
    palette.set_result_for(first.run_id, Ok(ToolOutput::text("8 colores")));
    set_field(&mut palette, "colors", "4");
    expire_auto_deadline(&mut palette);
    palette.tick();
    let second = palette.take_run_request().expect("paleta con 4 colores");
    assert_eq!(second.input.text("colors"), "4");
}

#[test]
fn manual_no_se_ejecuta_solo_y_muestra_ejecutar_solo_si_es_valido() {
    let mut panel = panel("manual-flow");
    panel.set_cancel_supported(true);
    assert!(panel.select_tool("image.compress"));
    // Campos requeridos vacios: sin Ejecutar y sin ejecucion automatica.
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.take_run_request().is_none());
    assert!(!panel.wants_ticks());
    assert!(region_for(&panel, EXECUTE_ID).is_none());

    set_field(&mut panel, "file", r"C:\fotos\a.png");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(
        !panel.wants_ticks(),
        "Manual no programa ejecucion automatica"
    );
    assert!(panel.auto_deadline.is_none());
    panel.tick();
    assert!(panel.take_run_request().is_none());
    assert!(region_for(&panel, EXECUTE_ID).is_some());

    // Clic en Ejecutar pide la ejecucion y mantiene la herramienta abierta.
    assert!(click_region(&mut panel, EXECUTE_ID).is_none());
    let request = panel.take_run_request().expect("peticion manual");
    assert_eq!(request.id, "image.compress");
    assert!(panel.is_running_view());
    assert_eq!(panel.selected_id, Some("image.compress"));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, EXECUTE_ID).is_none());
    assert!(region_for(&panel, CANCEL_ID).is_some());

    // El resultado aparece en la misma vista, con el formulario visible y sin estado aparte.
    assert!(panel.set_result_for(
        request.run_id,
        Ok(ToolOutput::mixed(
            Some("Ahorro: 62 %".into()),
            vec![PathBuf::from(r"C:\fotos\a-comprimida.png")],
            None,
        ))
    ));
    assert!(panel.is_result_view());
    assert!(panel.form.is_some());
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.form_area.h > 0.0, "formulario visible con resultado");
    assert!(
        panel.result_area.h > 0.0,
        "resultado visible en la misma vista"
    );
    assert!(region_for(&panel, EXECUTE_ID).is_some());
    assert!(region_for(&panel, CANCEL_ID).is_none());
    assert!(region_for(&panel, COPY_ID).is_some());

    // Cambiar un campo deja el resultado como desactualizado sin borrarlo.
    set_field(&mut panel, "quality", "70");
    assert!(panel.is_result_view(), "se conserva el resultado anterior");
    assert_eq!(panel.result_text().as_deref(), Some("Ahorro: 62 %"));
    let result_key = panel.result.as_ref().and_then(|result| result.key);
    assert_ne!(result_key, form_key(&panel), "resultado desactualizado");
    assert!(!panel.wants_ticks());
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, EXECUTE_ID).is_some());

    // Reejecutar sustituye el resultado; el de la ejecucion vieja se ignora.
    assert!(click_region(&mut panel, EXECUTE_ID).is_none());
    let request2 = panel.take_run_request().expect("reejecutar manual");
    assert!(request2.run_id > request.run_id);
    assert!(!panel.set_result_for(request.run_id, Ok(ToolOutput::text("viejo"))));
    assert_eq!(panel.result_text().as_deref(), Some("Ahorro: 62 %"));
    assert!(panel.set_result_for(request2.run_id, Ok(ToolOutput::text("nuevo"))));
    assert_eq!(panel.result_text().as_deref(), Some("nuevo"));
    assert_eq!(form_key(&panel), panel.result.as_ref().and_then(|r| r.key));
}

#[test]
fn cambiar_campos_cancela_la_ejecucion_anterior_y_descarta_su_resultado() {
    let mut panel = panel("cancel-auto");
    assert!(panel.select_tool("calc.basic"));
    set_field(&mut panel, "expression", "2+2");
    expire_auto_deadline(&mut panel);
    panel.tick();
    let first = panel.take_run_request().expect("primera ejecucion");
    assert_eq!(first.input.text("expression"), "2+2");
    assert!(panel.is_running_view());

    // Llega un cambio mientras la primera sigue en curso.
    set_field(&mut panel, "expression", "3+3");
    assert!(panel.take_cancel_request(), "se pide cancelar la anterior");
    assert!(panel.wants_ticks());
    // El resultado viejo (o cancelado) se ignora.
    assert!(!panel.set_result_for(first.run_id, Ok(ToolOutput::text("4"))));
    assert!(!panel.is_result_view());

    // Al vencer el debounce se lanza la nueva.
    expire_auto_deadline(&mut panel);
    panel.tick();
    let second = panel.take_run_request().expect("segunda ejecucion");
    assert_eq!(second.input.text("expression"), "3+3");
    assert!(second.run_id > first.run_id);
    // Aunque llegue tarde el de la primera, no pisa el de la segunda.
    assert!(!panel.set_result_for(first.run_id, Ok(ToolOutput::text("4"))));
    assert!(panel.set_result_for(second.run_id, Ok(ToolOutput::text("6"))));
    assert_eq!(panel.result_text().as_deref(), Some("6"));
}

#[test]
fn campos_invalidos_o_vacios_no_disparan_ejecucion_automatica() {
    let mut panel = panel("auto-invalid");
    assert!(panel.select_tool("calc.discount"));
    // price y discount son obligatorios: vacios no ejecutan.
    assert!(!panel.wants_ticks());
    set_field(&mut panel, "price", "100");
    assert!(!panel.wants_ticks(), "falta discount");
    set_field(&mut panel, "discount", "abc");
    assert!(!panel.wants_ticks(), "discount no es un numero valido");
    set_field(&mut panel, "discount", "20");
    assert!(panel.auto_deadline.is_some());
    expire_auto_deadline(&mut panel);
    panel.tick();
    let request = panel.take_run_request().expect("descuento valido");
    assert!(panel.set_result_for(request.run_id, Ok(ToolOutput::text("80"))));
    assert!(panel.is_result_view());

    // Vaciar un obligatorio descarta el resultado y no lanza nada.
    set_field(&mut panel, "price", "");
    assert!(!panel.wants_ticks());
    assert!(!panel.is_result_view());
    panel.tick();
    assert!(panel.take_run_request().is_none());

    // Lector QR (Manual con archivo opcional): con el campo vacio no se auto-ejecuta,
    // pero ofrece Ejecutar para capturar y seleccionar el QR en pantalla.
    assert!(panel.select_tool("system.qr_read"));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(!panel.wants_ticks());
    assert!(
        region_for(&panel, EXECUTE_ID).is_some(),
        "QR sin archivo ofrece Ejecutar para capturar la pantalla"
    );
    set_field(&mut panel, "file", "   ");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(!panel.wants_ticks());
    assert!(region_for(&panel, EXECUTE_ID).is_some());
    set_field(&mut panel, "file", r"C:\fotos\qr.png");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(!panel.wants_ticks());
    assert!(region_for(&panel, EXECUTE_ID).is_some());

    // Manual con numero invalido no muestra Ejecutar.
    assert!(panel.select_tool("files.split"));
    set_field(&mut panel, "file", r"C:\datos\a.bin");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, EXECUTE_ID).is_none(), "falta part_size");
    set_field(&mut panel, "part_size", "abc");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(
        region_for(&panel, EXECUTE_ID).is_none(),
        "part_size invalido"
    );
    set_field(&mut panel, "part_size", "10");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(region_for(&panel, EXECUTE_ID).is_some());
}

#[test]
fn indicador_actualizando_y_resultado_en_la_misma_vista() {
    let mut panel = panel("updating");
    assert!(panel.select_tool("video.probe"));
    set_field(&mut panel, "file", r"C:\videos\demo.mp4");
    // Debounce pendiente sin resultado: se reserva la zona de resultado.
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.form_area.h > 0.0);
    assert!(panel.result_area.h > 0.0);
    assert!(!panel.is_result_view());
    // Ejecutando sin resultado: sigue la misma vista y aparece Cancelar.
    panel.set_cancel_supported(true);
    expire_auto_deadline(&mut panel);
    panel.tick();
    let request = panel.take_run_request().expect("probe");
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.is_running_view());
    assert!(region_for(&panel, CANCEL_ID).is_some());
    assert!(panel.form_area.h > 0.0);
    assert!(panel.result_area.h > 0.0);
    // Con resultado, la vista de resultado queda dentro de la misma tarjeta.
    panel.set_result_for(request.run_id, Ok(ToolOutput::text("duración 10 s")));
    render_panel(&mut panel, &Theme::dark(), 648.0, 342.0);
    assert!(panel.is_result_view());
    assert!(panel.form_area.h > 0.0);
    assert!(panel.result_area.h > 0.0);
    assert!(region_for(&panel, CANCEL_ID).is_none());
    assert!(region_for(&panel, COPY_ID).is_some());
}

#[test]
fn escape_vuelve_al_catalogo_y_en_el_catalogo_lo_deja_a_la_isla() {
    let mut panel = panel("escape");
    assert!(panel.select_tool("calc.basic"));
    // Dentro de una herramienta Escape solo vuelve al catalogo (no cierra la isla).
    assert!(panel.key(0x1B, false, false));
    assert!(panel.selected_id.is_none());
    // En el catalogo Tools no consume Escape: la app decide colapsar/cerrar.
    assert!(!panel.key(0x1B, false, false));
}

#[test]
#[ignore = "genera capturas del flujo en capturas-tools-r15/"]
fn tools_flow_demo_capturas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-tools-r15");
    fs::create_dir_all(&dir).expect("crear carpeta de capturas");
    let ctx = dux_tools::SimpleContext::new(std::env::temp_dir());
    let registry = ToolRegistry::with_builtin();

    let save = |name: &str, theme: &Theme, panel: &mut ToolsPanel| {
        let width = 648u32;
        let height = 324u32;
        let target = BitmapTarget::new(width, height).expect("bitmap panel");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        0.0,
                        theme.window,
                    )?;
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        22.0,
                        theme.surface_top,
                    )?;
                    panel.draw_embedded(painter, theme, (width as f32, height as f32))
                })
            })
            .expect("pintar panel");
        target
            .save_png(&dir.join(name))
            .expect("guardar captura del flujo");
    };

    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Catalogo.
        let mut catalog = panel("cap-flow-catalog");
        save(&format!("catalogo-{suffix}.png"), &theme, &mut catalog);

        // Live: calculadora con resultado en la misma vista y sin boton Ejecutar.
        let mut live = panel("cap-flow-live");
        assert!(live.select_tool("calc.basic"));
        set_field(&mut live, "expression", "2+3×4");
        expire_auto_deadline(&mut live);
        live.tick();
        let request = live.take_run_request().expect("peticion calc.basic");
        let output = registry
            .get("calc.basic")
            .expect("calculadora")
            .run(&request.input, &ctx)
            .expect("evaluar 2+3×4");
        assert!(live.set_result_for(request.run_id, Ok(output)));
        save(&format!("live-calculadora-{suffix}.png"), &theme, &mut live);

        // Instant: probe con archivo elegido y metadatos en la misma vista.
        let mut instant = panel("cap-flow-instant");
        assert!(instant.select_tool("video.probe"));
        set_field(&mut instant, "file", r"C:\videos\demo.mp4");
        expire_auto_deadline(&mut instant);
        instant.tick();
        let request = instant.take_run_request().expect("peticion video.probe");
        let output = ToolOutput::text(
            "Contenedor: MP4 (H.264 + AAC)\nResolución: 1920 × 1080\nDuración: 00:01:34.20",
        )
        .with_view(sample_key_values());
        assert!(instant.set_result_for(request.run_id, Ok(output)));
        save(&format!("instant-probe-{suffix}.png"), &theme, &mut instant);

        // Manual con resultado actual y boton Ejecutar.
        let compress_output = || {
            ToolOutput::mixed(
                Some("Ahorro: 62 %\nOriginal: 2.4 MB\nFinal: 0.9 MB".into()),
                vec![PathBuf::from(r"C:\fotos\foto-comprimida.jpg")],
                None,
            )
            .with_view(ResultView::Stats(StatsView {
                items: vec![
                    StatItem::new("Ahorro", "62 %").hero(),
                    StatItem::new("Original", "2.4 MB"),
                    StatItem::new("Final", "0.9 MB"),
                    StatItem::new("Calidad", "85"),
                ],
            }))
        };
        let mut manual = panel("cap-flow-manual");
        manual.set_cancel_supported(true);
        assert!(manual.select_tool("image.compress"));
        set_field(&mut manual, "file", r"C:\fotos\foto.jpg");
        set_field(&mut manual, "quality", "85");
        manual.execute_selected();
        let request = manual.take_run_request().expect("peticion manual");
        assert!(manual.set_result_for(request.run_id, Ok(compress_output())));
        save(
            &format!("manual-resultado-{suffix}.png"),
            &theme,
            &mut manual,
        );

        // Manual con el resultado desactualizado tras cambiar la calidad.
        set_field(&mut manual, "quality", "70");
        save(
            &format!("manual-desactualizado-{suffix}.png"),
            &theme,
            &mut manual,
        );

        // Manual ejecutando con Cancelar visible.
        let mut running = panel("cap-flow-running");
        running.set_cancel_supported(true);
        assert!(running.select_tool("image.compress"));
        set_field(&mut running, "file", r"C:\fotos\foto.jpg");
        set_field(&mut running, "quality", "85");
        running.execute_selected();
        let _request = running.take_run_request().expect("peticion en curso");
        running.set_progress(Some(0.42), Some("Comprimiendo imagen…".into()));
        save(
            &format!("manual-ejecutando-{suffix}.png"),
            &theme,
            &mut running,
        );
    }
}

// ---------------------------------------------------------------------------
// Vista previa visual: peticion desde el boton del pie y aplicacion de valores
// ---------------------------------------------------------------------------

#[test]
fn vista_previa_pide_imagen_y_aplica_el_recorte() {
    let mut imagen = panel("preview-image");
    let theme = Theme::dark();
    assert!(imagen.select_tool("image.crop"));
    assert!(render_panel(&mut imagen, &theme, 648.0, 324.0));
    assert!(
        region_for(&imagen, PREVIEW_ID).is_none(),
        "sin archivo no hay boton de vista previa"
    );
    set_field(&mut imagen, "file", r"C:\fotos\paisaje.png");
    set_field(&mut imagen, "x", "10");
    set_field(&mut imagen, "y", "20");
    set_field(&mut imagen, "width", "300");
    set_field(&mut imagen, "height", "200");
    assert!(render_panel(&mut imagen, &theme, 648.0, 324.0));
    assert!(region_for(&imagen, PREVIEW_ID).is_some());
    let _ = click_region(&mut imagen, PREVIEW_ID);
    let request = imagen
        .take_preview_request()
        .expect("peticion de vista previa");
    assert_eq!(request.kind, PreviewKind::Image);
    assert_eq!(request.path, PathBuf::from(r"C:\fotos\paisaje.png"));
    assert_eq!(
        request.initial,
        PreviewValues::ImageCrop {
            x: 10,
            y: 20,
            width: 300,
            height: 200
        }
    );
    assert!(imagen.take_preview_request().is_none());
    assert!(imagen.apply_preview_values(PreviewValues::ImageCrop {
        x: 5,
        y: 6,
        width: 120,
        height: 80
    }));
    let form = imagen.form.as_ref().expect("formulario");
    assert_eq!(form.value("x"), Some("5"));
    assert_eq!(form.value("y"), Some("6"));
    assert_eq!(form.value("width"), Some("120"));
    assert_eq!(form.value("height"), Some("80"));
    // Con los mismos valores no cambia nada.
    assert!(!imagen.apply_preview_values(PreviewValues::ImageCrop {
        x: 5,
        y: 6,
        width: 120,
        height: 80
    }));
}

#[test]
fn vista_previa_de_video_y_audio_aplica_el_rango() {
    let mut video = panel("preview-video");
    let theme = Theme::dark();
    assert!(video.select_tool("video.trim"));
    set_field(&mut video, "file", r"C:\videos\clip.mp4");
    set_field(&mut video, "start", "00:00:02");
    set_field(&mut video, "end", "00:00:05");
    assert!(render_panel(&mut video, &theme, 648.0, 324.0));
    let _ = click_region(&mut video, PREVIEW_ID);
    let request = video.take_preview_request().expect("peticion de video");
    assert_eq!(request.kind, PreviewKind::Video);
    assert_eq!(
        request.initial,
        PreviewValues::TimeRange {
            start_ms: 2000,
            end_ms: 5000
        }
    );
    assert!(video.apply_preview_values(PreviewValues::TimeRange {
        start_ms: 1500,
        end_ms: 4250
    }));
    let form = video.form.as_ref().expect("formulario");
    assert_eq!(form.value("start"), Some("00:00:01.500"));
    assert_eq!(form.value("end"), Some("00:00:04.250"));

    let mut audio = panel("preview-audio");
    assert!(audio.select_tool("audio.trim"));
    set_field(&mut audio, "file", r"C:\audio\melodia.wav");
    assert!(render_panel(&mut audio, &theme, 648.0, 324.0));
    let _ = click_region(&mut audio, PREVIEW_ID);
    let request = audio.take_preview_request().expect("peticion de audio");
    assert_eq!(request.kind, PreviewKind::Audio);
    assert_eq!(
        request.initial,
        PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 0
        },
        "sin campos, el audio se abre igualmente editable (todo el archivo)"
    );
    assert!(audio.apply_preview_values(PreviewValues::TimeRange {
        start_ms: 0,
        end_ms: 3000
    }));
    assert_eq!(
        audio.form.as_ref().expect("formulario").value("end"),
        Some("00:00:03.000")
    );

    // Video sin rango en el formulario: la ventana recibe el rango completo y es editable.
    let mut vacio = panel("preview-video-vacio");
    assert!(vacio.select_tool("video.trim"));
    set_field(&mut vacio, "file", r"C:\videos\clip.mp4");
    assert!(render_panel(&mut vacio, &theme, 648.0, 324.0));
    let _ = click_region(&mut vacio, PREVIEW_ID);
    let request = vacio.take_preview_request().expect("peticion editable");
    assert_eq!(
        request.initial,
        PreviewValues::TimeRange {
            start_ms: 0,
            end_ms: 0
        }
    );
    // Solo start: el fin vacio (0) significa hasta el final del archivo.
    let mut solo_inicio = panel("preview-gif-inicio");
    assert!(solo_inicio.select_tool("video.to_gif"));
    set_field(&mut solo_inicio, "file", r"C:\videos\clip.mp4");
    set_field(&mut solo_inicio, "start", "00:00:02");
    assert!(render_panel(&mut solo_inicio, &theme, 648.0, 324.0));
    let _ = click_region(&mut solo_inicio, PREVIEW_ID);
    let request = solo_inicio.take_preview_request().expect("peticion gif");
    assert_eq!(
        request.initial,
        PreviewValues::TimeRange {
            start_ms: 2000,
            end_ms: 0
        }
    );
}

#[test]
fn vista_previa_de_recorte_de_imagen_abre_editable_sin_medidas() {
    // PNG 3x2 minimo: sin campos x/y/ancho/alto el recorte se abre sobre la imagen entera.
    const PNG_3X2: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x02, 0x08, 0x06, 0x00, 0x00, 0x00, 0x9D,
        0x74, 0x66, 0x1A, 0x00, 0x00, 0x00, 0x01, 0x73, 0x52, 0x47, 0x42, 0x00, 0xAE, 0xCE, 0x1C,
        0xE9, 0x00, 0x00, 0x00, 0x04, 0x67, 0x41, 0x4D, 0x41, 0x00, 0x00, 0xB1, 0x8F, 0x0B, 0xFC,
        0x61, 0x05, 0x00, 0x00, 0x00, 0x09, 0x70, 0x48, 0x59, 0x73, 0x00, 0x00, 0x0E, 0xC3, 0x00,
        0x00, 0x0E, 0xC3, 0x01, 0xC7, 0x6F, 0xA8, 0x64, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41,
        0x54, 0x18, 0x57, 0x63, 0x60, 0xC0, 0x05, 0x00, 0x00, 0x1A, 0x00, 0x01, 0x6C, 0xB7, 0x83,
        0x2F, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let dir = std::env::temp_dir().join(format!("dux-preview-img-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("muestra.png");
    std::fs::write(&path, PNG_3X2).unwrap();

    let mut imagen = panel("preview-image-sin-medidas");
    let theme = Theme::dark();
    assert!(imagen.select_tool("image.crop"));
    set_field(&mut imagen, "file", path.to_str().unwrap());
    assert!(render_panel(&mut imagen, &theme, 648.0, 324.0));
    assert!(region_for(&imagen, PREVIEW_ID).is_some());
    let _ = click_region(&mut imagen, PREVIEW_ID);
    let request = imagen.take_preview_request().expect("peticion editable");
    assert_eq!(request.kind, PreviewKind::Image);
    assert_eq!(
        request.initial,
        PreviewValues::ImageCrop {
            x: 0,
            y: 0,
            width: 3,
            height: 2
        },
        "sin medidas el recorte se abre sobre la imagen entera"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vista_previa_de_pdf_organiza_y_aplica_paginas() {
    let mut pdf = panel("preview-pdf");
    let theme = Theme::dark();
    assert!(pdf.select_tool("pdf.reorder_pages"));
    set_field(&mut pdf, "file", r"C:\ruta\que\no\existe.pdf");
    assert!(render_panel(&mut pdf, &theme, 648.0, 324.0));
    assert!(
        region_for(&pdf, PREVIEW_ID).is_none(),
        "sin un PDF legible no se ofrece vista previa"
    );
    // Formateo y parseo de paginas.
    assert_eq!(format_pages(&[0, 1, 2, 4]), "1-3, 5");
    assert_eq!(format_order(&[2, 0, 1]), "3, 1, 2");
    assert_eq!(parse_preview_pages("1-3, 5", 6), vec![0, 1, 2, 4]);
    assert_eq!(parse_preview_pages("5, 1, 5, 0, 9, x", 6), vec![4, 0]);
    // Aplicar paginas a extract_pages y reorder_pages.
    let mut extract = panel("preview-pdf-extract");
    assert!(extract.select_tool("pdf.extract_pages"));
    assert!(extract.apply_preview_values(PreviewValues::PdfPages {
        pages: vec![0, 2, 3]
    }));
    assert_eq!(
        extract.form.as_ref().expect("formulario").value("pages"),
        Some("1, 3-4")
    );
    let mut reorder = panel("preview-pdf-reorder");
    assert!(reorder.select_tool("pdf.reorder_pages"));
    assert!(reorder.apply_preview_values(PreviewValues::PdfPages {
        pages: vec![2, 0, 1]
    }));
    assert_eq!(
        reorder.form.as_ref().expect("formulario").value("order"),
        Some("3, 1, 2")
    );
}

// ---------------------------------------------------------------------------
// Ronda 16: barra de Vista previa, cache de paginas, acciones y hover
// ---------------------------------------------------------------------------

/// Descriptor sintetico para probar combinaciones que ninguna herramienta real tiene.
fn synthetic_descriptor(
    id: &'static str,
    fields: &'static [ToolField],
    run_mode: RunMode,
) -> ToolDescriptor {
    ToolDescriptor {
        id,
        name_key: "test.name",
        description_key: "test.description",
        categories: &[Category::Misc],
        fields,
        custom_view: false,
        run_mode,
    }
}

#[test]
fn vista_previa_aparece_junto_al_archivo_en_manual_instant_y_live() {
    let theme = Theme::dark();

    // Manual: sin archivo no hay boton; con archivo aparece en la barra bajo la cabecera
    // y no tapa el formulario (648x324, 460 estrecho y 680x398).
    let mut manual = panel("prev-manual");
    assert!(manual.select_tool("image.compress"));
    assert!(render_panel(&mut manual, &theme, 648.0, 324.0));
    assert!(region_for(&manual, PREVIEW_ID).is_none());
    set_field(&mut manual, "file", r"C:\fotos\paisaje.png");
    assert!(render_panel(&mut manual, &theme, 648.0, 324.0));
    let preview = region_for(&manual, PREVIEW_ID).expect("Vista previa en Manual");
    assert_eq!(preview.h, PREVIEW_BAR_BTN_H);
    assert!(
        preview.y + preview.h < manual.form_area.y,
        "la barra de vista previa queda sobre la tarjeta del formulario"
    );
    assert!(!rects_overlap(preview, manual.form_area));
    assert!(render_panel(&mut manual, &theme, 460.0, 342.0));
    let preview = region_for(&manual, PREVIEW_ID).expect("Vista previa estrecha");
    assert!(!rects_overlap(preview, manual.form_area));
    assert!(render_panel(&mut manual, &theme, 680.0, 398.0));
    assert!(region_for(&manual, PREVIEW_ID).is_some());

    // Instant: video.probe abre visor de video sin valores aplicables.
    let mut probe = panel("prev-probe");
    assert!(probe.select_tool("video.probe"));
    assert!(render_panel(&mut probe, &theme, 648.0, 324.0));
    assert!(region_for(&probe, PREVIEW_ID).is_none());
    set_field(&mut probe, "file", r"C:\videos\demo.mp4");
    assert!(render_panel(&mut probe, &theme, 648.0, 324.0));
    assert!(region_for(&probe, PREVIEW_ID).is_some());
    let _ = click_region(&mut probe, PREVIEW_ID);
    let request = probe
        .take_preview_request()
        .expect("peticion de video.probe");
    assert_eq!(request.kind, PreviewKind::Video);
    assert_eq!(request.path, PathBuf::from(r"C:\videos\demo.mp4"));
    assert_eq!(request.initial, PreviewValues::None);

    // Instant: image.exif_view abre visor de imagen sin valores aplicables.
    let mut exif = panel("prev-exif");
    assert!(exif.select_tool("image.exif_view"));
    assert!(render_panel(&mut exif, &theme, 648.0, 324.0));
    assert!(region_for(&exif, PREVIEW_ID).is_none());
    set_field(&mut exif, "file", r"C:\fotos\foto.jpg");
    assert!(render_panel(&mut exif, &theme, 648.0, 324.0));
    assert!(region_for(&exif, PREVIEW_ID).is_some());
    let _ = click_region(&mut exif, PREVIEW_ID);
    let request = exif.take_preview_request().expect("peticion de exif");
    assert_eq!(request.kind, PreviewKind::Image);
    assert_eq!(request.initial, PreviewValues::None);

    // Resto de lectores Instant con archivo: visor sin valores aplicables.
    for (id, path, kind) in [
        ("image.palette", r"C:\fotos\foto.png", PreviewKind::Image),
        ("image.pick_color", r"C:\fotos\foto.png", PreviewKind::Image),
        ("image.to_ascii", r"C:\fotos\foto.png", PreviewKind::Image),
        ("pdf.extract_text", r"C:\docs\doc.pdf", PreviewKind::Pdf),
        ("system.qr_read", r"C:\fotos\qr.png", PreviewKind::Image),
    ] {
        let mut reader = panel("prev-instant");
        assert!(reader.select_tool(id), "{id}");
        assert!(render_panel(&mut reader, &theme, 648.0, 324.0));
        assert!(
            region_for(&reader, PREVIEW_ID).is_none(),
            "{id} sin archivo"
        );
        set_field(&mut reader, "file", path);
        assert!(render_panel(&mut reader, &theme, 648.0, 324.0), "{id}");
        assert!(
            region_for(&reader, PREVIEW_ID).is_some(),
            "{id} con archivo ofrece Vista previa"
        );
        let _ = click_region(&mut reader, PREVIEW_ID);
        let request = reader
            .take_preview_request()
            .unwrap_or_else(|| panic!("{id} sin peticion"));
        assert_eq!(request.kind, kind, "{id}");
        assert_eq!(request.initial, PreviewValues::None, "{id}");
    }

    // Live con archivo (descriptor sintetico): la barra no depende del modo.
    let fields: &'static [ToolField] = Box::leak(Box::new([ToolField::new(
        "file",
        FieldKind::File(&[]),
        "test.field.file",
    )]));
    let mut live = panel("prev-live");
    live.descriptors.push(synthetic_descriptor(
        "test.live_file",
        fields,
        RunMode::Live,
    ));
    assert!(live.select_tool("test.live_file"));
    assert!(render_panel(&mut live, &theme, 648.0, 324.0));
    assert!(region_for(&live, PREVIEW_ID).is_none());
    set_field(&mut live, "file", r"C:\fotos\foto.png");
    assert!(render_panel(&mut live, &theme, 648.0, 324.0));
    assert!(region_for(&live, PREVIEW_ID).is_some());
    let _ = click_region(&mut live, PREVIEW_ID);
    let request = live.take_preview_request().expect("peticion live");
    assert_eq!(request.kind, PreviewKind::Image);
    assert_eq!(request.path, PathBuf::from(r"C:\fotos\foto.png"));
    assert_eq!(request.initial, PreviewValues::None);
}

#[test]
fn vista_previa_reconoce_pdf_y_el_primer_archivo_de_files() {
    let theme = Theme::dark();

    // image.pdf_extract (entrada PDF) abre visor PDF.
    let mut extractor = panel("prev-pdf-extract");
    assert!(extractor.select_tool("image.pdf_extract"));
    set_field(&mut extractor, "file", r"C:\docs\libro.pdf");
    assert!(render_panel(&mut extractor, &theme, 648.0, 324.0));
    assert!(region_for(&extractor, PREVIEW_ID).is_some());
    let _ = click_region(&mut extractor, PREVIEW_ID);
    let request = extractor
        .take_preview_request()
        .expect("peticion pdf_extract");
    assert_eq!(request.kind, PreviewKind::Pdf);
    assert_eq!(request.initial, PreviewValues::None);

    // pdf.rotate_pages: visor PDF sin valores aplicables (el giro no se aplica).
    let mut rotate = panel("prev-pdf-rotate");
    assert!(rotate.select_tool("pdf.rotate_pages"));
    set_field(&mut rotate, "file", r"C:\docs\libro.pdf");
    assert!(render_panel(&mut rotate, &theme, 648.0, 324.0));
    assert!(region_for(&rotate, PREVIEW_ID).is_some());
    let _ = click_region(&mut rotate, PREVIEW_ID);
    let request = rotate.take_preview_request().expect("peticion rotate");
    assert_eq!(request.kind, PreviewKind::Pdf);
    assert_eq!(request.initial, PreviewValues::None);

    // SVG y herramientas de documentos (DOCX/TXT/MD) no tienen visor.
    let mut svg = panel("prev-svg");
    assert!(svg.select_tool("image.svg_to_png"));
    set_field(&mut svg, "file", r"C:\graficos\logo.svg");
    assert!(render_panel(&mut svg, &theme, 648.0, 324.0));
    assert!(
        region_for(&svg, PREVIEW_ID).is_none(),
        "SVG no tiene vista previa"
    );
    for (id, path) in [
        ("doc.word_to_pdf", r"C:\docs\carta.docx"),
        ("doc.docx_to_txt", r"C:\docs\carta.docx"),
        ("doc.txt_to_pdf", r"C:\docs\notas.txt"),
        ("doc.markdown_to_pdf", r"C:\docs\notas.md"),
    ] {
        let mut doc = panel("prev-doc");
        assert!(doc.select_tool(id), "{id}");
        set_field(&mut doc, "file", path);
        assert!(render_panel(&mut doc, &theme, 648.0, 324.0), "{id}");
        assert!(
            region_for(&doc, PREVIEW_ID).is_none(),
            "{id} no tiene vista previa"
        );
    }

    // pdf.merge: abre la vista de unión con todas las rutas del campo `files`.
    let mut merge = panel("prev-pdf-merge");
    assert!(merge.select_tool("pdf.merge"));
    // Con un solo PDF no se ofrece la vista de unión.
    set_field(&mut merge, "files", r"C:\docs\uno.pdf");
    assert!(render_panel(&mut merge, &theme, 648.0, 324.0));
    assert!(
        region_for(&merge, PREVIEW_ID).is_none(),
        "pdf.merge necesita al menos dos PDF"
    );
    set_field(&mut merge, "files", "C:\\docs\\uno.pdf\nC:\\docs\\dos.pdf");
    assert!(render_panel(&mut merge, &theme, 648.0, 324.0));
    assert!(region_for(&merge, PREVIEW_ID).is_some());
    let _ = click_region(&mut merge, PREVIEW_ID);
    let request = merge.take_preview_request().expect("peticion merge");
    assert_eq!(request.kind, PreviewKind::PdfMerge);
    assert_eq!(request.path, PathBuf::from(r"C:\docs\uno.pdf"));
    assert_eq!(
        request.initial,
        PreviewValues::PdfMergeFiles {
            files: vec![
                r"C:\docs\uno.pdf".to_string(),
                r"C:\docs\dos.pdf".to_string()
            ]
        }
    );
    // Aplicar el orden nuevo reescribe el campo `files` del formulario.
    assert!(merge.apply_preview_values(PreviewValues::PdfMergeFiles {
        files: vec![
            r"C:\docs\dos.pdf".to_string(),
            r"C:\docs\uno.pdf".to_string(),
            r"C:\docs\tres.pdf".to_string(),
        ],
    }));
    assert_eq!(
        merge.form.as_ref().expect("formulario").value("files"),
        Some("C:\\docs\\dos.pdf\nC:\\docs\\uno.pdf\nC:\\docs\\tres.pdf")
    );
    // Un valor vacío no borra el campo.
    assert!(!merge.apply_preview_values(PreviewValues::PdfMergeFiles { files: Vec::new() }));
    assert_eq!(
        merge.form.as_ref().expect("formulario").value("files"),
        Some("C:\\docs\\dos.pdf\nC:\\docs\\uno.pdf\nC:\\docs\\tres.pdf")
    );

    let mut concat = panel("prev-video-concat");
    assert!(concat.select_tool("video.concat"));
    set_field(&mut concat, "files", "C:\\videos\\a.mp4\nC:\\videos\\b.mp4");
    assert!(render_panel(&mut concat, &theme, 648.0, 324.0));
    assert!(region_for(&concat, PREVIEW_ID).is_some());
    let _ = click_region(&mut concat, PREVIEW_ID);
    let request = concat.take_preview_request().expect("peticion concat");
    assert_eq!(request.kind, PreviewKind::Video);
    assert_eq!(request.path, PathBuf::from(r"C:\videos\a.mp4"));
    assert_eq!(request.initial, PreviewValues::None);

    // video.add_audio: el archivo sale del campo video y abre visor de video.
    let mut add_audio = panel("prev-add-audio");
    assert!(add_audio.select_tool("video.add_audio"));
    set_field(&mut add_audio, "video", r"C:\videos\clip.mp4");
    assert!(render_panel(&mut add_audio, &theme, 648.0, 324.0));
    assert!(region_for(&add_audio, PREVIEW_ID).is_some());
    let _ = click_region(&mut add_audio, PREVIEW_ID);
    let request = add_audio
        .take_preview_request()
        .expect("peticion add_audio");
    assert_eq!(request.kind, PreviewKind::Video);
    assert_eq!(request.path, PathBuf::from(r"C:\videos\clip.mp4"));
    assert_eq!(request.initial, PreviewValues::None);
}

#[test]
fn cache_de_paginas_pdf_no_repita_calculo_si_no_cambia_ruta_ni_fecha() {
    use std::cell::Cell;
    let mut cache = PageCountCache::default();
    let calls = Cell::new(0usize);
    let compute = |path: &Path| {
        calls.set(calls.get() + 1);
        (path == Path::new(r"C:\docs\a.pdf")).then_some(5)
    };

    // Primer calculo.
    assert_eq!(
        cache.page_count(Path::new(r"C:\docs\a.pdf"), Some(100), compute),
        Some(5)
    );
    assert_eq!(calls.get(), 1);
    // Misma ruta y misma fecha: se reutiliza la cache sin llamar al calculo.
    assert_eq!(
        cache.page_count(Path::new(r"C:\docs\a.pdf"), Some(100), |_| {
            panic!("no debe recalcularse con la misma ruta y fecha")
        }),
        Some(5)
    );
    assert_eq!(calls.get(), 1);
    // Cambia la fecha de modificacion: se recalcula.
    assert_eq!(
        cache.page_count(Path::new(r"C:\docs\a.pdf"), Some(200), compute),
        Some(5)
    );
    assert_eq!(calls.get(), 2);
    // Cambia la ruta: se recalcula (y el fallo tambien se cachea).
    assert_eq!(
        cache.page_count(Path::new(r"C:\docs\b.pdf"), Some(200), compute),
        None
    );
    assert_eq!(calls.get(), 3);
    assert_eq!(
        cache.page_count(Path::new(r"C:\docs\b.pdf"), Some(200), |_| {
            panic!("no debe recalcularse un fallo cacheado con la misma ruta y fecha")
        }),
        None
    );
    // Volver a la primera ruta: la cache era de la otra, se recalcula.
    assert_eq!(
        cache.page_count(Path::new(r"C:\docs\a.pdf"), Some(100), compute),
        Some(5)
    );
    assert_eq!(calls.get(), 4);
}

#[test]
fn acciones_del_resultado_abren_copian_conmutan_y_sin_guardar_como() {
    let theme = Theme::dark();

    // Un error no tiene acciones.
    let mut error = panel("actions-error");
    assert!(error.select_tool("dev.json.format"));
    error.set_result(Err("fallo controlado".into()));
    assert!(render_panel(&mut error, &theme, 648.0, 342.0));
    assert!(region_for(&error, OPEN_ID).is_none());
    assert!(region_for(&error, COPY_ID).is_none());
    assert!(region_for(&error, RAW_TOGGLE_ID).is_none());

    // Un archivo y vista: "Abrir" primario, "Copiar" fantasma y conmutador Vista | Texto.
    let mut one = panel("actions-one");
    assert!(one.select_tool("image.compress"));
    one.set_result(Ok(ToolOutput::mixed(
        Some("Ahorro: 62 %".into()),
        vec![PathBuf::from(r"C:\fotos\foto-comprimida.jpg")],
        None,
    )
    .with_view(sample_stats())));
    assert!(render_panel(&mut one, &theme, 648.0, 342.0));
    let open = region_for(&one, OPEN_ID).expect("boton Abrir");
    let copy = region_for(&one, COPY_ID).expect("boton Copiar");
    let toggle = region_for(&one, RAW_TOGGLE_ID).expect("conmutador Vista | Texto");
    assert!(
        one.regions.iter().all(|region| region.id != "tools.save"),
        "Guardar como ya no existe"
    );
    assert!(!rects_overlap(open, copy));
    assert!(!rects_overlap(copy, toggle));
    assert!(!rects_overlap(open, toggle));
    assert!(copy.h <= 26.0 && copy.w <= 90.0);
    assert_eq!(
        click_region(&mut one, OPEN_ID),
        Some(ToolsAction::Open(r"C:\fotos\foto-comprimida.jpg".into()))
    );
    assert_eq!(
        click_region(&mut one, COPY_ID),
        Some(ToolsAction::Copy("Ahorro: 62 %".into()))
    );
    // El conmutador alterna vista y texto.
    assert!(!one.show_raw);
    assert!(click_region(&mut one, RAW_TOGGLE_ID).is_none());
    assert!(one.show_raw);
    assert!(click_region(&mut one, RAW_TOGGLE_ID).is_none());
    assert!(!one.show_raw);

    // Con carpeta de salida: "Abrir carpeta" abre la carpeta.
    let mut folder = panel("actions-folder");
    assert!(folder.select_tool("files.change_extension"));
    folder.set_result(Ok(ToolOutput::mixed(
        Some("Listo".into()),
        vec![
            PathBuf::from(r"C:\salida\a.png"),
            PathBuf::from(r"C:\salida\b.png"),
        ],
        Some(PathBuf::from(r"C:\salida")),
    )));
    assert!(render_panel(&mut folder, &theme, 648.0, 342.0));
    assert!(region_for(&folder, OPEN_ID).is_some());
    assert_eq!(
        click_region(&mut folder, OPEN_ID),
        Some(ToolsAction::Open(r"C:\salida".into()))
    );

    // Varios archivos sin carpeta: abre la carpeta del primero.
    let mut several = panel("actions-several");
    assert!(several.select_tool("files.change_extension"));
    several.set_result(Ok(ToolOutput::mixed(
        None,
        vec![
            PathBuf::from(r"C:\salida\a.png"),
            PathBuf::from(r"C:\salida\b.png"),
        ],
        None,
    )));
    assert!(render_panel(&mut several, &theme, 648.0, 342.0));
    assert_eq!(
        click_region(&mut several, OPEN_ID),
        Some(ToolsAction::Open(r"C:\salida".into()))
    );

    // Destino primario (funcion pura).
    assert_eq!(primary_open_target(None, None), None);
    let folder_view = sample_files();
    assert_eq!(
        primary_open_target(None, Some(&folder_view)),
        Some((r"C:\salida".into(), true))
    );
    let solo = ToolOutput::files(vec![PathBuf::from(r"C:\x\unico.png")]);
    assert_eq!(
        primary_open_target(Some(&solo), None),
        Some((r"C:\x\unico.png".into(), false))
    );

    // Atenuacion: desactualizado o actualizando; nunca con el resultado al dia.
    assert!(!result_actions_dimmed(false, false));
    assert!(result_actions_dimmed(true, false));
    assert!(result_actions_dimmed(false, true));
    assert!(result_actions_dimmed(true, true));

    // Manual desactualizado tras editar: sigue habiendo Ejecutar (primaria) y las
    // acciones del resultado anterior quedan atenuadas.
    let mut stale = panel("actions-stale");
    assert!(stale.select_tool("image.compress"));
    set_field(&mut stale, "file", r"C:\fotos\foto.jpg");
    stale.set_result(Ok(ToolOutput::mixed(
        Some("Ahorro: 62 %".into()),
        vec![PathBuf::from(r"C:\fotos\foto-comprimida.jpg")],
        None,
    )
    .with_view(sample_stats())));
    assert!(render_panel(&mut stale, &theme, 648.0, 342.0));
    assert!(
        stale
            .result
            .as_ref()
            .is_some_and(|result| result.key == form_key(&stale))
    );
    set_field(&mut stale, "quality", "70");
    assert!(render_panel(&mut stale, &theme, 648.0, 342.0));
    assert!(region_for(&stale, EXECUTE_ID).is_some());
    assert!(region_for(&stale, OPEN_ID).is_some());
    assert!(region_for(&stale, COPY_ID).is_some());
    let stale_flag = stale
        .result
        .as_ref()
        .is_some_and(|result| result.key != form_key(&stale));
    assert!(stale_flag);
    assert!(result_actions_dimmed(stale_flag, false));
}

#[test]
fn estado_ejecutando_muestra_cancelar_y_atenua_el_resultado_anterior() {
    // Manual: al ejecutar se pinta el progreso y Cancelar; no hay acciones del resultado.
    let mut running = panel("running-actions");
    running.set_cancel_supported(true);
    assert!(running.select_tool("image.compress"));
    set_field(&mut running, "file", r"C:\fotos\foto.jpg");
    running.execute_selected();
    let _request = running.take_run_request().expect("peticion manual");
    assert!(render_panel(&mut running, &Theme::dark(), 648.0, 324.0));
    assert!(running.is_running_view());
    assert!(region_for(&running, CANCEL_ID).is_some());
    assert!(region_for(&running, OPEN_ID).is_none());
    assert!(region_for(&running, COPY_ID).is_none());

    // Instant: mientras se actualiza, el resultado anterior sigue visible y atenuado.
    let mut palette = panel("running-auto");
    assert!(palette.select_tool("image.palette"));
    set_field(&mut palette, "file", r"C:\fotos\foto.png");
    expire_auto_deadline(&mut palette);
    palette.tick();
    let first = palette.take_run_request().expect("primera paleta");
    assert!(palette.set_result_for(
        first.run_id,
        Ok(ToolOutput::mixed(
            Some("4 colores".into()),
            vec![PathBuf::from(r"C:\fotos\paleta.png")],
            None,
        ))
    ));
    set_field(&mut palette, "colors", "12");
    expire_auto_deadline(&mut palette);
    palette.tick();
    let _second = palette.take_run_request().expect("segunda paleta");
    assert!(palette.is_running_view());
    assert!(render_panel(&mut palette, &Theme::dark(), 648.0, 342.0));
    assert!(
        palette.is_result_view(),
        "el resultado anterior sigue visible mientras actualiza"
    );
    assert!(region_for(&palette, OPEN_ID).is_some());
    assert!(region_for(&palette, COPY_ID).is_some());
    // Actualizando => acciones del resultado anterior atenuadas.
    assert!(result_actions_dimmed(false, true));
}

#[test]
fn mouse_move_avisa_cuando_cambia_la_region_bajo_el_puntero() {
    let mut hover = panel("hover");
    assert!(hover.select_tool("image.compress"));
    assert!(render_panel(&mut hover, &Theme::dark(), 648.0, 324.0));
    let back = region_for(&hover, BACK_ID).expect("Volver");
    let favorite = region_for(&hover, FAV_ID).expect("estrella");

    // Primer movimiento sobre una region: cambia el hover (no habia puntero).
    assert!(hover.mouse_move(back.x + back.w / 2.0, back.y + back.h / 2.0));
    // Moverse dentro de la misma region no pide repintar.
    assert!(!hover.mouse_move(back.x + back.w / 2.0 + 2.0, back.y + back.h / 2.0));
    // Pasar a otra region si.
    assert!(hover.mouse_move(favorite.x + favorite.w / 2.0, favorite.y + favorite.h / 2.0));
    // Salir de toda region (margen superior izquierdo) cambia el hover.
    assert!(hover.mouse_move(1.0, 1.0));
    // Seguir fuera no.
    assert!(!hover.mouse_move(2.0, 1.0));
}

#[test]
#[ignore = "genera capturas de la ronda 16 en capturas-tools-r16/"]
fn tools_r16_demo_capturas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-tools-r16");
    fs::create_dir_all(&dir).expect("crear carpeta de capturas");

    let save = |name: &str, theme: &Theme, panel: &mut ToolsPanel, width: u32, height: u32| {
        let target = BitmapTarget::new(width, height).expect("bitmap panel");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        0.0,
                        theme.window,
                    )?;
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        22.0,
                        theme.surface_top,
                    )?;
                    panel.draw_embedded(painter, theme, (width as f32, height as f32))
                })
            })
            .expect("pintar panel");
        target
            .save_png(&dir.join(name))
            .expect("guardar captura r16");
    };

    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Catalogo con descripciones en dos lineas.
        let mut catalog = panel("cap-r16-catalog");
        save(
            &format!("00-catalogo-{suffix}.png"),
            &theme,
            &mut catalog,
            648,
            324,
        );

        // Manual con archivo: cabecera limpia (sin descripcion) y barra con Vista previa.
        let mut manual = panel("cap-r16-manual");
        manual.set_cancel_supported(true);
        assert!(manual.select_tool("image.compress"));
        set_field(&mut manual, "file", r"C:\fotos\foto.jpg");
        set_field(&mut manual, "quality", "85");
        save(
            &format!("01-manual-archivo-{suffix}.png"),
            &theme,
            &mut manual,
            648,
            324,
        );
        save(
            &format!("09-manual-archivo-680x398-{suffix}.png"),
            &theme,
            &mut manual,
            680,
            398,
        );

        // Manual con resultado: Abrir primario, Copiar fantasma, Vista | Texto.
        manual.execute_selected();
        let request = manual.take_run_request().expect("peticion manual");
        let output = ToolOutput::mixed(
            Some("Ahorro: 62 %\nOriginal: 2.4 MB\nFinal: 0.9 MB".into()),
            vec![PathBuf::from(r"C:\fotos\foto-comprimida.jpg")],
            None,
        )
        .with_view(sample_stats());
        assert!(manual.set_result_for(request.run_id, Ok(output)));
        save(
            &format!("02-manual-resultado-{suffix}.png"),
            &theme,
            &mut manual,
            648,
            324,
        );
        save(
            &format!("10-manual-resultado-680x398-{suffix}.png"),
            &theme,
            &mut manual,
            680,
            398,
        );

        // Manual desactualizado: acciones atenuadas y Ejecutar como unica primaria.
        set_field(&mut manual, "quality", "70");
        save(
            &format!("03-manual-desactualizado-{suffix}.png"),
            &theme,
            &mut manual,
            648,
            324,
        );

        // Manual ejecutando: progreso y Cancelar.
        let mut running = panel("cap-r16-running");
        running.set_cancel_supported(true);
        assert!(running.select_tool("image.compress"));
        set_field(&mut running, "file", r"C:\fotos\foto.jpg");
        set_field(&mut running, "quality", "85");
        running.execute_selected();
        let _request = running.take_run_request().expect("peticion en curso");
        running.set_progress(Some(0.42), Some("Comprimiendo imagen…".into()));
        save(
            &format!("04-manual-ejecutando-{suffix}.png"),
            &theme,
            &mut running,
            648,
            324,
        );

        // Instant video.probe con archivo y ficha: barra de Vista previa + resultado.
        let mut probe = panel("cap-r16-probe");
        assert!(probe.select_tool("video.probe"));
        set_field(&mut probe, "file", r"C:\videos\demo.mp4");
        // Resultado ya disponible: sin debounce pendiente (no es "Actualizando…").
        probe.auto_deadline = None;
        probe.pending_key = None;
        probe.set_result(Ok(ToolOutput::text(
            "Contenedor: MP4 (H.264 + AAC)\nResolución: 1920 × 1080\nDuración: 00:01:34.20",
        )
        .with_view(sample_key_values())));
        save(
            &format!("05-instant-video-probe-{suffix}.png"),
            &theme,
            &mut probe,
            648,
            324,
        );

        // Instant image.to_ascii con archivo y vista de codigo: barra + toggle.
        let mut ascii = panel("cap-r16-ascii");
        assert!(ascii.select_tool("image.to_ascii"));
        set_field(&mut ascii, "file", r"C:\fotos\paisaje.png");
        ascii.auto_deadline = None;
        ascii.pending_key = None;
        ascii.set_result(Ok(ToolOutput::text(
            "@@@@@@@@\n@@@##@@@\n@@#..@@@\n@@@##@@@\n@@@@@@@@",
        )
        .with_view(sample_code(6))));
        save(
            &format!("06-instant-image-to-ascii-{suffix}.png"),
            &theme,
            &mut ascii,
            648,
            324,
        );

        // Manual image.pdf_extract con PDF elegido: barra de Vista previa (visor PDF).
        let mut pdf = panel("cap-r16-pdf");
        assert!(pdf.select_tool("image.pdf_extract"));
        set_field(&mut pdf, "file", r"C:\docs\libro.pdf");
        save(
            &format!("07-manual-image-pdf-extract-{suffix}.png"),
            &theme,
            &mut pdf,
            648,
            324,
        );

        // Resultado con archivos y carpeta: Abrir carpeta + Copiar + enlaces en el cuerpo.
        let mut folder = panel("cap-r16-folder");
        assert!(folder.select_tool("files.change_extension"));
        set_field(&mut folder, "folder", r"C:\fotos");
        set_field(&mut folder, "from_ext", "png");
        set_field(&mut folder, "to_ext", "webp");
        folder.set_result(Ok(ToolOutput::mixed(
            Some("Cambiados 3 archivos".into()),
            vec![
                PathBuf::from(r"C:\fotos\banner.webp"),
                PathBuf::from(r"C:\fotos\hero.webp"),
            ],
            Some(PathBuf::from(r"C:\fotos")),
        )));
        save(
            &format!("08-manual-abrir-carpeta-{suffix}.png"),
            &theme,
            &mut folder,
            648,
            324,
        );
    }
}

#[test]
#[ignore = "genera capturas de la ronda 19 en capturas-tools-r19/"]
fn tools_r19_demo_capturas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-tools-r19");
    fs::create_dir_all(&dir).expect("crear carpeta de capturas");

    let save = |name: &str, theme: &Theme, panel: &mut ToolsPanel, width: u32, height: u32| {
        let target = BitmapTarget::new(width, height).expect("bitmap panel");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        0.0,
                        theme.window,
                    )?;
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        22.0,
                        theme.surface_top,
                    )?;
                    panel.draw_embedded(painter, theme, (width as f32, height as f32))
                })
            })
            .expect("pintar panel");
        target
            .save_png(&dir.join(name))
            .expect("guardar captura r19");
    };

    let speed_result = ToolOutput::text(
        "Bajada: 934.0 Mbps · Subida: 806.0 Mbps · Latencia: 3.8 ms\nServidor: Mi Fibra ISP (Piura, Peru)",
    )
    .with_view(ResultView::SpeedTest(SpeedTestView {
        download_mbps: 934.0,
        upload_mbps: 806.0,
        latency_ms: 3.8,
        server: Some("Mi Fibra ISP (Piura, Peru)".into()),
    }));

    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Test de velocidad antes de ejecutar: estado vacio discreto sin panel lateral.
        let mut before = panel("cap-r19-speed-before");
        assert!(before.select_tool("network.speed_test"));
        save(
            &format!("velocidad-antes-{suffix}.png"),
            &theme,
            &mut before,
            648,
            324,
        );

        // Ejecutando: progreso a ancho completo con la fase en curso y Cancelar.
        let mut running = panel("cap-r19-speed-running");
        running.set_cancel_supported(true);
        assert!(running.select_tool("network.speed_test"));
        running.execute_selected();
        let _request = running.take_run_request().expect("peticion en curso");
        running.set_progress(Some(0.62), Some("Descargando · 734.2 Mbps".into()));
        save(
            &format!("velocidad-ejecutando-{suffix}.png"),
            &theme,
            &mut running,
            648,
            324,
        );

        // Resultado: dos medidores lado a lado (Bajada y Subida) y KPIs compactos.
        let mut result = panel("cap-r19-speed-result");
        assert!(result.select_tool("network.speed_test"));
        result.set_result(Ok(speed_result.clone()));
        save(
            &format!("velocidad-resultado-{suffix}.png"),
            &theme,
            &mut result,
            648,
            324,
        );
        save(
            &format!("velocidad-resultado-680x398-{suffix}.png"),
            &theme,
            &mut result,
            680,
            398,
        );

        // Otra herramienta sin campos (selector de color) con resultado a ancho completo.
        let mut color = panel("cap-r19-color-result");
        assert!(color.select_tool("system.color_picker"));
        color.set_result(Ok(ToolOutput::text("#3B82F6").with_view(sample_color())));
        save(
            &format!("sin-campos-color-{suffix}.png"),
            &theme,
            &mut color,
            648,
            324,
        );
    }
}

// ---------------------------------------------------------------------------
// Ronda 20: presentacion de resultados (solapes, scroll, estados y capturas)
// ---------------------------------------------------------------------------

/// Comprueba que todas las regiones registradas quedan dentro del panel y que ninguna
/// se solapa con otra (acciones, filas de archivos, conmutador, cabecera...).
fn assert_regiones_validas(panel: &ToolsPanel, width: f32, height: f32, context: &str) {
    for region in &panel.regions {
        let rect = region.rect;
        assert!(
            rect.w >= 0.0 && rect.h >= 0.0,
            "{context}: region {} con tamano negativo: {rect:?}",
            region.id
        );
        assert!(
            rect.x >= -0.01
                && rect.y >= -0.01
                && rect.x + rect.w <= width + 0.01
                && rect.y + rect.h <= height + 0.01,
            "{context}: region {} fuera de {width}x{height}: {rect:?}",
            region.id
        );
    }
    for (index, first) in panel.regions.iter().enumerate() {
        for second in panel.regions.iter().skip(index + 1) {
            assert!(
                !rects_overlap(first.rect, second.rect),
                "{context}: regiones solapadas {} {:?} y {} {:?}",
                first.id,
                first.rect,
                second.id,
                second.rect
            );
        }
    }
}

#[test]
fn vistas_r20_se_pintan_sin_solapes_en_varios_tamanos_y_temas() {
    for (tool_id, name, view) in sample_views() {
        for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
            for (width, height) in [(648.0, 324.0), (900.0, 520.0), (380.0, 360.0)] {
                let mut panel = panel("views-r20");
                assert!(panel.select_tool(tool_id));
                panel.set_result(Ok(
                    ToolOutput::text("respaldo\nlinea 2\nlinea 3").with_view(view.clone())
                ));
                assert!(render_panel(&mut panel, &theme, width, height));
                assert!(panel.is_result_view(), "{name} {suffix}");
                assert!(
                    panel.result_max_scroll >= 0.0,
                    "{name} {suffix}: max scroll negativo"
                );
                assert!(
                    panel.result_scroll <= panel.result_max_scroll + 0.01,
                    "{name} {suffix}: scroll fuera de rango"
                );
                assert!(panel.result_page >= 0.0, "{name} {suffix}: pagina negativa");
                assert_regiones_validas(
                    &panel,
                    width,
                    height,
                    &format!("{name} {suffix} {width}x{height}"),
                );
            }
        }
    }
}

#[test]
fn scroll_de_las_vistas_r20_respeta_limites() {
    for (tool_id, name, view) in sample_views() {
        let mut panel = panel("scroll-r20");
        assert!(panel.select_tool(tool_id));
        panel.set_result(Ok(ToolOutput::text("respaldo").with_view(view.clone())));
        assert!(render_panel(&mut panel, &Theme::dark(), 648.0, 324.0));
        assert!(panel.result_page > 0.0, "{name}: pagina sin alto");
        if panel.result_max_scroll > 0.0 {
            assert!(panel.wheel(-120), "{name}: la rueda debe bajar");
            assert!(
                panel.result_scroll > 0.0 && panel.result_scroll <= panel.result_max_scroll + 0.01,
                "{name}: tras la rueda"
            );
            assert!(panel.wheel(120), "{name}: la rueda debe subir");
            assert!(panel.result_scroll <= 0.01, "{name}: vuelta arriba");
            assert!(panel.key(0x23, false, false), "{name}: Fin");
            assert!(
                (panel.result_scroll - panel.result_max_scroll).abs() < 0.02,
                "{name}: Fin al maximo"
            );
            assert!(panel.key(0x24, false, false), "{name}: Inicio");
            assert!(panel.result_scroll <= 0.01, "{name}: Inicio a cero");
        } else {
            assert!(!panel.wheel(-120), "{name}: sin scroll no debe moverse");
            assert!(!panel.key(0x23, false, false), "{name}: Fin sin scroll");
        }
        // La alternancia Vista | Texto sigue reiniciando el scroll en todas las vistas.
        if let Some(toggle) = region_for(&panel, RAW_TOGGLE_ID) {
            if panel.wheel(-120) {
                assert!(panel.result_scroll > 0.0, "{name}: rueda antes de alternar");
            }
            assert!(
                panel
                    .click(toggle.x + toggle.w / 2.0, toggle.y + toggle.h / 2.0)
                    .is_none(),
                "{name}"
            );
            assert!(panel.show_raw, "{name}: debe pasar a texto");
            assert_eq!(panel.result_scroll, 0.0, "{name}: alternar reinicia scroll");
            assert!(render_panel(&mut panel, &Theme::dark(), 648.0, 324.0));
            let toggle = region_for(&panel, RAW_TOGGLE_ID).expect("conmutador en texto");
            assert!(
                panel
                    .click(toggle.x + toggle.w / 2.0, toggle.y + toggle.h / 2.0)
                    .is_none(),
                "{name}"
            );
            assert!(!panel.show_raw, "{name}: debe volver a la vista");
            assert_eq!(panel.result_scroll, 0.0, "{name}: volver a vista");
            assert!(render_panel(&mut panel, &Theme::dark(), 648.0, 324.0));
            assert!(panel.is_result_view(), "{name}");
        }
    }
}

#[test]
fn vistas_vacias_muestran_estado_coherente_sin_panico() {
    let empty_views: Vec<(&str, ResultView)> = vec![
        ("stats", ResultView::Stats(StatsView::default())),
        (
            "bars",
            ResultView::Bars(BarsView {
                title: Some("Vacio".into()),
                rows: Vec::new(),
            }),
        ),
        ("keyvalues", ResultView::KeyValues(KeyValuesView::default())),
        (
            "table",
            ResultView::Table(TableView {
                columns: vec!["Archivo".into(), "Peso".into()],
                rows: Vec::new(),
                mono_columns: vec![1],
            }),
        ),
        (
            "code",
            ResultView::Code(CodeView {
                title: Some("vacio.json".into()),
                source: String::new(),
            }),
        ),
        (
            "diff",
            ResultView::Diff(DiffView {
                title: Some("vacio.txt".into()),
                unified: String::new(),
            }),
        ),
        ("files", ResultView::Files(FilesView::default())),
        (
            "palette",
            ResultView::Palette(PaletteView {
                title: Some("Paleta".into()),
                colors: Vec::new(),
            }),
        ),
    ];
    for (name, view) in empty_views {
        for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
            for (width, height) in [(648.0, 324.0), (900.0, 520.0), (380.0, 360.0)] {
                let mut panel = panel("empty-r20");
                assert!(panel.select_tool("dev.json.format"));
                panel.set_result(Ok(ToolOutput::text("respaldo").with_view(view.clone())));
                assert!(render_panel(&mut panel, &theme, width, height));
                assert_eq!(
                    panel.result_max_scroll, 0.0,
                    "{name} {suffix} {width}x{height}"
                );
                assert_regiones_validas(
                    &panel,
                    width,
                    height,
                    &format!("vacia {name} {suffix} {width}x{height}"),
                );
            }
        }
    }
}

#[test]
fn resultado_cancelado_es_neutro_y_sin_acciones() {
    for theme in [Theme::dark(), Theme::light()] {
        for tool_id in ["dev.json.format", "network.speed_test"] {
            let mut panel = panel("cancelado-r20");
            assert!(panel.select_tool(tool_id));
            panel.set_result(Err(i18n::t("tools.panel.cancelled")));
            let (width, height) = (648.0, 342.0);
            assert!(render_panel(&mut panel, &theme, width, height));
            assert!(region_for(&panel, OPEN_ID).is_none(), "{tool_id}");
            assert!(region_for(&panel, COPY_ID).is_none(), "{tool_id}");
            assert!(region_for(&panel, RAW_TOGGLE_ID).is_none(), "{tool_id}");
            assert_eq!(panel.result_max_scroll, 0.0, "{tool_id}");
            assert_regiones_validas(&panel, width, height, &format!("cancelado {tool_id}"));
        }
    }
}

#[test]
fn helpers_r20_de_tabla_archivos_y_paleta() {
    // Deteccion de columnas numericas y reparto del detalle de archivos.
    assert!(looks_numeric("120 KB"));
    assert!(looks_numeric("−30 %"));
    assert!(looks_numeric("1 248"));
    assert!(looks_numeric("00:01:34.20"));
    assert!(!looks_numeric("archivo_00.png"));
    assert!(!looks_numeric("MP4 (H.264)"));
    assert!(!looks_numeric(""));
    assert_eq!(split_file_detail("1,84 MB · PNG"), ("PNG", Some("1,84 MB")));
    assert_eq!(split_file_detail("solo texto"), ("solo texto", None));
    assert_eq!(split_file_detail(""), ("", None));
    let view = TableView {
        columns: vec!["Archivo".into(), "Peso".into(), "Nota".into()],
        rows: vec![
            vec!["a.png".into(), "120 KB".into(), "ok".into()],
            vec!["b.png".into(), "8 KB".into(), "".into()],
        ],
        mono_columns: vec![1],
    };
    assert!(!column_is_numeric(&view, 0));
    assert!(column_is_numeric(&view, 1));
    assert!(!column_is_numeric(&view, 2));
    // Columnas de paleta: ~98 DIP por muestra para no truncar hex + porcentaje.
    assert_eq!(palette_columns(600.0), 6);
    assert_eq!(palette_columns(520.0), 5);
    assert_eq!(palette_columns(420.0), 4);
    assert_eq!(palette_columns(352.0), 3);
    assert_eq!(palette_columns(200.0), 2);
    assert_eq!(palette_columns(f32::NAN), 2);
}

#[test]
#[ignore = "genera capturas de la ronda 20 en capturas-tools-r20/"]
fn tools_r20_demo_capturas() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-tools-r20");
    fs::create_dir_all(&dir).expect("crear carpeta de capturas");

    let save = |name: &str, theme: &Theme, panel: &mut ToolsPanel, width: u32, height: u32| {
        let target = BitmapTarget::new(width, height).expect("bitmap panel");
        let dwrite = dwrite_factory().expect("dwrite");
        target
            .draw(|rt| {
                dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        0.0,
                        theme.window,
                    )?;
                    painter.rounded_rect(
                        Rect::new(0.0, 0.0, width as f32, height as f32),
                        22.0,
                        theme.surface_top,
                    )?;
                    panel.draw_embedded(painter, theme, (width as f32, height as f32))
                })
            })
            .expect("pintar panel");
        target
            .save_png(&dir.join(name))
            .expect("guardar captura r20");
    };

    for (suffix, theme) in [("oscuro", Theme::dark()), ("claro", Theme::light())] {
        // Una captura por tipo de vista a 648x324 y a 900x520.
        for (tool_id, name, view) in sample_views() {
            let mut panel = panel("cap-r20-view");
            assert!(panel.select_tool(tool_id));
            let output = match name {
                "files" => ToolOutput::mixed(
                    Some("Cambiados 3 archivos".into()),
                    vec![
                        PathBuf::from(r"C:\salida\banner.png"),
                        PathBuf::from(r"C:\salida\hero@2x.webp"),
                        PathBuf::from(r"C:\salida\informe.pdf"),
                    ],
                    Some(PathBuf::from(r"C:\salida")),
                ),
                _ => ToolOutput::text("respaldo de texto\nsegunda linea\ntercera linea"),
            }
            .with_view(view.clone());
            panel.set_result(Ok(output));
            save(
                &format!("{name}-{suffix}.png"),
                &theme,
                &mut panel,
                648,
                324,
            );
            save(
                &format!("{name}-900x520-{suffix}.png"),
                &theme,
                &mut panel,
                900,
                520,
            );
        }

        // Resultado completo: herramienta con campos, archivo de salida, texto y vista.
        let mut complete = panel("cap-r20-complete");
        assert!(complete.select_tool("image.compress"));
        set_field(&mut complete, "file", r"C:\fotos\foto.jpg");
        set_field(&mut complete, "quality", "85");
        complete.execute_selected();
        let request = complete.take_run_request().expect("peticion manual");
        let output = ToolOutput::mixed(
            Some("Ahorro: 62 %\nOriginal: 2.4 MB\nFinal: 0.9 MB".into()),
            vec![PathBuf::from(r"C:\fotos\foto-comprimida.jpg")],
            Some(PathBuf::from(r"C:\fotos")),
        )
        .with_view(sample_stats());
        assert!(complete.set_result_for(request.run_id, Ok(output)));
        save(
            &format!("resultado-completo-{suffix}.png"),
            &theme,
            &mut complete,
            648,
            324,
        );
        save(
            &format!("resultado-completo-900x520-{suffix}.png"),
            &theme,
            &mut complete,
            900,
            520,
        );

        // Estados del contenedor: cancelado y vista vacia.
        let mut cancelled = panel("cap-r20-cancelled");
        assert!(cancelled.select_tool("network.speed_test"));
        cancelled.set_result(Err(i18n::t("tools.panel.cancelled")));
        save(
            &format!("cancelado-{suffix}.png"),
            &theme,
            &mut cancelled,
            648,
            324,
        );

        let mut empty = panel("cap-r20-empty");
        assert!(empty.select_tool("dev.json.format"));
        empty.set_result(Ok(ToolOutput::text("respaldo").with_view(
            ResultView::Table(TableView {
                columns: vec!["Archivo".into(), "Peso".into()],
                rows: Vec::new(),
                mono_columns: vec![1],
            }),
        )));
        save(&format!("vacio-{suffix}.png"), &theme, &mut empty, 648, 324);
    }
}
