use super::*;
use crate::image::test_util::{
    gradient_png, load_rgba, path_text, rgba_png, run, solid_png, temp_dir,
};
use dux_contracts::result::{FileItemView, ResultView};
use std::fs;

fn tool_input(path: &std::path::Path) -> ToolInput {
    ToolInput::new().with("file", path_text(path))
}

fn view_item(output: &ToolOutput) -> FileItemView {
    match output.view.as_ref() {
        Some(ResultView::Files(view)) => {
            assert_eq!(view.folder, None);
            assert_eq!(view.items.len(), 1);
            view.items[0].clone()
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
}

#[test]
fn rotar_90_180_y_270() {
    let dir = temp_dir("rotate");
    let png = dir.path().join("foto.png");
    // 2x3: píxeles con el índice en el canal R.
    let mut pixels = Vec::new();
    for value in 0..6u8 {
        pixels.push([value, 0, 0, 255]);
    }
    rgba_png(&png, 2, 3, &pixels); // filas: [0,1], [2,3], [4,5]

    let r90 = run(&Rotate, tool_input(&png).with("angle", "90")).unwrap();
    assert_eq!(r90.files, vec![dir.path().join("foto-rotado.png")]);
    let item = view_item(&r90);
    assert_eq!(item.name, "foto-rotado.png");
    assert!(item.detail.contains("PNG"));
    assert!(item.detail.contains("90°"));
    assert!(item.detail.ends_with("3×2 px"));
    assert_eq!(item.glyph, None);
    let image = load_rgba(&dir.path().join("foto-rotado.png"));
    assert_eq!((image.width(), image.height()), (3, 2));
    // rotate90 (horario): la primera columna original pasa a la última fila invertida.
    let reds: Vec<u8> = image.pixels().map(|pixel| pixel[0]).collect();
    assert_eq!(reds, vec![4, 2, 0, 5, 3, 1]);

    let r180 = run(
        &Rotate,
        tool_input(&png)
            .with("angle", "180")
            .with("output", path_text(&dir.path().join("r180.png"))),
    )
    .unwrap();
    assert_eq!(r180.files, vec![dir.path().join("r180.png")]);
    let image = load_rgba(&dir.path().join("r180.png"));
    let reds: Vec<u8> = image.pixels().map(|pixel| pixel[0]).collect();
    assert_eq!(reds, vec![5, 4, 3, 2, 1, 0]);

    let r270 = run(
        &Rotate,
        tool_input(&png)
            .with("angle", "270")
            .with("output", path_text(&dir.path().join("r270.png"))),
    )
    .unwrap();
    assert_eq!(r270.files.len(), 1);
    let image = load_rgba(&dir.path().join("r270.png"));
    assert_eq!((image.width(), image.height()), (3, 2));
    let reds: Vec<u8> = image.pixels().map(|pixel| pixel[0]).collect();
    assert_eq!(reds, vec![1, 3, 5, 0, 2, 4]);

    assert!(matches!(
        run(&Rotate, tool_input(&png).with("angle", "45")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Rotate, tool_input(&dir.path().join("no.png"))),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn voltear_horizontal_vertical_y_ambos() {
    let dir = temp_dir("flip");
    let png = dir.path().join("foto.png");
    let pixels = vec![
        [1, 0, 0, 255],
        [2, 0, 0, 255],
        [3, 0, 0, 255],
        [4, 0, 0, 255],
    ];
    rgba_png(&png, 2, 2, &pixels);

    let horizontal = run(&Flip, tool_input(&png)).unwrap();
    assert_eq!(horizontal.files, vec![dir.path().join("foto-volteado.png")]);
    let item = view_item(&horizontal);
    assert_eq!(item.name, "foto-volteado.png");
    assert!(item.detail.contains("PNG"));
    assert!(item.detail.contains(&t("tools.image.flip.opt.horizontal")));
    assert!(item.detail.ends_with("2×2 px"));
    assert_eq!(item.glyph, None);
    let reds: Vec<u8> = load_rgba(&dir.path().join("foto-volteado.png"))
        .pixels()
        .map(|pixel| pixel[0])
        .collect();
    assert_eq!(reds, vec![2, 1, 4, 3]);

    run(
        &Flip,
        tool_input(&png)
            .with("direction", "vertical")
            .with("output", path_text(&dir.path().join("v.png"))),
    )
    .unwrap();
    let reds: Vec<u8> = load_rgba(&dir.path().join("v.png"))
        .pixels()
        .map(|pixel| pixel[0])
        .collect();
    assert_eq!(reds, vec![3, 4, 1, 2]);

    run(
        &Flip,
        tool_input(&png)
            .with("direction", "both")
            .with("output", path_text(&dir.path().join("b.png"))),
    )
    .unwrap();
    let reds: Vec<u8> = load_rgba(&dir.path().join("b.png"))
        .pixels()
        .map(|pixel| pixel[0])
        .collect();
    assert_eq!(reds, vec![4, 3, 2, 1]);

    assert!(matches!(
        run(&Flip, tool_input(&png).with("direction", "diagonal")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Flip, tool_input(&dir.path().join("no.png"))),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn marca_de_agua_con_color_posicion_y_opacidad() {
    let dir = temp_dir("watermark");
    let png = dir.path().join("foto.png");
    solid_png(&png, 160, 100, [255, 255, 255, 255]);

    let result = run(
        &Watermark,
        tool_input(&png)
            .with("text", "DUX")
            .with("position", "bottom_right")
            .with("size", "28")
            .with("opacity", "100")
            .with("color", "#FF0000"),
    )
    .unwrap();
    let out = dir.path().join("foto-marca.png");
    assert_eq!(result.files, vec![out.clone()]);
    let item = view_item(&result);
    assert_eq!(item.name, "foto-marca.png");
    assert!(item.detail.contains("PNG"));
    assert!(
        item.detail
            .contains(&t("tools.image.watermark.opt.bottom_right"))
    );
    assert!(item.detail.ends_with("160×100 px"));
    assert_eq!(item.glyph, None);
    let marked = load_rgba(&out);
    assert_eq!((marked.width(), marked.height()), (160, 100));
    let mut red_pixels = 0;
    for (x, y, pixel) in marked.enumerate_pixels() {
        if x >= 80 && y >= 50 && pixel[0] > 200 && pixel[1] < 90 && pixel[2] < 90 {
            red_pixels += 1;
        }
    }
    assert!(red_pixels > 20, "píxeles rojos en la esquina: {red_pixels}");
    assert_eq!(marked.get_pixel(2, 2).0, [255, 255, 255, 255]);

    // Opacidad 0: la imagen queda igual.
    run(
        &Watermark,
        tool_input(&png)
            .with("text", "DUX")
            .with("opacity", "0")
            .with("output", path_text(&dir.path().join("invisible.png"))),
    )
    .unwrap();
    let invisible = load_rgba(&dir.path().join("invisible.png"));
    assert!(
        invisible
            .pixels()
            .all(|pixel| pixel.0 == [255, 255, 255, 255])
    );

    // Posición superior izquierda: aparecen píxeles pintados arriba a la izquierda.
    run(
        &Watermark,
        tool_input(&png)
            .with("text", "DUX")
            .with("position", "top_left")
            .with("size", "20")
            .with("opacity", "100")
            .with("color", "#0000FF")
            .with("output", path_text(&dir.path().join("arriba.png"))),
    )
    .unwrap();
    let top_left = load_rgba(&dir.path().join("arriba.png"));
    let painted = top_left
        .enumerate_pixels()
        .filter(|(x, y, pixel)| *x < 80 && *y < 50 && pixel[2] > 200 && pixel[0] < 90)
        .count();
    assert!(
        painted > 10,
        "píxeles azules arriba a la izquierda: {painted}"
    );

    for input in [
        tool_input(&png).with("position", "bottom_right"),
        tool_input(&png).with("text", "   "),
        tool_input(&png)
            .with("text", "DUX")
            .with("position", "esquina"),
        tool_input(&png).with("text", "DUX").with("opacity", "120"),
        tool_input(&png).with("text", "DUX").with("color", "rojo"),
        tool_input(&png).with("text", "DUX").with("size", "0"),
    ] {
        assert!(
            matches!(run(&Watermark, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
    assert!(matches!(
        run(
            &Watermark,
            tool_input(&dir.path().join("no.png")).with("text", "DUX")
        ),
        Err(ToolError::Invalid(_))
    ));
}
