use super::*;
use crate::SimpleContext;
use crate::temp_dir;

fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run(&input, &ctx)
}

fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn dividir_en_partes_y_reconstruir() {
    let dir = temp_dir("split");
    let source = dir.path().join("grande.bin");
    let data: Vec<u8> = (0..10_000u32).map(|value| (value % 251) as u8).collect();
    fs::write(&source, &data).unwrap();
    let output_folder = dir.path().join("partes");
    let tool = FileSplit;
    let input = ToolInput::new()
        .with("file", source.to_string_lossy())
        .with("part_size", "4")
        .with("unit", "kb")
        .with("output_folder", output_folder.to_string_lossy());
    let ctx = SimpleContext::new(dir.path());
    let output = tool.run(&input, &ctx).unwrap();
    let parts: Vec<String> = output
        .files
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        parts,
        vec![
            "grande.bin.part001",
            "grande.bin.part002",
            "grande.bin.part003"
        ]
    );
    assert_eq!(output.folder.as_deref(), Some(output_folder.as_path()));
    let sizes: Vec<u64> = output
        .files
        .iter()
        .map(|path| fs::metadata(path).unwrap().len())
        .collect();
    assert_eq!(sizes, vec![4096, 4096, 1808]);
    let joined: Vec<u8> = output
        .files
        .iter()
        .flat_map(|path| fs::read(path).unwrap())
        .collect();
    assert_eq!(joined, data);
    assert!(output.text.unwrap().contains("grande.bin.part001"));
    let view = output.view.clone().expect("vista de partes");
    let ResultView::Files(files_view) = view else {
        panic!("se esperaba una vista de archivos");
    };
    let part_names: Vec<&str> = files_view
        .items
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(
        part_names,
        vec![
            "grande.bin.part001",
            "grande.bin.part002",
            "grande.bin.part003"
        ]
    );
    let details: Vec<String> = files_view
        .items
        .iter()
        .map(|item| item.detail.clone())
        .collect();
    assert_eq!(
        details,
        vec![
            format!("{} · PART001", human_bytes(sizes[0])),
            format!("{} · PART002", human_bytes(sizes[1])),
            format!("{} · PART003", human_bytes(sizes[2])),
        ]
    );
    let folder_text = output_folder.to_string_lossy().into_owned();
    assert_eq!(files_view.folder.as_deref(), Some(folder_text.as_str()));
    let events = ctx.events();
    assert!(!events.is_empty());
    assert_eq!(events.last().unwrap().fraction, Some(1.0));

    // Errores: tamaño 0, archivo inexistente y unidad inválida.
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("file", source.to_string_lossy())
                .with("part_size", "0")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("file", dir.path().join("no-existe.bin").to_string_lossy())
                .with("part_size", "1")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("file", source.to_string_lossy())
                .with("part_size", "1")
                .with("unit", "gb")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn dividir_cancelado_no_deja_partes_y_vacio_falla() {
    let dir = temp_dir("split-cancel");
    let source = dir.path().join("datos.bin");
    fs::write(&source, vec![7u8; 3000]).unwrap();
    let tool = FileSplit;
    let input = ToolInput::new()
        .with("file", source.to_string_lossy())
        .with("part_size", "1")
        .with("unit", "kb")
        .with("output_folder", dir.path().to_string_lossy());
    let ctx = SimpleContext::new(dir.path());
    ctx.cancel_token().cancel();
    assert!(matches!(tool.run(&input, &ctx), Err(ToolError::Cancelled)));
    assert_eq!(file_names(dir.path()), vec!["datos.bin"]);

    let empty = dir.path().join("vacio.bin");
    fs::write(&empty, b"").unwrap();
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("file", empty.to_string_lossy())
                .with("part_size", "1")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn unir_por_lista_y_por_carpeta_ordenando_numeros() {
    let dir = temp_dir("join");
    let folder = dir.path().join("partes");
    fs::create_dir_all(&folder).unwrap();
    // Nombres con ceros a la izquierda y un archivo ajeno que se ignora.
    fs::write(folder.join("foto.jpg.part001"), b"uno-").unwrap();
    fs::write(folder.join("foto.jpg.part002"), b"dos-").unwrap();
    fs::write(folder.join("foto.jpg.part010"), b"diez").unwrap();
    fs::write(folder.join("notas.txt"), b"ajeno").unwrap();

    let tool = FileJoin;
    let output_folder = dir.path().join("salida");
    let output_file = output_folder.join("unido.jpg");
    let ctx = SimpleContext::new(dir.path());
    let result = tool
        .run(
            &ToolInput::new()
                .with("folder", folder.to_string_lossy())
                .with("output", output_file.to_string_lossy()),
            &ctx,
        )
        .unwrap();
    assert_eq!(fs::read(&output_file).unwrap(), b"uno-dos-diez");
    assert_eq!(result.files, vec![output_file.clone()]);
    assert!(result.text.as_deref().unwrap().contains("3"));
    let view = result.view.clone().expect("vista de unión");
    let ResultView::Files(files_view) = view else {
        panic!("se esperaba una vista de archivos");
    };
    assert_eq!(files_view.items.len(), 1);
    assert_eq!(files_view.items[0].name, "unido.jpg");
    assert_eq!(
        files_view.items[0].detail,
        format!(
            "{} · JPG",
            human_bytes(fs::metadata(&output_file).unwrap().len())
        )
    );
    let folder_text = output_folder.to_string_lossy().into_owned();
    assert_eq!(files_view.folder.as_deref(), Some(folder_text.as_str()));
    assert_eq!(ctx.events().last().unwrap().fraction, Some(1.0));

    // Lista explícita en el orden dado (un archivo por línea).
    let a = dir.path().join("a.bin");
    let b = dir.path().join("b.bin");
    fs::write(&a, b"AA").unwrap();
    fs::write(&b, b"BB").unwrap();
    let explicit = dir.path().join("explicito.bin");
    tool.run(
        &ToolInput::new()
            .with("files", format!("{}\n{}", b.display(), a.display()))
            .with("output", explicit.to_string_lossy()),
        &ctx,
    )
    .unwrap();
    assert_eq!(fs::read(&explicit).unwrap(), b"BBAA");

    // Errores: archivo inexistente, nada indicado, ambos a la vez y salida igual a entrada.
    let missing = dir.path().join("no-existe.bin");
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("files", missing.to_string_lossy())
                .with("output", dir.path().join("x.bin").to_string_lossy())
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new().with("output", dir.path().join("x.bin").to_string_lossy())
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("files", a.to_string_lossy())
                .with("folder", folder.to_string_lossy())
                .with("output", dir.path().join("x.bin").to_string_lossy())
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("files", a.to_string_lossy())
                .with("output", a.to_string_lossy())
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn unir_cancelado_limpia_la_salida() {
    let dir = temp_dir("join-cancel");
    let a = dir.path().join("a.bin");
    fs::write(&a, vec![1u8; 4096]).unwrap();
    let output = dir.path().join("salida.bin");
    let tool = FileJoin;
    let ctx = SimpleContext::new(dir.path());
    ctx.cancel_token().cancel();
    let result = tool.run(
        &ToolInput::new()
            .with("files", a.to_string_lossy())
            .with("output", output.to_string_lossy()),
        &ctx,
    );
    assert!(matches!(result, Err(ToolError::Cancelled)));
    assert!(!output.exists());
}

#[test]
fn renombrador_masivo_con_patron_y_extension() {
    let dir = temp_dir("bulk-rename");
    for name in ["c.txt", "a.txt", "b.txt"] {
        fs::write(dir.path().join(name), name).unwrap();
    }
    let tool = BulkRename;
    let output = run(
        &tool,
        ToolInput::new()
            .with("folder", dir.path().to_string_lossy())
            .with("pattern", "foto_{n}")
            .with("start", "2"),
    )
    .unwrap();
    assert_eq!(
        file_names(dir.path()),
        vec!["foto_2.txt", "foto_3.txt", "foto_4.txt"]
    );
    let text = output.text.as_deref().unwrap();
    assert!(text.contains("a.txt -> foto_2.txt"));
    assert!(text.contains("b.txt -> foto_3.txt"));
    assert!(text.contains("c.txt -> foto_4.txt"));
    assert_eq!(output.files.len(), 3);
    let view = output.view.clone().expect("vista del renombrado");
    let ResultView::Table(table) = view else {
        panic!("se esperaba una tabla");
    };
    assert_eq!(
        table.columns,
        vec![
            dux_core::i18n::t("tools.files.bulk_rename.out.old"),
            dux_core::i18n::t("tools.files.bulk_rename.out.new"),
        ]
    );
    assert_eq!(
        table.rows,
        vec![
            vec!["a.txt".to_string(), "foto_2.txt".to_string()],
            vec!["b.txt".to_string(), "foto_3.txt".to_string()],
            vec!["c.txt".to_string(), "foto_4.txt".to_string()],
        ]
    );
    assert_eq!(table.mono_columns, vec![0, 1]);

    // Patrón con {name} y extensión destino.
    let renames = dir.path().join("renames");
    fs::create_dir_all(&renames).unwrap();
    for name in ["uno.txt", "dos.txt"] {
        fs::write(renames.join(name), name).unwrap();
    }
    run(
        &tool,
        ToolInput::new()
            .with("folder", renames.to_string_lossy())
            .with("pattern", "doc_{name}")
            .with("extension", ".md"),
    )
    .unwrap();
    assert_eq!(file_names(&renames), vec!["doc_dos.md", "doc_uno.md"]);

    // Mismo nombre generado para todos: conflicto y no se toca nada.
    let conflict = dir.path().join("conflict");
    fs::create_dir_all(&conflict).unwrap();
    fs::write(conflict.join("x.txt"), "x").unwrap();
    fs::write(conflict.join("y.txt"), "y").unwrap();
    let error = run(
        &tool,
        ToolInput::new()
            .with("folder", conflict.to_string_lossy())
            .with("pattern", "igual"),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(_)));
    assert_eq!(file_names(&conflict), vec!["x.txt", "y.txt"]);

    // Colisión con una carpeta existente: aborta antes de renombrar.
    let blocked = dir.path().join("blocked");
    fs::create_dir_all(blocked.join("foto_1.txt")).unwrap();
    fs::write(blocked.join("a.txt"), "a").unwrap();
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("folder", blocked.to_string_lossy())
                .with("pattern", "foto_{n}"),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert_eq!(file_names(&blocked), vec!["a.txt", "foto_1.txt"]);

    // Patrón inválido y carpeta inexistente.
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("folder", conflict.to_string_lossy())
                .with("pattern", "foto_{x}"),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("folder", dir.path().join("no-existe").to_string_lossy())
                .with("pattern", "foto_{n}"),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn renombrado_sin_cambios_no_tiene_vista() {
    let dir = temp_dir("bulk-no-changes");
    fs::write(dir.path().join("foto_1.txt"), "x").unwrap();
    let output = run(
        &BulkRename,
        ToolInput::new()
            .with("folder", dir.path().to_string_lossy())
            .with("pattern", "foto_{n}"),
    )
    .unwrap();
    let expected = dux_core::i18n::t("tools.files.bulk_rename.out.no_changes");
    assert_eq!(output.text.as_deref(), Some(expected.as_str()));
    assert!(output.view.is_none());
}

#[test]
fn cambiar_extensiones_en_masa() {
    let dir = temp_dir("change-ext");
    for name in ["a.jpg", "b.JPG", "c.png", "d.txt"] {
        fs::write(dir.path().join(name), name).unwrap();
    }
    let tool = ChangeExtension;
    let output = run(
        &tool,
        ToolInput::new()
            .with("folder", dir.path().to_string_lossy())
            .with("from_ext", ".jpg")
            .with("to_ext", "jpeg"),
    )
    .unwrap();
    assert_eq!(
        file_names(dir.path()),
        vec!["a.jpeg", "b.jpeg", "c.png", "d.txt"]
    );
    let view = output.view.clone().expect("vista del cambio de extensión");
    let ResultView::Table(table) = view else {
        panic!("se esperaba una tabla");
    };
    assert_eq!(
        table.columns,
        vec![
            dux_core::i18n::t("tools.files.bulk_rename.out.old"),
            dux_core::i18n::t("tools.files.bulk_rename.out.new"),
        ]
    );
    assert_eq!(
        table.rows,
        vec![
            vec!["a.jpg".to_string(), "a.jpeg".to_string()],
            vec!["b.JPG".to_string(), "b.jpeg".to_string()],
        ]
    );
    assert_eq!(table.mono_columns, vec![0, 1]);
    let text = output.text.unwrap();
    assert!(text.starts_with(&format!(
        "{}: 2",
        dux_core::i18n::translate("es", "tools.files.change_extension.out.renamed")
    )));

    // Quitar extensión dejando el destino vacío.
    let strip = dir.path().join("strip");
    fs::create_dir_all(&strip).unwrap();
    fs::write(strip.join("nota.txt"), "n").unwrap();
    fs::write(strip.join("otra.txt"), "o").unwrap();
    run(
        &tool,
        ToolInput::new()
            .with("folder", strip.to_string_lossy())
            .with("from_ext", "txt"),
    )
    .unwrap();
    assert_eq!(file_names(&strip), vec!["nota", "otra"]);

    // Destino ya existente: aborta sin tocar nada.
    let blocked = dir.path().join("blocked");
    fs::create_dir_all(&blocked).unwrap();
    fs::write(blocked.join("foto.jpg"), "j").unwrap();
    fs::write(blocked.join("foto.png"), "p").unwrap();
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("folder", blocked.to_string_lossy())
                .with("from_ext", "jpg")
                .with("to_ext", "png"),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert_eq!(file_names(&blocked), vec!["foto.jpg", "foto.png"]);

    // Sin coincidencias: cuenta 0; extensión de origen vacía: error.
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    fs::write(empty.join("a.txt"), "a").unwrap();
    let none = run(
        &tool,
        ToolInput::new()
            .with("folder", empty.to_string_lossy())
            .with("from_ext", "jpg")
            .with("to_ext", "png"),
    )
    .unwrap();
    assert!(none.text.unwrap().ends_with(": 0"));
    assert!(none.view.is_none());
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("folder", empty.to_string_lossy())
                .with("from_ext", "  "),
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("folder", empty.to_string_lossy())
                .with("from_ext", "txt")
                .with("to_ext", "p/g"),
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn presentacion_de_archivos_cumple_copy_y_claves() {
    use std::collections::BTreeSet;

    let documented = crate::locale_keys();
    let tools = tools();
    assert_eq!(tools.len(), 4, "herramientas de archivos registradas");
    let mut ids = BTreeSet::new();
    for tool in &tools {
        let descriptor = tool.descriptor();
        assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
        assert_eq!(descriptor.categories, &[Category::Files]);
        assert!(!descriptor.custom_view);
        assert_eq!(descriptor.run_mode, RunMode::Manual);
        assert_eq!(
            descriptor.name_key,
            format!("tools.{}.title", descriptor.id)
        );
        assert_eq!(
            descriptor.description_key,
            format!("tools.{}.description", descriptor.id)
        );
        for language in ["es", "en"] {
            let title = dux_core::i18n::translate(language, descriptor.name_key);
            assert!(
                title.chars().count() <= 40,
                "título largo en {}: {title}",
                descriptor.id
            );
            let description = dux_core::i18n::translate(language, descriptor.description_key);
            assert!(
                description.chars().count() <= 55,
                "descripción larga en {}: {description}",
                descriptor.id
            );
        }
        let mut field_keys = BTreeSet::new();
        for field in descriptor.fields {
            assert!(
                field_keys.insert(field.key),
                "campo repetido en {}",
                descriptor.id
            );
            assert_eq!(
                field.label_key,
                format!("tools.{}.field.{}", descriptor.id, field.key)
            );
            assert!(
                documented.contains(field.label_key),
                "etiqueta sin traducir en {}: {}",
                descriptor.id,
                field.label_key
            );
            for language in ["es", "en"] {
                let label = dux_core::i18n::translate(language, field.label_key);
                assert!(
                    label.chars().count() <= 22,
                    "etiqueta larga en {}.{}: {label}",
                    descriptor.id,
                    field.key
                );
            }
            if let Some(hint) = field.hint_key {
                assert!(
                    crate::field_aux_key_matches(hint, descriptor.id, field.key, "hint"),
                    "hint fuera de nomenclatura en {}: {hint}",
                    descriptor.id
                );
                assert!(
                    documented.contains(hint),
                    "hint sin traducir en {}: {hint}",
                    descriptor.id
                );
            }
            if let Some(placeholder) = field.placeholder_key {
                assert!(
                    crate::field_aux_key_matches(
                        placeholder,
                        descriptor.id,
                        field.key,
                        "placeholder"
                    ),
                    "placeholder fuera de nomenclatura en {}: {placeholder}",
                    descriptor.id
                );
                assert!(
                    documented.contains(placeholder),
                    "placeholder sin traducir en {}: {placeholder}",
                    descriptor.id
                );
            }
            if let FieldKind::Choice(choices) = field.kind {
                assert!(!choices.is_empty(), "opciones vacías en {}", descriptor.id);
                for choice in choices {
                    assert_eq!(
                        choice.label_key,
                        format!("tools.{}.opt.{}", descriptor.id, choice.value)
                    );
                    assert!(
                        documented.contains(choice.label_key),
                        "opción sin traducir en {}: {}",
                        descriptor.id,
                        choice.label_key
                    );
                    for language in ["es", "en"] {
                        let label = dux_core::i18n::translate(language, choice.label_key);
                        assert!(
                            label.chars().count() <= 22,
                            "opción larga en {}: {label}",
                            descriptor.id
                        );
                    }
                }
                if let Some(default) = field.default {
                    assert!(
                        choices.iter().any(|choice| choice.value == default),
                        "valor por defecto inválido en {}.{}",
                        descriptor.id,
                        field.key
                    );
                }
            }
        }
    }
    assert_eq!(ids.len(), 4);
}

#[test]
fn formularios_de_archivos_mantienen_campos_y_requisitos() {
    let list = tools();
    let descriptor = |id: &str| {
        list.iter()
            .find(|tool| tool.descriptor().id == id)
            .map(|tool| tool.descriptor())
            .unwrap_or_else(|| panic!("falta {id}"))
    };

    let split = descriptor("files.split");
    let keys: Vec<&str> = split.fields.iter().map(|field| field.key).collect();
    assert_eq!(keys, vec!["file", "part_size", "unit", "output_folder"]);
    assert!(split.fields[0].required);
    assert!(split.fields[1].required);
    assert!(
        split.fields[1].default.is_none(),
        "part_size no lleva valor inicial para no habilitar Ejecutar antes de tiempo"
    );
    assert_eq!(split.fields[2].default, Some("mb"));
    assert!(!split.fields[3].required);

    let join = descriptor("files.join");
    let keys: Vec<&str> = join.fields.iter().map(|field| field.key).collect();
    assert_eq!(keys, vec!["files", "folder", "output"]);
    assert!(!join.fields[0].required);
    assert!(!join.fields[1].required);
    assert!(join.fields[2].required);

    let rename = descriptor("files.bulk_rename");
    let keys: Vec<&str> = rename.fields.iter().map(|field| field.key).collect();
    assert_eq!(keys, vec!["folder", "pattern", "start", "extension"]);
    assert!(rename.fields[0].required);
    assert!(rename.fields[1].required);
    assert_eq!(rename.fields[2].default, Some("1"));
    assert!(!rename.fields[3].required);

    let change = descriptor("files.change_extension");
    let keys: Vec<&str> = change.fields.iter().map(|field| field.key).collect();
    assert_eq!(keys, vec!["folder", "from_ext", "to_ext"]);
    assert!(change.fields[0].required);
    assert!(change.fields[1].required);
    assert!(!change.fields[2].required);
}
