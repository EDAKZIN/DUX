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
    assert!(item.detail.ends_with("3×2"));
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
    assert!(item.detail.ends_with("2×2"));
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
    assert!(item.detail.ends_with("160×100"));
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

#[test]
fn eliminar_fondo_por_color_detectado() {
    let dir = temp_dir("bg");
    let png = dir.path().join("foto.png");
    let (width, height) = (40u32, 40u32);
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let inside = (12..28).contains(&x) && (12..28).contains(&y);
            if inside {
                pixels.push([220, 30, 30, 255]);
            } else {
                pixels.push([255, 255, 255, 255]);
            }
        }
    }
    rgba_png(&png, width, height, &pixels);

    let result = run(
        &RemoveBackground,
        tool_input(&png)
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let out = dir.path().join("foto-sin-fondo.png");
    assert_eq!(result.files, vec![out.clone()]);
    let item = view_item(&result);
    assert_eq!(item.name, "foto-sin-fondo.png");
    assert!(item.detail.contains("PNG"));
    assert!(item.detail.ends_with("40×40"));
    assert_eq!(item.glyph, None);
    let image = load_rgba(&out);
    assert_eq!(image.get_pixel(0, 0).0, [255, 255, 255, 0]);
    assert_eq!(image.get_pixel(39, 39).0[3], 0);
    assert_eq!(image.get_pixel(20, 20).0, [220, 30, 30, 255]);
    let text = result.text.unwrap();
    assert!(text.contains("#FFFFFF"), "texto: {text}");
    assert!(text.contains(&t("tools.image.remove_background.out.background")));
}

#[test]
fn eliminar_fondo_con_color_elegido_y_suavizado() {
    let dir = temp_dir("bg-extra");
    let png = dir.path().join("fondo.png");
    let (width, height) = (20u32, 20u32);
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let pixel = if (x, y) == (10, 10) {
                // Gris claro dentro del cuadrado verde para probar el suavizado.
                [240, 240, 240, 255]
            } else if (8..12).contains(&x) && (8..12).contains(&y) {
                [0, 200, 0, 255]
            } else {
                [32, 64, 96, 255]
            };
            pixels.push(pixel);
        }
    }
    rgba_png(&png, width, height, &pixels);

    // Color explícito y sin suavizado: 240,240,240 está a distancia 25.98 de blanco
    // (tolerancia 10 = umbral 44.17), así que se vuelve transparente.
    let result = run(
        &RemoveBackground,
        tool_input(&png)
            .with("color", "#FFFFFF")
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let out = dir.path().join("fondo-sin-fondo.png");
    assert_eq!(result.files, vec![out.clone()]);
    let image = load_rgba(&out);
    assert_eq!(image.get_pixel(10, 10).0[3], 0);
    // El fondo #204060 no se toca (distancia 239 > umbral).
    assert_eq!(image.get_pixel(0, 0).0, [32, 64, 96, 255]);
    assert!(result.text.unwrap().contains("#FFFFFF"));

    // Con suavizado el mismo píxel conserva alfa parcial.
    run(
        &RemoveBackground,
        tool_input(&png)
            .with("color", "#FFFFFF")
            .with("tolerance", "10")
            .with("feather", "true")
            .with("output", path_text(&dir.path().join("suave.png"))),
    )
    .unwrap();
    let soft = load_rgba(&dir.path().join("suave.png")).get_pixel(10, 10).0[3];
    assert!(soft > 0 && soft < 255, "alfa suavizado: {soft}");

    // Detección automática con fondo ligeramente teñido en el borde.
    let teñida = dir.path().join("tenida.png");
    let mut pixels = Vec::new();
    for y in 0..12u32 {
        for x in 0..12u32 {
            if (4..8).contains(&x) && (4..8).contains(&y) {
                pixels.push([200, 20, 20, 255]);
            } else {
                let tint = if (x + y) % 2 == 0 { 250 } else { 246 };
                pixels.push([tint, tint, tint, 255]);
            }
        }
    }
    rgba_png(&teñida, 12, 12, &pixels);
    let auto = run(
        &RemoveBackground,
        tool_input(&teñida)
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let image = load_rgba(&auto.files[0]);
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    assert_eq!(image.get_pixel(5, 5).0, [200, 20, 20, 255]);

    for input in [
        tool_input(&png).with("tolerance", "101"),
        tool_input(&png).with("tolerance", "-1"),
        tool_input(&png).with("color", "verde"),
        tool_input(&png).with("output", path_text(&dir.path().join("salida.jpg"))),
        tool_input(&dir.path().join("no-existe.png")),
    ] {
        assert!(
            matches!(run(&RemoveBackground, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }

    // Gradiente PNG válido como entrada para comprobar el formato de salida forzado.
    let grad = dir.path().join("grad.png");
    gradient_png(&grad, 8, 8);
    let salida = run(
        &RemoveBackground,
        tool_input(&grad)
            .with("tolerance", "0")
            .with("output", path_text(&dir.path().join("forzado"))),
    )
    .unwrap();
    assert_eq!(salida.files, vec![dir.path().join("forzado.png")]);
    assert!(fs::metadata(&salida.files[0]).is_ok());
}
