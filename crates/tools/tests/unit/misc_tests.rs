use super::*;
use crate::SimpleContext;

fn run(input: ToolInput) -> Result<ToolOutput, ToolError> {
    let ctx = SimpleContext::new(std::env::temp_dir());
    RandomNames.run(&input, &ctx)
}

#[test]
fn nombres_completos_aleatorios() {
    let output = run(ToolInput::new().with("count", "25")).unwrap();
    let view = output.view.clone().expect("vista de nombres");
    let text = output.text.unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 25);
    assert_eq!(
        view,
        ResultView::Code(CodeView {
            title: Some(format!(
                "{} · 25",
                dux_core::i18n::t("tools.misc.random_names.title")
            )),
            source: text.clone(),
        })
    );
    for line in &lines {
        let words: Vec<&str> = line.split(' ').collect();
        assert_eq!(words.len(), 3, "nombre: {line}");
        assert!(
            words
                .iter()
                .all(|word| !word.is_empty() && word.chars().all(|ch| ch.is_alphabetic())),
            "nombre: {line}"
        );
        assert_ne!(words[1], words[2], "apellidos repetidos: {line}");
    }
    // Dos ejecuciones seguidas no deberían coincidir en toda la lista.
    let again = run(ToolInput::new().with("count", "25"))
        .unwrap()
        .text
        .unwrap();
    assert_ne!(text, again);
}

#[test]
fn cantidad_por_defecto_y_limites() {
    let default = run(ToolInput::new()).unwrap().text.unwrap();
    assert_eq!(default.lines().count(), 10);
    let one = run(ToolInput::new().with("count", "1"))
        .unwrap()
        .text
        .unwrap();
    assert_eq!(one.lines().count(), 1);
    let max = run(ToolInput::new().with("count", "500"))
        .unwrap()
        .text
        .unwrap();
    assert_eq!(max.lines().count(), 500);
    for invalid in ["0", "501", "-3", "diez"] {
        assert!(
            matches!(
                run(ToolInput::new().with("count", invalid)),
                Err(ToolError::Invalid(_))
            ),
            "debía fallar: {invalid}"
        );
    }
}
