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
            .with("method", "color")
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let out = dir.path().join("foto-sin-fondo.png");
    assert_eq!(result.files, vec![out.clone()]);
    match result.view.as_ref().expect("vista de fondo") {
        ResultView::KeyValues(view) => {
            assert_eq!(view.groups.len(), 1);
            let rows = &view.groups[0].rows;
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.remove_background.out.background")
                    && row.value == "#FFFFFF"
                    && row.mono
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.remove_background.field.tolerance") && row.value == "10"
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.dimensions")
                    && row.value == "40×40 px"
                    && row.mono
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.format") && row.value == "PNG"
            }));
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }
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
                // Gris claro dentro del cuadrado verde, parecido al blanco.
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

    // Color explícito que no coincide con el fondo: no se toca nada, ni siquiera el
    // gris interior rodeado por el cuadrado verde.
    for feather in ["false", "true"] {
        let result = run(
            &RemoveBackground,
            tool_input(&png)
                .with("method", "color")
                .with("color", "#FFFFFF")
                .with("tolerance", "10")
                .with("feather", feather),
        )
        .unwrap();
        let out = dir.path().join("fondo-sin-fondo.png");
        assert_eq!(result.files, vec![out.clone()]);
        let image = load_rgba(&out);
        assert_eq!(image.get_pixel(10, 10).0, [240, 240, 240, 255]);
        assert_eq!(image.get_pixel(0, 0).0, [32, 64, 96, 255]);
        assert!(result.text.unwrap().contains("#FFFFFF"));
    }

    // Color explícito igual al fondo real: se quita el fondo conectado al borde y el
    // gris interior parecido al blanco se conserva.
    run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("color", "#204060")
            .with("tolerance", "10")
            .with("feather", "true")
            .with("output", path_text(&dir.path().join("elegido.png"))),
    )
    .unwrap();
    let image = load_rgba(&dir.path().join("elegido.png"));
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    assert_eq!(image.get_pixel(10, 10).0, [240, 240, 240, 255]);
    assert_eq!(image.get_pixel(8, 8).0, [0, 200, 0, 255]);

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
            .with("method", "color")
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let image = load_rgba(&auto.files[0]);
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    assert_eq!(image.get_pixel(5, 5).0, [200, 20, 20, 255]);

    for input in [
        tool_input(&png)
            .with("method", "color")
            .with("tolerance", "101"),
        tool_input(&png)
            .with("method", "color")
            .with("tolerance", "-1"),
        tool_input(&png)
            .with("method", "color")
            .with("color", "verde"),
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
            .with("method", "color")
            .with("tolerance", "0")
            .with("output", path_text(&dir.path().join("forzado"))),
    )
    .unwrap();
    assert_eq!(salida.files, vec![dir.path().join("forzado.png")]);
    assert!(fs::metadata(&salida.files[0]).is_ok());
}

/// Genera los píxeles RGBA de una imagen a partir de una función por coordenada.
fn render_pixels(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<[u8; 4]> {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.push(pixel(x, y));
        }
    }
    pixels
}

/// Cobertura de un subpíxel dentro de un disco (supermuestreo 4x4).
fn coverage_disc(px: u32, py: u32, cx: f32, cy: f32, radius: f32) -> f32 {
    let mut hits = 0u32;
    for sy in 0..4 {
        for sx in 0..4 {
            let x = px as f32 + (sx as f32 + 0.5) / 4.0;
            let y = py as f32 + (sy as f32 + 0.5) / 4.0;
            if (x - cx).powi(2) + (y - cy).powi(2) <= radius * radius {
                hits += 1;
            }
        }
    }
    hits as f32 / 16.0
}

/// Mezcla lineal de dos colores RGB con cobertura `t`.
fn blend_rgb(bg: [u8; 3], fg: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|channel| {
        (f32::from(fg[channel]) * t + f32::from(bg[channel]) * (1.0 - t))
            .round()
            .clamp(0.0, 255.0) as u8
    })
}

#[test]
fn eliminar_fondo_conserva_colores_interiores_parecidos() {
    let dir = temp_dir("bg-interior");
    let png = dir.path().join("objeto.png");
    let (width, height) = (60u32, 60u32);
    // Cuadrado azul con una mancha interior casi blanca (ΔE ≈ 4 del fondo).
    let pixels = render_pixels(width, height, |x, y| {
        let object = (14..46).contains(&x) && (14..46).contains(&y);
        let spot = (26..34).contains(&x) && (26..34).contains(&y);
        if spot {
            [244, 244, 244, 255]
        } else if object {
            [30, 90, 168, 255]
        } else {
            [255, 255, 255, 255]
        }
    });
    rgba_png(&png, width, height, &pixels);

    for feather in ["true", "false"] {
        let result = run(
            &RemoveBackground,
            tool_input(&png)
                .with("method", "color")
                .with("color", "#FFFFFF")
                .with("tolerance", "20")
                .with("feather", feather),
        )
        .unwrap();
        let image = load_rgba(&result.files[0]);
        assert_eq!(image.get_pixel(0, 0).0[3], 0, "esquina transparente");
        assert_eq!(image.get_pixel(59, 59).0[3], 0);
        assert_eq!(image.get_pixel(20, 20).0, [30, 90, 168, 255]);
        assert_eq!(image.get_pixel(30, 30).0, [244, 244, 244, 255]);
        assert_eq!(image.get_pixel(25, 30).0[3], 255);
        assert_eq!(image.get_pixel(34, 30).0[3], 255);
    }
}

#[test]
fn eliminar_fondo_borde_suave_y_despill() {
    let dir = temp_dir("bg-borde");
    let png = dir.path().join("disco.png");
    let (width, height) = (64u32, 64u32);
    let bg = [255u8, 255, 255];
    let fg = [224u8, 32, 32];
    let pixels = render_pixels(width, height, |x, y| {
        let coverage = coverage_disc(x, y, 32.0, 32.0, 24.0);
        let color = blend_rgb(bg, fg, coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(&png, width, height, &pixels);
    let original = load_rgba(&png);

    // Con suavizado: bordes con alfa intermedio y color ya sin tinte del fondo.
    let soft = run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("color", "#FFFFFF")
            .with("tolerance", "15")
            .with("feather", "true"),
    )
    .unwrap();
    let image = load_rgba(&soft.files[0]);
    for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63), (32, 2), (2, 32)] {
        assert_eq!(image.get_pixel(x, y).0[3], 0, "fondo en ({x},{y})");
    }
    assert_eq!(image.get_pixel(32, 32).0, [224, 32, 32, 255]);
    let mut soft_edges = 0;
    for (x, y, pixel) in image.enumerate_pixels() {
        let alpha = pixel[3];
        if alpha == 0 || alpha == 255 {
            continue;
        }
        soft_edges += 1;
        let source = original.get_pixel(x, y).0;
        let coverage = (255.0 - f32::from(source[1])) / (255.0 - 32.0);
        let expected = (coverage * 255.0).round();
        assert!(
            (f32::from(alpha) - expected).abs() <= 48.0,
            "alfa {alpha} frente a cobertura {expected} en ({x},{y})"
        );
        // Despill: el verde/azul del borde quedan cerca del rojo puro, no del rosa original.
        assert!(
            pixel[1] < 80 && pixel[2] < 80,
            "borde con tinte del fondo en ({x},{y}): {pixel:?} (original {source:?})"
        );
        assert!(pixel[0] > 200, "rojo recuperado en ({x},{y}): {pixel:?}");
    }
    assert!(soft_edges >= 40, "píxeles de borde suave: {soft_edges}");

    // Sin suavizado: alfa binario y colores intactos.
    let hard = run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("color", "#FFFFFF")
            .with("tolerance", "15")
            .with("feather", "false"),
    )
    .unwrap();
    let image = load_rgba(&hard.files[0]);
    assert_eq!(image.get_pixel(32, 32).0, [224, 32, 32, 255]);
    for (x, y, pixel) in image.enumerate_pixels() {
        assert!(pixel[3] == 0 || pixel[3] == 255, "alfa duro en ({x},{y})");
        if pixel[3] == 255 {
            assert_eq!(pixel.0, original.get_pixel(x, y).0);
        }
    }
}

#[test]
fn eliminar_fondo_en_degradado_suave() {
    let dir = temp_dir("bg-degradado");
    let png = dir.path().join("degradado.png");
    let (width, height) = (120u32, 100u32);
    let top = [255u8, 255, 255];
    let bottom = [48u8, 90, 150];
    let object = [240u8, 140, 20];
    let pixels = render_pixels(width, height, |x, y| {
        if (40..80).contains(&x) && (30..70).contains(&y) {
            [object[0], object[1], object[2], 255]
        } else {
            let t = y as f32 / (height - 1) as f32;
            let color = blend_rgb(top, bottom, t);
            [color[0], color[1], color[2], 255]
        }
    });
    rgba_png(&png, width, height, &pixels);

    // Fondo automático (mediana del borde) y tolerancia 10: el relleno crece por el
    // degradado comparando vecinos y no entra en el objeto naranja.
    let result = run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let image = load_rgba(&result.files[0]);
    for (x, y) in [
        (0, 0),
        (119, 0),
        (0, 99),
        (119, 99),
        (10, 95),
        (10, 5),
        (39, 50),
    ] {
        assert_eq!(image.get_pixel(x, y).0[3], 0, "degradado en ({x},{y})");
    }
    assert_eq!(image.get_pixel(60, 50).0, [240, 140, 20, 255]);
    assert_eq!(image.get_pixel(40, 50).0, [240, 140, 20, 255]);
    assert_eq!(image.get_pixel(79, 30).0[3], 255);
    let text = result.text.unwrap();
    assert!(text.contains(&t("tools.image.remove_background.out.background")));
}

#[test]
fn eliminar_fondo_automatico_detecta_borde_con_sujeto() {
    let dir = temp_dir("bg-auto-borde");
    let png = dir.path().join("circulo.png");
    let (width, height) = (100u32, 80u32);
    let bg = [248u8, 248, 248];
    let fg = [214u8, 48, 48];
    let pixels = render_pixels(width, height, |x, y| {
        // Círculo centrado en el borde inferior: el sujeto toca el borde de la imagen.
        let coverage = coverage_disc(x, y, 50.0, 78.0, 26.0);
        let color = blend_rgb(bg, fg, coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(&png, width, height, &pixels);

    let result = run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("tolerance", "15")
            .with("feather", "true"),
    )
    .unwrap();
    let image = load_rgba(&result.files[0]);
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    assert_eq!(image.get_pixel(99, 0).0[3], 0);
    assert_eq!(image.get_pixel(2, 40).0[3], 0);
    assert_eq!(image.get_pixel(50, 60).0, [214, 48, 48, 255]);
    assert_eq!(image.get_pixel(50, 78).0, [214, 48, 48, 255]);
    assert_eq!(image.get_pixel(98, 79).0[3], 0);
    let text = result.text.unwrap();
    assert!(text.contains("#F8F8F8"), "color detectado: {text}");
}

#[test]
fn eliminar_fondo_sin_coincidencias_no_destruye() {
    let dir = temp_dir("bg-sin-match");
    let png = dir.path().join("variado.png");
    let (width, height) = (40u32, 30u32);

    // Color explícito ausente en la imagen: la salida conserva todos los píxeles.
    let pixels = render_pixels(width, height, |x, y| {
        let red = 60 + (x * 4) as u8;
        let green = 40 + (y * 6) as u8;
        let blue = 90 + ((x + y) * 2) as u8;
        [red, green, blue, 255]
    });
    rgba_png(&png, width, height, &pixels);
    let result = run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("color", "#00FF00")
            .with("tolerance", "25")
            .with("feather", "true"),
    )
    .unwrap();
    let image = load_rgba(&result.files[0]);
    for (x, y, pixel) in image.enumerate_pixels() {
        assert_eq!(pixel.0, pixels[(y * width + x) as usize], "({x},{y})");
    }

    // Fondo automático sobre un borde muy variado y tolerancia 0: no se destruye la imagen.
    let ruido = dir.path().join("ruido.png");
    let noisy = render_pixels(width, height, |x, y| {
        [
            (x * 37 % 251) as u8,
            (y * 53 % 241) as u8,
            ((x * 11 + y * 17) % 233) as u8,
            255,
        ]
    });
    rgba_png(&ruido, width, height, &noisy);
    let result = run(
        &RemoveBackground,
        tool_input(&ruido)
            .with("method", "color")
            .with("tolerance", "0")
            .with("feather", "false"),
    )
    .unwrap();
    let image = load_rgba(&result.files[0]);
    assert_eq!(image.get_pixel(20, 15).0, noisy[(15 * width + 20) as usize]);
    let opaque = image.pixels().filter(|pixel| pixel[3] == 255).count();
    let total = (width * height) as usize;
    assert!(
        opaque * 10 >= total * 9,
        "quedan opacos: {opaque} de {total}"
    );
}

#[test]
fn eliminar_fondo_preserva_transparencia_previa() {
    let dir = temp_dir("bg-alpha");
    let png = dir.path().join("alpha.png");
    let (width, height) = (40u32, 40u32);
    let pixels = render_pixels(width, height, |x, y| {
        if x == 20 && y == 20 {
            // Píxel semitransparente dentro del objeto: conserva su alfa.
            [30, 90, 200, 128]
        } else if x == 21 && y == 20 {
            // Agujero transparente dentro del objeto.
            [0, 0, 0, 0]
        } else if x >= 34 && y >= 34 {
            // Zona ya transparente fuera del objeto.
            [255, 255, 255, 0]
        } else if (10..30).contains(&x) && (10..30).contains(&y) {
            [30, 90, 200, 255]
        } else {
            [255, 255, 255, 255]
        }
    });
    rgba_png(&png, width, height, &pixels);

    for feather in ["true", "false"] {
        let result = run(
            &RemoveBackground,
            tool_input(&png)
                .with("method", "color")
                .with("color", "#FFFFFF")
                .with("tolerance", "15")
                .with("feather", feather),
        )
        .unwrap();
        let image = load_rgba(&result.files[0]);
        assert_eq!(image.get_pixel(0, 0).0[3], 0);
        assert_eq!(image.get_pixel(39, 39).0[3], 0);
        assert_eq!(image.get_pixel(20, 20).0, [30, 90, 200, 128]);
        assert_eq!(image.get_pixel(21, 20).0[3], 0);
        assert_eq!(image.get_pixel(15, 20).0, [30, 90, 200, 255]);
        assert_eq!(image.get_pixel(29, 29).0, [30, 90, 200, 255]);
    }
}

#[test]
fn color_lab_y_fondo_automatico() {
    let linear = srgb_linear_lut();
    let white = srgb_to_lab([255, 255, 255], &linear);
    assert!((white[0] - 100.0).abs() < 0.01, "L blanco: {white:?}");
    assert!(white[1].abs() < 0.01 && white[2].abs() < 0.01);
    assert_eq!(srgb_to_lab([0, 0, 0], &linear), [0.0, 0.0, 0.0]);
    let red = srgb_to_lab([255, 0, 0], &linear);
    assert!((red[0] - 53.24).abs() < 0.1, "L rojo: {red:?}");
    assert!((red[1] - 80.09).abs() < 0.2, "a rojo: {red:?}");
    assert!((red[2] - 67.20).abs() < 0.2, "b rojo: {red:?}");
    assert!(lab_distance(white, red) > 100.0);
    assert_eq!(lab_distance(white, white), 0.0);

    // Mediana del borde: ignora transparentes y aguanta píxeles sueltos del sujeto.
    let mut image = RgbaImage::from_pixel(6, 5, Rgba([10, 20, 30, 255]));
    for x in 0..6 {
        image.put_pixel(x, 0, Rgba([200, 0, 0, 255]));
    }
    image.put_pixel(3, 1, Rgba([10, 20, 30, 255]));
    image.put_pixel(0, 2, Rgba([0, 0, 0, 0]));
    assert_eq!(detect_background(&image), [10, 20, 30]);
    assert_eq!(
        detect_background(&RgbaImage::from_pixel(3, 3, Rgba([0, 0, 0, 0]))),
        [0, 0, 0]
    );
}

/// Mide el tiempo del eliminador en imágenes grandes (perfil debug, orientativo).
#[test]
#[ignore]
fn rendimiento_remove_background() {
    for (width, height) in [(1920u32, 1080u32), (4000, 3000)] {
        let mut image = RgbaImage::from_pixel(width, height, Rgba([240, 240, 240, 255]));
        for y in height / 4..height * 3 / 4 {
            for x in width / 4..width * 3 / 4 {
                image.put_pixel(x, y, Rgba([200, 40, 60, 255]));
            }
        }
        for feather in [false, true] {
            let mut copy = image.clone();
            let start = std::time::Instant::now();
            remove_background(&mut copy, [240, 240, 240], 15.0, feather);
            let elapsed = start.elapsed();
            let opaque = copy.pixels().filter(|pixel| pixel[3] == 255).count();
            println!(
                "{width}x{height} feather={feather}: {:.1} ms (opacos {opaque})",
                elapsed.as_secs_f64() * 1000.0
            );
        }
    }
}

/// Genera una hoja de comparación antes/después con recortes de borde ampliados.
/// Se ejecuta a mano: `cargo test -p dux-tools hoja_comparacion_remove_background -- --ignored --nocapture`.
#[test]
#[ignore]
fn hoja_comparacion_remove_background() {
    const SHEET_DIR: &str = r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-removebg";
    const W: u32 = 200;
    const H: u32 = 160;

    fn coverage_rect(px: u32, py: u32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
        let mut hits = 0u32;
        for sy in 0..4 {
            for sx in 0..4 {
                let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                    hits += 1;
                }
            }
        }
        hits as f32 / 16.0
    }

    // Escena 1: fondo sólido claro, disco rojo con borde suavizado y mancha interior
    // parecida al fondo.
    let solido = render_pixels(W, H, |x, y| {
        let bg = [242u8, 240, 234];
        let mut color = bg;
        let rect = coverage_rect(x, y, 118.0, 22.0, 172.0, 52.0);
        color = blend_rgb(color, [24, 120, 110], rect);
        let disc = coverage_disc(x, y, 100.0, 80.0, 50.0);
        color = blend_rgb(color, [232, 72, 42], disc);
        let spot = coverage_disc(x, y, 118.0, 92.0, 10.0);
        color = blend_rgb(color, [238, 234, 226], spot);
        [color[0], color[1], color[2], 255]
    });

    // Escena 2: fondo en degradado vertical fuerte y objeto con brillo interior.
    let degradado = render_pixels(W, H, |x, y| {
        let t = y as f32 / (H - 1) as f32;
        let mut color = blend_rgb([255, 255, 255], [48, 90, 150], t);
        let disc = coverage_disc(x, y, 96.0, 84.0, 46.0);
        color = blend_rgb(color, [30, 158, 138], disc);
        let spot = coverage_disc(x, y, 112.0, 68.0, 9.0);
        color = blend_rgb(color, [250, 250, 250], spot);
        [color[0], color[1], color[2], 255]
    });

    // Escena 3: fondo claro con sombra suave de contacto y rectángulo azul oscuro.
    let sombra = render_pixels(W, H, |x, y| {
        let t = x as f32 / (W - 1) as f32;
        let mut color = blend_rgb([247, 247, 244], [236, 240, 246], t);
        let dx = (x as f32 - 100.0) / 66.0;
        let dy = (y as f32 - 128.0) / 15.0;
        let shadow = (-(dx * dx + dy * dy) * 2.2).exp() * 0.36;
        color = blend_rgb(color, [40, 44, 52], shadow);
        let rect = coverage_rect(x, y, 52.0, 34.0, 148.0, 118.0);
        color = blend_rgb(color, [43, 76, 126], rect);
        let line = coverage_rect(x, y, 62.0, 46.0, 138.0, 50.0);
        color = blend_rgb(color, [92, 132, 188], line);
        [color[0], color[1], color[2], 255]
    });

    // Escena 4: fondo oscuro en degradado, disco amarillo y antena fina de 3 px.
    let oscuro = render_pixels(W, H, |x, y| {
        let t = y as f32 / (H - 1) as f32;
        let mut color = blend_rgb([22, 30, 42], [44, 58, 78], t);
        let disc = coverage_disc(x, y, 92.0, 92.0, 44.0);
        color = blend_rgb(color, [255, 214, 102], disc);
        let line = coverage_rect(x, y, 132.0, 26.0, 135.0, 130.0);
        color = blend_rgb(color, [240, 244, 250], line);
        let dot = coverage_disc(x, y, 133.5, 26.0, 4.0);
        color = blend_rgb(color, [240, 244, 250], dot);
        [color[0], color[1], color[2], 255]
    });

    let dir = temp_dir("hoja-removebg");
    type SceneSource = (&'static str, Vec<[u8; 4]>, (u32, u32));
    type SceneImages = (RgbaImage, RgbaImage, (u32, u32));
    let scene_specs: Vec<SceneSource> = vec![
        ("solido", solido, (112, 22)),
        ("degradado", degradado, (106, 30)),
        ("sombra", sombra, (136, 42)),
        ("oscuro", oscuro, (100, 38)),
    ];
    fs::create_dir_all(SHEET_DIR).unwrap();

    // Ejecuta la herramienta sobre cada escena y guarda original y resultado.
    let mut scenes: Vec<SceneImages> = Vec::new();
    for (name, pixels, crop) in scene_specs {
        let source = dir.path().join(format!("{name}.png"));
        rgba_png(&source, W, H, &pixels);
        let result = run(
            &RemoveBackground,
            tool_input(&source)
                .with("method", "color")
                .with("tolerance", "12")
                .with("feather", "true"),
        )
        .unwrap();
        let output = dir.path().join(format!("{name}-resultado.png"));
        fs::copy(&result.files[0], &output).unwrap();
        fs::copy(
            &source,
            std::path::Path::new(SHEET_DIR).join(format!("{name}-original.png")),
        )
        .unwrap();
        fs::copy(
            &result.files[0],
            std::path::Path::new(SHEET_DIR).join(format!("{name}-resultado.png")),
        )
        .unwrap();
        let original = load_rgba(&source);
        let cutout = load_rgba(&result.files[0]);
        let mut stats = [0usize; 4];
        for pixel in cutout.pixels() {
            match pixel[3] {
                0 => stats[0] += 1,
                255 => stats[1] += 1,
                _ => stats[2] += 1,
            }
        }
        println!(
            "{name}: transparentes {} opacos {} semitransparentes {} | {}",
            stats[0],
            stats[1],
            stats[2],
            result.text.clone().unwrap_or_default()
        );
        scenes.push((original, cutout, crop));
    }

    let composite = |pixel: &Rgba<u8>, bg: [u8; 3]| -> [u8; 3] {
        let alpha = f32::from(pixel[3]) / 255.0;
        [
            (f32::from(pixel[0]) * alpha + f32::from(bg[0]) * (1.0 - alpha)).round() as u8,
            (f32::from(pixel[1]) * alpha + f32::from(bg[1]) * (1.0 - alpha)).round() as u8,
            (f32::from(pixel[2]) * alpha + f32::from(bg[2]) * (1.0 - alpha)).round() as u8,
        ]
    };

    for (theme_name, theme, scene_names) in [
        (
            "oscuro",
            [18u8, 22, 28],
            ["solido", "degradado", "sombra", "oscuro"],
        ),
        (
            "claro",
            [246u8, 246, 244],
            ["solido", "degradado", "sombra", "oscuro"],
        ),
    ] {
        let pad = 10u32;
        let cell = W;
        let zoom_side = 64u32;
        let zoom = zoom_side * 4;
        // Recortes de borde individuales ampliados x6 para revisar halos.
        for (index, (_, cutout, crop)) in scenes.iter().enumerate() {
            let mut detail = RgbaImage::from_pixel(
                zoom_side * 6,
                zoom_side * 6,
                Rgba([theme[0], theme[1], theme[2], 255]),
            );
            for zy in 0..zoom_side {
                for zx in 0..zoom_side {
                    let sx = (crop.0 + zx).min(W - 1);
                    let sy = (crop.1 + zy).min(H - 1);
                    let color = composite(cutout.get_pixel(sx, sy), theme);
                    for dy in 0..6 {
                        for dx in 0..6 {
                            detail.put_pixel(
                                zx * 6 + dx,
                                zy * 6 + dy,
                                Rgba([color[0], color[1], color[2], 255]),
                            );
                        }
                    }
                }
            }
            detail
                .save(
                    std::path::Path::new(SHEET_DIR)
                        .join(format!("borde-{}-{theme_name}.png", scene_names[index])),
                )
                .unwrap();
        }
        let row_h = zoom;
        let sheet_w = pad + cell + pad + cell + pad + zoom + pad;
        let sheet_h = pad + scenes.len() as u32 * (row_h + pad);
        let mut sheet =
            RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([theme[0], theme[1], theme[2], 255]));
        for (row, (original, cutout, crop)) in scenes.iter().enumerate() {
            let top = pad + row as u32 * (row_h + pad);
            let image_top = top + (row_h - H) / 2;
            // Original.
            for (x, y, pixel) in original.enumerate_pixels() {
                sheet.put_pixel(pad + x, image_top + y, *pixel);
            }
            // Resultado compuesto sobre el tema.
            let left = pad + cell + pad;
            for (x, y, pixel) in cutout.enumerate_pixels() {
                let color = composite(pixel, theme);
                sheet.put_pixel(
                    left + x,
                    image_top + y,
                    Rgba([color[0], color[1], color[2], 255]),
                );
            }
            // Zoom x4 del recorte del borde compuesto sobre el tema.
            let zoom_left = left + cell + pad;
            for zy in 0..zoom_side {
                for zx in 0..zoom_side {
                    let sx = (crop.0 + zx).min(W - 1);
                    let sy = (crop.1 + zy).min(H - 1);
                    let color = composite(cutout.get_pixel(sx, sy), theme);
                    for dy in 0..4 {
                        for dx in 0..4 {
                            sheet.put_pixel(
                                zoom_left + zx * 4 + dx,
                                top + zy * 4 + dy,
                                Rgba([color[0], color[1], color[2], 255]),
                            );
                        }
                    }
                }
            }
        }
        let path = std::path::Path::new(SHEET_DIR).join(format!("hoja-{theme_name}.png"));
        sheet.save(&path).unwrap();
        println!("hoja: {}", path.display());
    }
}

/// Composición sobre tablero de ajedrez para revisar transparencia y bordes.
fn checker_composite(image: &RgbaImage, cell: u32) -> RgbaImage {
    let (width, height) = image.dimensions();
    let mut out = RgbaImage::new(width, height);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let board = if ((x / cell) + (y / cell)).is_multiple_of(2) {
            [205u8, 205, 205]
        } else {
            [250u8, 250, 250]
        };
        let source = image.get_pixel(x, y);
        let alpha = f32::from(source[3]) / 255.0;
        let blend = |channel: usize| -> u8 {
            (f32::from(source[channel]) * alpha + f32::from(board[channel]) * (1.0 - alpha))
                .round()
                .clamp(0.0, 255.0) as u8
        };
        *pixel = Rgba([blend(0), blend(1), blend(2), 255]);
    }
    out
}

/// Composición opaca sobre un color liso para revisar halos en el borde.
fn solid_composite(image: &RgbaImage, background: [u8; 3]) -> RgbaImage {
    let (width, height) = image.dimensions();
    let mut out = RgbaImage::new(width, height);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let source = image.get_pixel(x, y);
        let alpha = f32::from(source[3]) / 255.0;
        let blend = |channel: usize| -> u8 {
            (f32::from(source[channel]) * alpha + f32::from(background[channel]) * (1.0 - alpha))
                .round()
                .clamp(0.0, 255.0) as u8
        };
        *pixel = Rgba([blend(0), blend(1), blend(2), 255]);
    }
    out
}

fn ai_available() -> bool {
    dux_core::sidecars::resolve(BG_RUNTIME_FILE).is_some() && resolve_bg_model(&BG_MODEL).is_ok()
}

/// Fondo blanco liso con un disco rojo antialiasado (sujeto claro para la IA).
fn synthetic_disc_png(path: &std::path::Path, width: u32, height: u32, radius: f32) {
    let bg = [252u8, 252, 252];
    let fg = [214u8, 44, 44];
    let pixels = render_pixels(width, height, |x, y| {
        let coverage = coverage_disc(x, y, width as f32 / 2.0, height as f32 / 2.0, radius);
        let color = blend_rgb(bg, fg, coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(path, width, height, &pixels);
}

#[test]
fn eliminar_fondo_ia_recorta_sujeto_y_devuelve_png_rgba() {
    if !ai_available() {
        eprintln!("se omite: faltan onnxruntime.dll o el modelo de IA");
        return;
    }
    let dir = temp_dir("bg-ia-sintetico");
    let png = dir.path().join("circulo.png");
    let (width, height) = (256u32, 256u32);
    synthetic_disc_png(&png, width, height, 70.0);

    let start = std::time::Instant::now();
    // Sin campo `method` y sin color: modo IA por defecto.
    let result = run(&RemoveBackground, tool_input(&png)).unwrap();
    let elapsed = start.elapsed();
    let out = dir.path().join("circulo-sin-fondo.png");
    assert_eq!(result.files, vec![out.clone()]);
    let image = load_rgba(&out);
    assert_eq!(image.dimensions(), (width, height));
    for (x, y) in [
        (0, 0),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        assert!(
            image.get_pixel(x, y).0[3] <= 8,
            "esquina ({x},{y}) debería ser transparente: {:?}",
            image.get_pixel(x, y).0
        );
    }
    assert!(
        image.get_pixel(width / 2, height / 2).0[3] >= 245,
        "centro opaco: {:?}",
        image.get_pixel(width / 2, height / 2).0
    );
    let center = image.get_pixel(width / 2, height / 2).0;
    assert!(
        center[0] > 170 && center[1] < 90 && center[2] < 90,
        "el color del sujeto se conserva: {center:?}"
    );
    let soft = image
        .pixels()
        .filter(|pixel| pixel[3] > 0 && pixel[3] < 255)
        .count();
    assert!(
        soft >= 20,
        "borde suave con alfa intermedio: {soft} píxeles"
    );

    match result.view.as_ref().expect("vista de fondo") {
        ResultView::KeyValues(view) => {
            let rows = &view.groups[0].rows;
            let auto_label = tr("tools.image.remove_background.opt.auto", "Automático (IA)");
            assert!(rows.iter().any(|row| {
                row.key == tr("tools.image.remove_background.out.method", "Método")
                    && row.value == auto_label
            }));
            assert!(rows.iter().any(|row| {
                row.key == tr("tools.image.remove_background.out.model", "Modelo")
                    && row.value == "isnet-general-use"
                    && row.mono
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.dimensions") && row.value == "256×256 px"
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.format") && row.value == "PNG"
            }));
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }
    let text = result.text.unwrap();
    assert!(
        text.contains(&tr(
            "tools.image.remove_background.opt.auto",
            "Automático (IA)"
        )),
        "texto: {text}"
    );
    assert!(text.contains("isnet-general-use"), "texto: {text}");
    println!(
        "IA 256x256 sintético: {:.0} ms",
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
fn eliminar_fondo_ia_supera_degradado_y_textura() {
    if !ai_available() {
        eprintln!("se omite: faltan onnxruntime.dll o el modelo de IA");
        return;
    }
    let dir = temp_dir("bg-ia-fondos");
    let (width, height) = (240u32, 160u32);
    let fg = [214u8, 44, 44];

    // Degradado vertical suave detrás de un disco rojo.
    let degradado = dir.path().join("degradado.png");
    let pixels = render_pixels(width, height, |x, y| {
        let coverage = coverage_disc(x, y, 120.0, 80.0, 44.0);
        let t = y as f32 / (height - 1) as f32;
        let fondo = blend_rgb([250, 244, 232], [52, 84, 150], t);
        let color = blend_rgb(fondo, fg, coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(&degradado, width, height, &pixels);
    let result = run(&RemoveBackground, tool_input(&degradado)).unwrap();
    let image = load_rgba(&result.files[0]);
    for (x, y) in [
        (0, 0),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        assert!(
            image.get_pixel(x, y).0[3] <= 12,
            "degradado: esquina ({x},{y}) transparente, alfa {}",
            image.get_pixel(x, y).0[3]
        );
    }
    assert!(
        image.get_pixel(120, 80).0[3] >= 245,
        "degradado: centro opaco"
    );

    // Tablero de colores fuertes con ruido: el relleno por color no puede seguirlo.
    let textura = dir.path().join("textura.png");
    let tiles = [
        [228u8, 60, 48],
        [40, 96, 196],
        [240, 200, 48],
        [60, 160, 90],
    ];
    let pixels = render_pixels(width, height, |x, y| {
        let coverage = coverage_disc(x, y, 120.0, 80.0, 44.0);
        let tile = (((x / 12) % 2) + ((y / 12) % 2) * 2) as usize;
        let base = tiles[tile];
        let tex = ((x * 7 + y * 13) % 19) as i32 - 9;
        let fondo = [
            (i32::from(base[0]) + tex).clamp(0, 255) as u8,
            (i32::from(base[1]) + tex).clamp(0, 255) as u8,
            (i32::from(base[2]) + tex).clamp(0, 255) as u8,
        ];
        let color = blend_rgb(fondo, [250, 150, 30], coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(&textura, width, height, &pixels);
    let result = run(&RemoveBackground, tool_input(&textura)).unwrap();
    let image = load_rgba(&result.files[0]);
    for (x, y) in [
        (0, 0),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        assert!(
            image.get_pixel(x, y).0[3] <= 12,
            "textura: esquina ({x},{y}) transparente, alfa {}",
            image.get_pixel(x, y).0[3]
        );
    }
    assert!(
        image.get_pixel(120, 80).0[3] >= 245,
        "textura: centro opaco"
    );

    // El modo por color no puede con el tablero: las esquinas siguen opacas.
    let color = run(
        &RemoveBackground,
        tool_input(&textura)
            .with("method", "color")
            .with("tolerance", "15")
            .with("feather", "false"),
    )
    .unwrap();
    let color_image = load_rgba(&color.files[0]);
    assert_eq!(
        color_image.get_pixel(0, 0).0[3],
        255,
        "el relleno por color debería fallar en un tablero texturado"
    );
}

#[test]
fn eliminar_fondo_metodo_y_compatibilidad() {
    // Descriptor: método con dos opciones y `auto` por defecto.
    let descriptor = RemoveBackground.descriptor();
    let method = descriptor
        .fields
        .iter()
        .find(|field| field.key == "method")
        .expect("campo method");
    assert_eq!(method.default, Some("auto"));
    match method.kind {
        FieldKind::Choice(choices) => {
            let values: Vec<&str> = choices.iter().map(|choice| choice.value).collect();
            assert_eq!(values, vec!["auto", "color"]);
        }
        other => panic!("se esperaba Choice, hay {other:?}"),
    }

    let dir = temp_dir("bg-metodo");
    let png = dir.path().join("cuadro.png");
    let (width, height) = (24u32, 24u32);
    let pixels = render_pixels(width, height, |x, y| {
        if (8..16).contains(&x) && (8..16).contains(&y) {
            [220, 30, 30, 255]
        } else {
            [255, 255, 255, 255]
        }
    });
    rgba_png(&png, width, height, &pixels);

    // `method=color` usa color, tolerancia y suavizado, y lo refleja en la vista.
    let color = run(
        &RemoveBackground,
        tool_input(&png)
            .with("method", "color")
            .with("color", "#FFFFFF")
            .with("tolerance", "10")
            .with("feather", "false"),
    )
    .unwrap();
    let image = load_rgba(&color.files[0]);
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    assert_eq!(image.get_pixel(12, 12).0, [220, 30, 30, 255]);
    match color.view.as_ref().expect("vista de color") {
        ResultView::KeyValues(view) => {
            let rows = &view.groups[0].rows;
            assert!(rows.iter().any(|row| {
                row.key == tr("tools.image.remove_background.out.method", "Método")
                    && row.value == tr("tools.image.remove_background.opt.color", "Por color")
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.remove_background.out.background")
                    && row.value == "#FFFFFF"
            }));
            assert!(
                !rows.iter().any(|row| {
                    row.key == tr("tools.image.remove_background.out.model", "Modelo")
                }),
                "el modo color no muestra modelo de IA"
            );
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }

    // Compatibilidad: sin `method`, un color manual sigue usando el modo por color.
    let legacy = run(
        &RemoveBackground,
        tool_input(&png)
            .with("color", "#FFFFFF")
            .with("tolerance", "10")
            .with("feather", "false")
            .with("output", path_text(&dir.path().join("legacy.png"))),
    )
    .unwrap();
    let image = load_rgba(&legacy.files[0]);
    assert_eq!(image.get_pixel(0, 0).0[3], 0);
    assert_eq!(image.get_pixel(12, 12).0, [220, 30, 30, 255]);
    let legacy_text = legacy.text.unwrap();
    assert!(
        legacy_text.contains(&tr("tools.image.remove_background.opt.color", "Por color")),
        "texto: {legacy_text}"
    );

    // `method=auto` ignora un color manual y usa la IA.
    if ai_available() {
        let ai = run(
            &RemoveBackground,
            tool_input(&png)
                .with("method", "auto")
                .with("color", "#FFFFFF")
                .with("output", path_text(&dir.path().join("auto.png"))),
        )
        .unwrap();
        let text = ai.text.clone().unwrap();
        assert!(
            text.contains(&tr(
                "tools.image.remove_background.opt.auto",
                "Automático (IA)"
            )),
            "texto: {text}"
        );
        assert!(text.contains("isnet-general-use"), "texto: {text}");
        let image = load_rgba(&ai.files[0]);
        assert!(
            image.get_pixel(0, 0).0[3] <= 12,
            "auto: esquina transparente con IA, alfa {}",
            image.get_pixel(0, 0).0[3]
        );
    }

    // Entradas inválidas: método desconocido, salida no PNG, sobrescribir la entrada.
    assert!(matches!(
        run(&RemoveBackground, tool_input(&png).with("method", "magia")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &RemoveBackground,
            tool_input(&png)
                .with("method", "auto")
                .with("output", path_text(&dir.path().join("salida.jpg")))
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &RemoveBackground,
            tool_input(&png)
                .with("method", "auto")
                .with("output", path_text(&png))
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &RemoveBackground,
            tool_input(&dir.path().join("no-existe.png"))
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn eliminar_fondo_ia_errores_claros_sin_runtime_ni_modelo() {
    let dir = temp_dir("bg-ia-errores");
    let missing_runtime = dir.path().join("no-existe-onnxruntime.dll");
    let missing_model = dir.path().join("no-existe-modelo.onnx");

    // Sin motor: error claro, sin pánico (aunque tampoco exista el modelo).
    let error = load_bg_session(&missing_runtime, &missing_model, BG_MODEL)
        .err()
        .expect("debe fallar sin motor");
    assert!(
        error.contains("ONNX Runtime") && error.contains("no se encontró"),
        "error: {error}"
    );
    let tool_error = ToolError::failed(error);
    assert!(tool_error.to_string().contains("ONNX Runtime"));

    // Con un archivo de motor presente pero sin modelo: error claro que nombra el modelo
    // (se comprueba antes de cargar la DLL, así que no hace falta un motor real).
    let dummy_runtime = dir.path().join("onnxruntime.dll");
    fs::write(&dummy_runtime, b"no es una dll").unwrap();
    let error = load_bg_session(&dummy_runtime, &missing_model, BG_MODEL)
        .err()
        .expect("debe fallar sin modelo");
    assert!(
        error.contains("modelo de IA") && error.contains("isnet-general-use.onnx"),
        "error: {error}"
    );
}

/// Genera un disco rojo sobre blanco sin antialias (rápido para imágenes grandes).
fn synthetic_disc_fast_png(path: &std::path::Path, width: u32, height: u32) {
    let mut image = RgbaImage::from_pixel(width, height, Rgba([252, 252, 252, 255]));
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0;
    let radius = width.min(height) as f32 * 0.32;
    let radius_sq = radius * radius;
    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            if dx * dx + dy * dy <= radius_sq {
                image.put_pixel(x, y, Rgba([214, 44, 44, 255]));
            }
        }
    }
    image.save(path).unwrap();
}

/// Mide el tiempo del eliminador con IA en imágenes grandes y modelos ya cargados.
/// Se ejecuta a mano: `cargo test -p dux-tools rendimiento_remove_background_ia -- --ignored --nocapture`.
#[test]
#[ignore]
fn rendimiento_remove_background_ia() {
    if !ai_available() {
        eprintln!("se omite: faltan onnxruntime.dll o el modelo de IA");
        return;
    }
    let dir = temp_dir("bg-ia-rendimiento");
    // Calienta la carga del modelo (no cuenta en las mediciones).
    let warm = dir.path().join("calentamiento.png");
    synthetic_disc_fast_png(&warm, 64, 64);
    run(&RemoveBackground, tool_input(&warm)).unwrap();

    for (width, height) in [(1920u32, 1080u32), (2000, 2000), (4000, 3000)] {
        let png = dir.path().join(format!("grande-{width}x{height}.png"));
        synthetic_disc_fast_png(&png, width, height);
        let start = std::time::Instant::now();
        let result = run(&RemoveBackground, tool_input(&png)).unwrap();
        let total = start.elapsed();
        let start = std::time::Instant::now();
        let original = load_rgba(&png);
        let mask = {
            let shared = ai_session().unwrap();
            let mut session = shared
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            predict_background_mask(&mut session, &shared.spec, &original).unwrap()
        };
        let inference = start.elapsed();
        let corner = mask.get_pixel(0, 0).0[0];
        let center = mask.get_pixel(width / 2, height / 2).0[0];
        println!(
            "{width}x{height}: total herramienta {:.0} ms | máscara+inferencia {:.0} ms | esquina {corner} centro {center} | {}",
            total.as_secs_f64() * 1000.0,
            inference.as_secs_f64() * 1000.0,
            result.files[0].display()
        );
    }
}

/// Genera las capturas de la ronda en `capturas-bg-r24` (original, resultado RGBA y
/// composiciones sobre tablero y fondo oscuro). Se ejecuta a mano:
/// `cargo test -p dux-tools capturas_remove_background_ia -- --ignored --nocapture`.
#[test]
#[ignore]
fn capturas_remove_background_ia() {
    const CAPTURE_DIR: &str = r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-bg-r24";
    if !ai_available() {
        eprintln!("se omite: faltan onnxruntime.dll o el modelo de IA");
        return;
    }
    fs::create_dir_all(CAPTURE_DIR).unwrap();
    let dir = temp_dir("capturas-bg-r24");

    // Fondos sintéticos que el relleno por color no resuelve: degradado y textura.
    let (width, height) = (480u32, 320u32);
    let degradado = std::path::Path::new(CAPTURE_DIR).join("original-degradado.png");
    let pixels = render_pixels(width, height, |x, y| {
        let coverage = coverage_disc(x, y, 240.0, 160.0, 86.0);
        let t = y as f32 / (height - 1) as f32;
        let fondo = blend_rgb([250, 242, 226], [44, 78, 150], t);
        let color = blend_rgb(fondo, [230, 120, 30], coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(&degradado, width, height, &pixels);

    let textura = std::path::Path::new(CAPTURE_DIR).join("original-textura.png");
    let tiles = [
        [228u8, 60, 48],
        [40, 96, 196],
        [240, 200, 48],
        [60, 160, 90],
    ];
    let pixels = render_pixels(width, height, |x, y| {
        let coverage = coverage_disc(x, y, 240.0, 160.0, 86.0);
        let tile = (((x / 20) % 2) + ((y / 20) % 2) * 2) as usize;
        let base = tiles[tile];
        let tex = ((x * 7 + y * 13) % 23) as i32 - 11;
        let fondo = [
            (i32::from(base[0]) + tex).clamp(0, 255) as u8,
            (i32::from(base[1]) + tex).clamp(0, 255) as u8,
            (i32::from(base[2]) + tex).clamp(0, 255) as u8,
        ];
        let color = blend_rgb(fondo, [30, 40, 90], coverage);
        [color[0], color[1], color[2], 255]
    });
    rgba_png(&textura, width, height, &pixels);

    let mut originals: Vec<PathBuf> = fs::read_dir(CAPTURE_DIR)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let name = path.file_name()?.to_str()?;
            (name.starts_with("original-") && path.is_file()).then_some(path)
        })
        .collect();
    originals.sort();
    for original in originals {
        let stem = original
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .trim_start_matches("original-")
            .to_string();
        let output = dir.path().join(format!("{stem}.png"));
        let start = std::time::Instant::now();
        let result = run(
            &RemoveBackground,
            ToolInput::new()
                .with("file", path_text(&original))
                .with("method", "auto")
                .with("output", path_text(&output)),
        )
        .unwrap();
        let elapsed = start.elapsed();
        let cutout = load_rgba(&result.files[0]);
        let name =
            |suffix: &str| std::path::Path::new(CAPTURE_DIR).join(format!("{stem}-{suffix}.png"));
        fs::copy(&result.files[0], name("resultado")).unwrap();
        checker_composite(&cutout, 16)
            .save(name("tablero"))
            .unwrap();
        solid_composite(&cutout, [20, 22, 28])
            .save(name("oscuro"))
            .unwrap();
        let total = (cutout.width() * cutout.height()) as usize;
        let transparent = cutout.pixels().filter(|pixel| pixel[3] == 0).count();
        let soft = cutout
            .pixels()
            .filter(|pixel| pixel[3] > 0 && pixel[3] < 255)
            .count();
        println!(
            "{stem}: {}x{} en {:.0} ms | alfa 0 {:.1}% suave {:.1}%",
            cutout.width(),
            cutout.height(),
            elapsed.as_secs_f64() * 1000.0,
            100.0 * transparent as f64 / total as f64,
            100.0 * soft as f64 / total as f64
        );
    }
}
