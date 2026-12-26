use super::*;

#[test]
fn categorias_tienen_clave_y_estan_todas_en_all() {
    assert_eq!(Category::ALL.len(), 10);
    for category in Category::ALL {
        assert!(category.key().starts_with("tools.category."));
    }
    assert_eq!(Category::Text.key(), "tools.category.text");
    assert_eq!(Category::ALL[0], Category::Text);
}

#[test]
fn modo_de_ejecucion_por_defecto_es_manual() {
    assert_eq!(RunMode::default(), RunMode::Manual);
    assert!(!RunMode::Manual.is_auto());
    assert!(RunMode::Instant.is_auto());
    assert!(RunMode::Live.is_auto());
    let descriptor = ToolDescriptor::default();
    assert_eq!(descriptor.run_mode, RunMode::Manual);
    assert!(!descriptor.custom_view);
}

#[test]
fn constructor_de_campo_y_encadenadores() {
    let field = ToolField::new("lenguaje", FieldKind::Text, "tools.foo.language");
    assert!(!field.required);
    assert!(field.default.is_none());
    assert!(field.hint_key.is_none());
    assert!(field.placeholder_key.is_none());
    let field = field
        .hint("tools.foo.language.hint")
        .default_value("es")
        .required()
        .placeholder("tools.foo.language.placeholder");
    assert!(field.required);
    assert_eq!(field.default, Some("es"));
    assert_eq!(field.hint_key, Some("tools.foo.language.hint"));
    assert_eq!(
        field.placeholder_key,
        Some("tools.foo.language.placeholder")
    );
}

#[test]
fn entrada_lee_texto_y_valores_por_defecto() {
    let mut input = ToolInput::new();
    input.set("nombre", "  DUX  ");
    input.set("vacio", "   ");
    assert_eq!(input.text("nombre"), "  DUX  ");
    assert_eq!(input.text("inexistente"), "");
    assert_eq!(input.get("nombre"), Some("  DUX  "));
    assert_eq!(input.get("inexistente"), None);
    assert_eq!(input.required_text("nombre").unwrap(), "DUX");
    assert!(matches!(
        input.required_text("vacio"),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        input.required_text("inexistente"),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn entrada_interpreta_booleanos() {
    let mut input = ToolInput::new();
    input.set("si", "true");
    input.set("uno", "1");
    input.set("on", "ON");
    input.set("es_si", "Sí");
    input.set("sin_tilde", "si");
    input.set("yes", "yes");
    input.set("no", "false");
    input.set("cero", "0");
    input.set("vacio", "");
    assert!(input.bool("si"));
    assert!(input.bool("uno"));
    assert!(input.bool("on"));
    assert!(input.bool("es_si"));
    assert!(input.bool("sin_tilde"));
    assert!(input.bool("yes"));
    assert!(!input.bool("no"));
    assert!(!input.bool("cero"));
    assert!(!input.bool("vacio"));
    assert!(!input.bool("inexistente"));
}

#[test]
fn entrada_valida_numeros_y_enteros() {
    let input = ToolInput::new()
        .with("numero", " 3.5 ")
        .with("entero", "-42")
        .with("negativo", "-1.25")
        .with("texto", "abc")
        .with("infinito", "inf")
        .with("decimal_entero", "3.5")
        .with("vacio", "  ");
    assert_eq!(input.number("numero").unwrap(), 3.5);
    assert_eq!(input.number("negativo").unwrap(), -1.25);
    assert_eq!(input.integer("entero").unwrap(), -42);
    assert!(matches!(input.number("texto"), Err(ToolError::Invalid(_))));
    assert!(matches!(
        input.number("infinito"),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(input.number("vacio"), Err(ToolError::Invalid(_))));
    assert!(matches!(
        input.integer("decimal_entero"),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(input.integer("texto"), Err(ToolError::Invalid(_))));
    assert!(matches!(input.integer("vacio"), Err(ToolError::Invalid(_))));
}

#[test]
fn entrada_lee_choice() {
    let mut input = ToolInput::new();
    input.set("modo", "rapido");
    input.set("vacio", "  ");
    assert_eq!(input.choice("modo"), Some("rapido"));
    assert_eq!(input.choice("vacio"), None);
    assert_eq!(input.choice("inexistente"), None);
}

#[test]
fn error_muestra_mensaje_legible() {
    assert_eq!(
        ToolError::invalid("falta el texto").to_string(),
        "entrada no válida: falta el texto"
    );
    assert_eq!(
        ToolError::failed("no se pudo abrir").to_string(),
        "no se pudo abrir"
    );
    assert_eq!(ToolError::Cancelled.to_string(), "operación cancelada");
    let boxed: Box<dyn std::error::Error> = Box::new(ToolError::Cancelled);
    assert_eq!(boxed.to_string(), "operación cancelada");
}

#[test]
fn salida_constructores_y_vacio() {
    assert!(ToolOutput::default().is_empty());
    assert!(ToolOutput::text("").is_empty());
    let text = ToolOutput::text("hola");
    assert_eq!(text.text.as_deref(), Some("hola"));
    assert!(text.files.is_empty());
    assert!(text.folder.is_none());
    assert!(text.view.is_none());
    assert!(!text.is_empty());

    let files = ToolOutput::files(vec![PathBuf::from("a.png")]);
    assert_eq!(files.files, vec![PathBuf::from("a.png")]);
    assert!(files.view.is_none());
    assert!(!files.is_empty());

    let folder = ToolOutput::folder(PathBuf::from(r"C:\salida"));
    assert_eq!(folder.folder, Some(PathBuf::from(r"C:\salida")));
    assert!(folder.view.is_none());
    assert!(!folder.is_empty());

    let mixed = ToolOutput::mixed(
        Some("listo".into()),
        vec![PathBuf::from("b.txt")],
        Some(PathBuf::from(r"C:\salida")),
    );
    assert_eq!(mixed.text.as_deref(), Some("listo"));
    assert_eq!(mixed.files.len(), 1);
    assert_eq!(mixed.folder, Some(PathBuf::from(r"C:\salida")));
    assert!(mixed.view.is_none());
    assert!(ToolOutput::files(Vec::new()).is_empty());
}

#[test]
fn salida_con_vista_conserva_texto_y_no_esta_vacia() {
    use crate::result::{ResultView, StatsView};

    let view = ResultView::Stats(StatsView::default());
    assert!(ToolOutput::default().with_view(view.clone()).view.is_some());
    assert!(!ToolOutput::default().with_view(view.clone()).is_empty());
    assert!(!ToolOutput::text("").with_view(view.clone()).is_empty());

    let text = ToolOutput::text("Palabras: 2").with_view(view.clone());
    assert_eq!(text.text.as_deref(), Some("Palabras: 2"));
    assert_eq!(text.view, Some(view.clone()));
    assert!(!text.is_empty());

    let files = ToolOutput::files(vec![PathBuf::from("a.png")]).with_view(view.clone());
    assert_eq!(files.files, vec![PathBuf::from("a.png")]);
    assert_eq!(files.view, Some(view.clone()));

    let folder = ToolOutput::folder(PathBuf::from(r"C:\salida")).with_view(view.clone());
    assert_eq!(folder.folder, Some(PathBuf::from(r"C:\salida")));
    assert_eq!(folder.view, Some(view.clone()));

    let mixed = ToolOutput::mixed(
        Some("hecho".into()),
        vec![PathBuf::from("b.txt")],
        Some(PathBuf::from(r"C:\salida")),
    )
    .with_view(view.clone());
    assert_eq!(mixed.text.as_deref(), Some("hecho"));
    assert_eq!(mixed.view, Some(view));
}
