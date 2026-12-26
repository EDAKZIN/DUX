use super::*;
use crate::SimpleContext;
use dux_core::i18n::translate;

fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run(&input, &ctx)
}

fn text_of(tool: &dyn Tool, input: ToolInput) -> String {
    run(tool, input).unwrap().text.unwrap()
}

fn es(key: &str) -> String {
    translate("es", key)
}

#[test]
fn contador_de_palabras() {
    let out = text_of(
        &WordCount,
        ToolInput::new().with("text", "Hola mundo, esto es DUX"),
    );
    assert_eq!(out, format!("{}: 5", es("tools.text.word_count.out.words")));
    let out = text_of(
        &WordCount,
        ToolInput::new().with("text", "  uno \n dos\t tres  "),
    );
    assert_eq!(out, format!("{}: 3", es("tools.text.word_count.out.words")));
    let out = text_of(&WordCount, ToolInput::new());
    assert_eq!(out, format!("{}: 0", es("tools.text.word_count.out.words")));
}

#[test]
fn contador_de_caracteres_con_y_sin_espacios() {
    let out = text_of(&CharCount, ToolInput::new().with("text", "a b\nc"));
    assert_eq!(
        out,
        format!(
            "{}: 5\n{}: 3",
            es("tools.text.char_count.out.with_spaces"),
            es("tools.text.char_count.out.without_spaces")
        )
    );
    let out = text_of(&CharCount, ToolInput::new().with("text", "áé"));
    assert_eq!(
        out,
        format!(
            "{}: 2\n{}: 2",
            es("tools.text.char_count.out.with_spaces"),
            es("tools.text.char_count.out.without_spaces")
        )
    );
    let out = text_of(&CharCount, ToolInput::new());
    assert_eq!(
        out,
        format!(
            "{}: 0\n{}: 0",
            es("tools.text.char_count.out.with_spaces"),
            es("tools.text.char_count.out.without_spaces")
        )
    );
}

#[test]
fn contador_de_lineas_y_parrafos() {
    let lines = text_of(
        &LineCount,
        ToolInput::new().with("text", "uno\r\ndos\ntres\n"),
    );
    assert_eq!(
        lines,
        format!("{}: 3", es("tools.text.line_count.out.lines"))
    );
    let empty = text_of(&LineCount, ToolInput::new());
    assert_eq!(
        empty,
        format!("{}: 0", es("tools.text.line_count.out.lines"))
    );

    let paragraphs = text_of(
        &ParagraphCount,
        ToolInput::new().with("text", "p1\np2\n\np3\n   \n\np4\n"),
    );
    assert_eq!(
        paragraphs,
        format!("{}: 3", es("tools.text.paragraph_count.out.paragraphs"))
    );
    let empty = text_of(&ParagraphCount, ToolInput::new().with("text", "  \n\n "));
    assert_eq!(
        empty,
        format!("{}: 0", es("tools.text.paragraph_count.out.paragraphs"))
    );
}

#[test]
fn mayusculas_y_minusculas() {
    let upper = text_of(&Uppercase, ToolInput::new().with("text", "Hola ñandú 123"));
    assert_eq!(upper, "HOLA ÑANDÚ 123");
    let lower = text_of(&Lowercase, ToolInput::new().with("text", "HOLA Ñandú 123"));
    assert_eq!(lower, "hola ñandú 123");
    assert!(matches!(
        run(&Uppercase, ToolInput::new().with("text", "   ")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Lowercase, ToolInput::new()),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn transformaciones_exportan_vista_de_codigo() {
    let out = run(&Uppercase, ToolInput::new().with("text", "Hola ñandú 123")).unwrap();
    assert_eq!(out.text.as_deref(), Some("HOLA ÑANDÚ 123"));
    assert_eq!(
        out.view,
        Some(ResultView::Code(CodeView {
            title: None,
            source: "HOLA ÑANDÚ 123".to_string(),
        }))
    );

    let out = run(&Lowercase, ToolInput::new().with("text", "HOLA Ñandú 123")).unwrap();
    assert_eq!(out.text.as_deref(), Some("hola ñandú 123"));
    assert_eq!(
        out.view,
        Some(ResultView::Code(CodeView {
            title: None,
            source: "hola ñandú 123".to_string(),
        }))
    );

    let out = run(
        &FindReplace,
        ToolInput::new()
            .with("text", "El gato y GATO2 y gato")
            .with("find", "gato")
            .with("replace", "perro"),
    )
    .unwrap();
    let replacements = format!("{}: 3", es("tools.text.find_replace.out.replacements"));
    assert_eq!(
        out.text.as_deref(),
        Some(format!("El perro y perro2 y perro\n\n{replacements}").as_str())
    );
    assert_eq!(
        out.view,
        Some(ResultView::Code(CodeView {
            title: Some(replacements),
            source: "El perro y perro2 y perro".to_string(),
        }))
    );

    let out = run(&LoremIpsum, ToolInput::new().with("paragraphs", "2")).unwrap();
    let lorem = out.text.clone().unwrap();
    assert_eq!(lorem.split("\n\n").count(), 2);
    assert_eq!(
        out.view,
        Some(ResultView::Code(CodeView {
            title: None,
            source: lorem,
        }))
    );
}

#[test]
fn buscar_y_reemplazar_con_opciones() {
    let tool = FindReplace;
    let out = text_of(
        &tool,
        ToolInput::new()
            .with("text", "El gato y GATO2 y gato")
            .with("find", "gato")
            .with("replace", "perro"),
    );
    let expected = format!(
        "El perro y perro2 y perro\n\n{}: 3",
        es("tools.text.find_replace.out.replacements")
    );
    assert_eq!(out, expected);

    let out = text_of(
        &tool,
        ToolInput::new()
            .with("text", "El gato y GATO2 y gato")
            .with("find", "gato")
            .with("replace", "perro")
            .with("case_sensitive", "true")
            .with("whole_word", "true"),
    );
    let expected = format!(
        "El perro y GATO2 y perro\n\n{}: 2",
        es("tools.text.find_replace.out.replacements")
    );
    assert_eq!(out, expected);

    let out = text_of(
        &tool,
        ToolInput::new()
            .with("text", "a-b-a")
            .with("find", "a")
            .with("replace", ""),
    );
    assert_eq!(
        out,
        format!(
            "-b-\n\n{}: 2",
            es("tools.text.find_replace.out.replacements")
        )
    );

    // Unicode con caja distinta y reemplazo vacío.
    let out = text_of(
        &tool,
        ToolInput::new()
            .with("text", "CAÑA caña")
            .with("find", "caña")
            .with("replace", "x"),
    );
    assert_eq!(
        out,
        format!(
            "x x\n\n{}: 2",
            es("tools.text.find_replace.out.replacements")
        )
    );

    assert!(matches!(
        run(
            &tool,
            ToolInput::new().with("text", "hola").with("find", "")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("text", "  ").with("find", "a")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn comparador_de_textos() {
    let tool = Diff;
    let same = text_of(
        &tool,
        ToolInput::new()
            .with("left", "uno\ndos")
            .with("right", "uno\ndos\n"),
    );
    assert_eq!(same, es("tools.text.diff.out.no_diff"));

    let changed = text_of(
        &tool,
        ToolInput::new()
            .with("left", "uno\ndos\ntres")
            .with("right", "uno\nDOS\ntres\ncuatro"),
    );
    assert_eq!(changed, "= uno\n- dos\n+ DOS\n= tres\n+ cuatro");

    let added = text_of(
        &tool,
        ToolInput::new().with("left", "").with("right", "nueva"),
    );
    assert_eq!(added, "+ nueva");
    assert!(matches!(
        run(&tool, ToolInput::new().with("left", "  ").with("right", "")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn diff_por_lineas_inserciones_borrados_y_vacios() {
    assert_eq!(diff_lines(&[], &["x", "y"]), "+ x\n+ y");
    assert_eq!(diff_lines(&["x", "y"], &[]), "- x\n- y");
    assert_eq!(diff_lines(&["igual"], &["igual"]), "= igual");

    let reemplazo = diff_lines(&["a", "b", "c"], &["a", "x", "c"]);
    assert_eq!(reemplazo, "= a\n- b\n+ x\n= c");

    let insercion = text_of(
        &Diff,
        ToolInput::new()
            .with("left", "uno\ndos")
            .with("right", "cero\nuno\ndos\ntres\n"),
    );
    assert_eq!(insercion, "+ cero\n= uno\n= dos\n+ tres");

    // Lineas CRLF y sin salto final: se comparan por lineas logicas.
    let crlf = text_of(
        &Diff,
        ToolInput::new()
            .with("left", "uno\r\ndos\r\n")
            .with("right", "uno\ndos"),
    );
    assert_eq!(crlf, es("tools.text.diff.out.no_diff"));
    let reordenado = diff_lines(&["b", "a"], &["a", "b"]);
    assert!(reordenado.contains("= a") || reordenado.contains("= b"));
    assert!(reordenado.contains("- ") && reordenado.contains("+ "));
}

#[test]
fn contadores_y_diff_exportan_vista_tipada() {
    let out = run(
        &WordCount,
        ToolInput::new().with("text", "Hola mundo, esto es DUX"),
    )
    .unwrap();
    assert_eq!(
        out.view,
        Some(ResultView::Stats(StatsView {
            items: vec![StatItem::new(es("tools.text.word_count.out.words"), "5").hero()],
        }))
    );

    let out = run(&CharCount, ToolInput::new().with("text", "a b\nc")).unwrap();
    assert_eq!(
        out.view,
        Some(ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(es("tools.text.char_count.out.with_spaces"), "5").hero(),
                StatItem::new(es("tools.text.char_count.out.without_spaces"), "3"),
            ],
        }))
    );
    let out = run(&CharCount, ToolInput::new()).unwrap();
    assert_eq!(
        out.view,
        Some(ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(es("tools.text.char_count.out.with_spaces"), "0").hero(),
                StatItem::new(es("tools.text.char_count.out.without_spaces"), "0"),
            ],
        }))
    );

    let out = run(
        &LineCount,
        ToolInput::new().with("text", "uno\r\ndos\ntres\n"),
    )
    .unwrap();
    assert_eq!(
        out.view,
        Some(ResultView::Stats(StatsView {
            items: vec![StatItem::new(es("tools.text.line_count.out.lines"), "3").hero()],
        }))
    );

    let out = run(
        &ParagraphCount,
        ToolInput::new().with("text", "p1\np2\n\np3\n   \n\np4\n"),
    )
    .unwrap();
    assert_eq!(
        out.view,
        Some(ResultView::Stats(StatsView {
            items: vec![StatItem::new(es("tools.text.paragraph_count.out.paragraphs"), "3").hero()],
        }))
    );

    let out = run(
        &Diff,
        ToolInput::new()
            .with("left", "uno\ndos\ntres")
            .with("right", "uno\nDOS\ntres\ncuatro"),
    )
    .unwrap();
    let rendered = "= uno\n- dos\n+ DOS\n= tres\n+ cuatro";
    assert_eq!(out.text.as_deref(), Some(rendered));
    assert_eq!(
        out.view,
        Some(ResultView::Diff(DiffView {
            title: None,
            unified: rendered.to_string(),
        }))
    );
    // Sin diferencias se conserva el aviso en texto y no hay vista de diff.
    let same = run(
        &Diff,
        ToolInput::new().with("left", "uno").with("right", "uno"),
    )
    .unwrap();
    assert_eq!(
        same.text.as_deref(),
        Some(es("tools.text.diff.out.no_diff").as_str())
    );
    assert_eq!(same.view, None);
}

#[test]
fn lorem_ipsum_parrafos_y_frases() {
    let tool = LoremIpsum;
    let out = text_of(&tool, ToolInput::new().with("paragraphs", "4"));
    let paragraphs: Vec<&str> = out.split("\n\n").collect();
    assert_eq!(paragraphs.len(), 4);
    assert!(paragraphs[0].starts_with("Lorem ipsum dolor sit amet"));
    for paragraph in &paragraphs {
        let sentences = paragraph.matches('.').count();
        assert!(
            (2..=4).contains(&sentences),
            "frases: {sentences} en {paragraph}"
        );
    }
    let default = text_of(&tool, ToolInput::new());
    assert_eq!(default.split("\n\n").count(), 3);
    assert!(matches!(
        run(&tool, ToolInput::new().with("paragraphs", "0")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("paragraphs", "51")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("paragraphs", "dos")),
        Err(ToolError::Invalid(_))
    ));
}
