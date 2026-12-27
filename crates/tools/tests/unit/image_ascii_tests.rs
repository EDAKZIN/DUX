use super::*;
use crate::image::test_util::{path_text, rgba_png, run, solid_png, temp_dir};
use dux_contracts::result::ResultView;

#[test]
fn ascii_blanco_y_negro_respeta_proporcion_e_inversion() {
    let dir = temp_dir("ascii");
    let png = dir.path().join("mitades.png");
    let mut pixels = Vec::new();
    for _y in 0..40u32 {
        for x in 0..40u32 {
            if x < 20 {
                pixels.push([0, 0, 0, 255]);
            } else {
                pixels.push([255, 255, 255, 255]);
            }
        }
    }
    rgba_png(&png, 40, 40, &pixels);
    let result = run(
        &ToAscii,
        ToolInput::new()
            .with("file", path_text(&png))
            .with("width", "40")
            .with("invert", "false")
            .with("color", "false"),
    )
    .unwrap();
    match result.view.as_ref().expect("vista ASCII") {
        ResultView::Code(code) => {
            assert_eq!(code.title.as_deref(), Some("mitades.png"));
            assert_eq!(code.source, result.text.as_deref().unwrap());
        }
        other => panic!("se esperaba vista Code, hay {other:?}"),
    }
    let out = result.text.unwrap();
    let lines: Vec<&str> = out.lines().collect();
    // 40 columnas y proporción 2:1 sobre una imagen cuadrada -> 20 filas.
    assert_eq!(lines.len(), 20);
    for line in &lines {
        assert_eq!(line.chars().count(), 40);
        assert!(line.starts_with('@'), "inicio: {line}");
        assert!(line.ends_with(' '), "fin: {line}");
    }

    let inverted = run(
        &ToAscii,
        ToolInput::new()
            .with("file", path_text(&png))
            .with("width", "40")
            .with("invert", "true")
            .with("color", "false"),
    )
    .unwrap()
    .text
    .unwrap();
    for line in inverted.lines() {
        assert!(line.starts_with(' '), "inicio invertido: {line}");
        assert!(line.ends_with('@'), "fin invertido: {line}");
    }

    let compact = run(
        &ToAscii,
        ToolInput::new()
            .with("file", path_text(&png))
            .with("width", "40")
            .with("charset", "compact")
            .with("invert", "false")
            .with("color", "false"),
    )
    .unwrap()
    .text
    .unwrap();
    for line in compact.lines() {
        assert!(line.starts_with('#'));
        assert!(line.ends_with(' '));
    }
}

#[test]
fn ascii_con_color_ansi_y_errores() {
    let dir = temp_dir("ascii-color");
    let red = dir.path().join("rojo.png");
    solid_png(&red, 20, 20, [255, 0, 0, 255]);
    let result = run(
        &ToAscii,
        ToolInput::new()
            .with("file", path_text(&red))
            .with("width", "20")
            .with("color", "true"),
    )
    .unwrap();
    match result.view.as_ref().expect("vista ASCII") {
        ResultView::Code(code) => {
            assert_eq!(code.title.as_deref(), Some("rojo.png"));
            assert_eq!(code.source, result.text.as_deref().unwrap());
            assert!(code.source.contains("\x1b[38;2;255;0;0m"));
        }
        other => panic!("se esperaba vista Code, hay {other:?}"),
    }
    let out = result.text.unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 10);
    for line in &lines {
        assert!(line.starts_with("\x1b[38;2;255;0;0m"), "línea: {line:?}");
        assert!(line.ends_with("\x1b[0m"));
    }
    assert!(
        !out.contains("\x1b[38;2;255;0;0m "),
        "todos los píxeles son rojos"
    );

    // Ancho por defecto (80 columnas): un cuadrado de 20x20 da 40 filas.
    let default = run(&ToAscii, ToolInput::new().with("file", path_text(&red)))
        .unwrap()
        .text
        .unwrap();
    assert_eq!(default.lines().count(), 40);
    assert_eq!(default.lines().next().unwrap().chars().count(), 80);

    for input in [
        ToolInput::new()
            .with("file", path_text(&red))
            .with("width", "10"),
        ToolInput::new()
            .with("file", path_text(&red))
            .with("width", "301"),
        ToolInput::new()
            .with("file", path_text(&red))
            .with("width", "ochenta"),
        ToolInput::new()
            .with("file", path_text(&red))
            .with("charset", "bloques"),
        ToolInput::new().with("file", path_text(&dir.path().join("no.png"))),
    ] {
        assert!(
            matches!(run(&ToAscii, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
    let fake = dir.path().join("falso.png");
    std::fs::write(&fake, b"texto").unwrap();
    assert!(matches!(
        run(&ToAscii, ToolInput::new().with("file", path_text(&fake))),
        Err(ToolError::Invalid(_))
    ));
}
