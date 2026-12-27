use super::*;
use crate::SimpleContext;
use crate::image::test_util::{
    gradient_jpeg, gradient_png, load_rgba, path_text, rgba_png, run, temp_dir,
};
use dux_contracts::result::{FileItemView, ResultView, StatItem};
use dux_contracts::tool::Tool;
use image::GenericImageView;

fn tool_input(path: &Path) -> ToolInput {
    ToolInput::new().with("file", path_text(path))
}

fn view_items(output: &ToolOutput) -> Vec<FileItemView> {
    match output.view.as_ref() {
        Some(ResultView::Files(view)) => {
            assert_eq!(view.folder, None);
            view.items.clone()
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
}

fn stat_items(output: &ToolOutput) -> Vec<StatItem> {
    match output.view.as_ref() {
        Some(ResultView::Stats(view)) => view.items.clone(),
        other => panic!("se esperaba vista Stats, hay {other:?}"),
    }
}

#[test]
fn convertir_a_jpg_webp_gif_y_png() {
    let dir = temp_dir("convert");
    let png = dir.path().join("foto.png");
    gradient_png(&png, 40, 30);
    let original_size = fs::metadata(&png).unwrap().len();

    let result = run(
        &Convert,
        tool_input(&png).with("format", "jpg").with("quality", "80"),
    )
    .unwrap();
    let jpg = dir.path().join("foto.jpg");
    assert_eq!(result.files, vec![jpg.clone()]);
    let stats = stat_items(&result);
    assert_eq!(stats.len(), 3);
    assert!(stats[0].hero);
    assert_eq!(stats[0].label, t("tools.image.compress.out.after"));
    assert_eq!(
        stats[0].value,
        human_bytes(fs::metadata(&jpg).unwrap().len())
    );
    assert_eq!(stats[0].detail.as_deref(), Some("PNG → JPEG · 40×30 px"));
    assert_eq!(stats[1].label, t("tools.image.compress.out.before"));
    assert_eq!(stats[1].value, human_bytes(original_size));
    assert_eq!(stats[1].detail.as_deref(), Some("PNG · 40×30 px"));
    assert!(!stats[1].hero);
    assert_eq!(stats[2].label, t("tools.image.exif_view.out.format"));
    assert_eq!(stats[2].value, "JPEG");
    assert_eq!(
        stats[2].detail.as_deref(),
        Some(format!("{}: 80", t("tools.image.convert.field.quality")).as_str())
    );
    assert!(!stats[2].hero);
    let decoded = image::open(&jpg).unwrap();
    assert_eq!(decoded.dimensions(), (40, 30));

    let result = run(
        &Convert,
        tool_input(&png)
            .with("format", "webp")
            .with("quality", "70"),
    )
    .unwrap();
    let webp = dir.path().join("foto.webp");
    assert_eq!(result.files, vec![webp.clone()]);
    let bytes = fs::read(&webp).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP");
    assert_eq!(image::open(&webp).unwrap().dimensions(), (40, 30));

    let gif = run(&Convert, tool_input(&png).with("format", "gif")).unwrap();
    assert_eq!(gif.files, vec![dir.path().join("foto.gif")]);

    // Mismo formato por defecto: se añade sufijo para no pisar la entrada.
    let same = run(&Convert, tool_input(&png).with("format", "png")).unwrap();
    assert_eq!(same.files, vec![dir.path().join("foto-convertido.png")]);

    // Salida explícita sin extensión: se añade la del formato.
    let custom = run(
        &Convert,
        tool_input(&png)
            .with("format", "bmp")
            .with("output", path_text(&dir.path().join("copia"))),
    )
    .unwrap();
    assert_eq!(custom.files, vec![dir.path().join("copia.bmp")]);
}

#[test]
fn convertir_errores_de_entrada() {
    let dir = temp_dir("convert-errores");
    let png = dir.path().join("foto.png");
    gradient_png(&png, 8, 8);
    assert!(matches!(
        run(&Convert, tool_input(&png).with("format", "avif")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &Convert,
            tool_input(&png).with("format", "jpg").with("quality", "0")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &Convert,
            tool_input(&png)
                .with("format", "jpg")
                .with("quality", "101")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Convert, ToolInput::new().with("format", "png")),
        Err(ToolError::Invalid(_))
    ));
    let missing = dir.path().join("no-existe.png");
    assert!(matches!(
        run(&Convert, tool_input(&missing)),
        Err(ToolError::Invalid(_))
    ));
    let fake = dir.path().join("falso.png");
    fs::write(&fake, b"esto no es una imagen").unwrap();
    assert!(matches!(
        run(&Convert, tool_input(&fake)),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn comprimir_jpg_png_y_errores() {
    let dir = temp_dir("compress");
    let jpg = dir.path().join("grande.jpg");
    gradient_jpeg(&jpg, 160, 120, 96);
    let before = fs::metadata(&jpg).unwrap().len();
    let result = run(&Compress, tool_input(&jpg).with("quality", "30")).unwrap();
    let compressed = dir.path().join("grande-comprimido.jpg");
    assert_eq!(result.files, vec![compressed.clone()]);
    let after = fs::metadata(&compressed).unwrap().len();
    assert!(after < before, "jpg comprimido: {after} < {before}");
    let expected_percent = (before as i64 - after as i64) as f64 * 100.0 / before as f64;
    match result.view.as_ref().expect("vista de compresión") {
        ResultView::Stats(stats) => {
            assert_eq!(stats.items.len(), 3);
            assert!(stats.items[0].hero);
            assert_eq!(stats.items[0].label, t("tools.image.compress.out.saved"));
            assert_eq!(stats.items[0].value, format!("{expected_percent:.1}"));
            assert_eq!(stats.items[0].unit.as_deref(), Some("%"));
            assert_eq!(stats.items[1].label, t("tools.image.compress.out.before"));
            assert_eq!(stats.items[1].value, human_bytes(before));
            assert!(!stats.items[1].hero);
            assert_eq!(stats.items[2].label, t("tools.image.compress.out.after"));
            assert_eq!(stats.items[2].value, human_bytes(after));
            assert!(!stats.items[2].hero);
        }
        other => panic!("se esperaba vista Stats, hay {other:?}"),
    }
    let text = result.text.unwrap();
    assert!(text.contains(&t("tools.image.compress.out.before")));
    assert!(text.contains(&t("tools.image.compress.out.after")));
    assert!(text.contains(&t("tools.image.compress.out.saved")));
    assert_eq!(image::open(&compressed).unwrap().dimensions(), (160, 120));

    // PNG sin pérdida: nivel por defecto y salida junto al original.
    let png = dir.path().join("grafico.png");
    gradient_png(&png, 64, 48);
    let result = run(&Compress, tool_input(&png)).unwrap();
    let optimized = dir.path().join("grafico-comprimido.png");
    assert_eq!(result.files, vec![optimized.clone()]);
    assert_eq!(image::open(&optimized).unwrap().dimensions(), (64, 48));
    let level_ok = run(&Compress, tool_input(&png).with("quality", "0")).unwrap();
    assert!(dir.path().join("grafico-comprimido.png").exists());
    assert_eq!(level_ok.files.len(), 1);
    assert!(matches!(
        run(&Compress, tool_input(&png).with("quality", "7")),
        Err(ToolError::Invalid(_))
    ));

    // WebP con pérdida.
    let webp = dir.path().join("foto.webp");
    gradient_png(&png, 40, 40);
    run(
        &Convert,
        tool_input(&png)
            .with("format", "webp")
            .with("output", path_text(&webp)),
    )
    .unwrap();
    let compressed_webp = run(&Compress, tool_input(&webp).with("quality", "40")).unwrap();
    assert_eq!(
        compressed_webp.files,
        vec![dir.path().join("foto-comprimido.webp")]
    );
    assert_eq!(
        image::open(dir.path().join("foto-comprimido.webp"))
            .unwrap()
            .dimensions(),
        (40, 40)
    );

    assert!(matches!(
        run(&Compress, tool_input(&jpg).with("quality", "0")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Compress, tool_input(&jpg).with("quality", "101")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Compress, tool_input(&dir.path().join("falta.jpg"))),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn redimensionar_con_y_sin_proporcion() {
    let dir = temp_dir("resize");
    let png = dir.path().join("foto.png");
    gradient_png(&png, 80, 40);

    let only_width = run(&Resize, tool_input(&png).with("width", "40")).unwrap();
    let out = dir.path().join("foto-redimensionado.png");
    assert_eq!(only_width.files, vec![out.clone()]);
    let stats = stat_items(&only_width);
    assert_eq!(stats.len(), 3);
    assert!(stats[0].hero);
    assert_eq!(stats[0].label, t("tools.image.exif_view.out.dimensions"));
    assert_eq!(stats[0].value, "40×20");
    assert_eq!(stats[0].unit.as_deref(), Some("px"));
    assert_eq!(stats[0].detail.as_deref(), Some("80×40 px → 40×20 px"));
    assert_eq!(stats[1].label, t("tools.image.compress.out.before"));
    assert_eq!(stats[1].value, "80×40");
    assert_eq!(stats[1].unit.as_deref(), Some("px"));
    assert_eq!(stats[1].detail.as_deref(), Some("PNG"));
    assert_eq!(stats[2].label, t("tools.image.resize.field.filter"));
    assert_eq!(stats[2].value, t("tools.image.resize.opt.lanczos3"));
    assert_eq!(image::open(&out).unwrap().dimensions(), (40, 20));

    let only_height = run(
        &Resize,
        tool_input(&png)
            .with("height", "10")
            .with("output", path_text(&dir.path().join("alto.png"))),
    )
    .unwrap();
    assert_eq!(only_height.files, vec![dir.path().join("alto.png")]);
    assert_eq!(
        image::open(dir.path().join("alto.png"))
            .unwrap()
            .dimensions(),
        (20, 10)
    );

    let both = run(
        &Resize,
        tool_input(&png)
            .with("width", "30")
            .with("height", "50")
            .with("filter", "nearest")
            .with("output", path_text(&dir.path().join("exacto.png"))),
    )
    .unwrap();
    assert_eq!(both.files, vec![dir.path().join("exacto.png")]);
    assert_eq!(
        image::open(dir.path().join("exacto.png"))
            .unwrap()
            .dimensions(),
        (30, 50)
    );

    for input in [
        tool_input(&png),
        tool_input(&png).with("width", "0"),
        tool_input(&png).with("height", "-3"),
        tool_input(&png)
            .with("width", "40")
            .with("filter", "bicubic"),
        tool_input(&png).with("width", "abc"),
    ] {
        assert!(
            matches!(run(&Resize, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
    assert!(matches!(
        run(
            &Resize,
            tool_input(&dir.path().join("no.png")).with("width", "10")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn redimensionar_conserva_el_color_de_una_imagen_solida() {
    let dir = temp_dir("resize-solida");
    let png = dir.path().join("rojo.png");
    rgba_png(&png, 12, 12, &[[220, 30, 40, 255]; 144]);
    for filter in ["nearest", "lanczos3", "triangle"] {
        let out = dir.path().join(format!("rojo-{filter}.png"));
        run(
            &Resize,
            tool_input(&png)
                .with("width", "6")
                .with("height", "6")
                .with("filter", filter)
                .with("output", path_text(&out)),
        )
        .unwrap();
        let resized = load_rgba(&out);
        assert_eq!((resized.width(), resized.height()), (6, 6));
        for pixel in resized.pixels() {
            assert_eq!(pixel.0, [220, 30, 40, 255], "filtro {filter}");
        }
    }
}

#[test]
fn recortar_y_validar_limites() {
    let dir = temp_dir("crop");
    let png = dir.path().join("foto.png");
    let mut pixels = Vec::new();
    for y in 0..4u8 {
        for x in 0..4u8 {
            pixels.push([x * 10, y * 10, 0, 255]);
        }
    }
    rgba_png(&png, 4, 4, &pixels);
    let result = run(
        &Crop,
        tool_input(&png)
            .with("x", "1")
            .with("y", "1")
            .with("width", "2")
            .with("height", "2"),
    )
    .unwrap();
    let out = dir.path().join("foto-recortado.png");
    assert_eq!(result.files, vec![out.clone()]);
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "foto-recortado.png");
    assert!(items[0].detail.contains("PNG"));
    assert!(items[0].detail.ends_with("2×2"));
    let cropped = load_rgba(&out);
    assert_eq!((cropped.width(), cropped.height()), (2, 2));
    assert_eq!(cropped.get_pixel(0, 0).0, [10, 10, 0, 255]);
    assert_eq!(cropped.get_pixel(1, 1).0, [20, 20, 0, 255]);

    let base = || {
        tool_input(&png)
            .with("x", "0")
            .with("y", "0")
            .with("width", "4")
            .with("height", "4")
    };
    // Justo en el borde superior izquierdo cabe entero.
    assert!(run(&Crop, base()).is_ok());
    let cases = [
        base().with("x", "3").with("width", "2"),
        base().with("y", "3").with("height", "2"),
        base().with("height", "5"),
        base().with("x", "-1"),
        base().with("width", "0"),
        base().with("height", "-2"),
        base().with("x", "abc"),
        tool_input(&png).with("x", "0"),
    ];
    for input in cases {
        assert!(
            matches!(run(&Crop, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
    let error = run(&Crop, base().with("width", "9")).unwrap_err();
    assert!(
        matches!(error, ToolError::Invalid(message) if message.contains("se sale de la imagen"))
    );
    assert!(matches!(
        run(
            &Crop,
            tool_input(&dir.path().join("no.png"))
                .with("x", "0")
                .with("y", "0")
                .with("width", "1")
                .with("height", "1")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn lote_por_carpeta_y_por_lista() {
    let dir = temp_dir("batch");
    let folder = dir.path().join("lote");
    fs::create_dir_all(&folder).unwrap();
    gradient_png(&folder.join("b.png"), 20, 10);
    gradient_png(&folder.join("a.png"), 16, 12);
    fs::write(folder.join("nota.txt"), b"no es imagen").unwrap();

    let result = run(
        &BatchConvert,
        ToolInput::new()
            .with("folder", path_text(&folder))
            .with("format", "jpg"),
    )
    .unwrap();
    let converted = folder.join("convertidos");
    assert_eq!(
        result.files,
        vec![converted.join("a.jpg"), converted.join("b.jpg")]
    );
    assert_eq!(result.folder, Some(converted.clone()));
    let items = view_items(&result);
    assert_eq!(
        items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        vec!["a.jpg", "b.jpg"]
    );
    assert!(items.iter().all(|item| item.detail.contains("JPEG")));
    assert!(items[0].detail.contains("16×12 px"));
    assert!(items[1].detail.contains("20×10 px"));
    assert!(items.iter().all(|item| item.glyph.is_none()));
    for (item, path) in items.iter().zip(result.files.iter()) {
        assert!(
            item.detail
                .contains(&human_bytes(fs::metadata(path).unwrap().len()))
        );
    }
    assert_eq!(
        image::open(converted.join("a.jpg")).unwrap().dimensions(),
        (16, 12)
    );
    let text = result.text.unwrap();
    assert!(text.contains(&format!(
        "{}: 2",
        t("tools.image.batch_convert.out.converted")
    )));
    assert!(text.contains(&format!("{}: 0", t("tools.image.batch_convert.out.failed"))));

    // Lista explícita (un archivo por línea) con carpeta de salida propia.
    let salida = dir.path().join("salida");
    let list = format!(
        "{}\n{}\n",
        path_text(&folder.join("a.png")),
        path_text(&folder.join("b.png"))
    );
    let result = run(
        &BatchConvert,
        ToolInput::new()
            .with("files", list)
            .with("format", "webp")
            .with("quality", "60")
            .with("output_folder", path_text(&salida)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 2);
    assert!(salida.join("a.webp").exists() && salida.join("b.webp").exists());
    assert_eq!(result.folder, Some(salida.clone()));
}

#[test]
fn lote_progreso_errores_y_cancelacion() {
    let dir = temp_dir("batch-extra");
    let good = dir.path().join("buena.png");
    gradient_png(&good, 12, 12);
    let bad = dir.path().join("mala.png");
    fs::write(&bad, "contenido inválido").unwrap();
    let out = dir.path().join("out");
    let list = format!("{}\n{}", path_text(&good), path_text(&bad));
    let input = ToolInput::new()
        .with("files", list)
        .with("format", "jpg")
        .with("output_folder", path_text(&out));
    let ctx = SimpleContext::new(dir.path());
    let output = BatchConvert.run(&input, &ctx).unwrap();
    assert_eq!(output.files, vec![out.join("buena.jpg")]);
    let items = view_items(&output);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "buena.jpg");
    assert!(items[0].detail.contains("JPEG"));
    assert!(!out.join("mala.jpg").exists());
    let text = output.text.unwrap();
    assert!(text.contains(&format!(
        "{}: 1",
        t("tools.image.batch_convert.out.converted")
    )));
    assert!(text.contains(&format!("{}: 1", t("tools.image.batch_convert.out.failed"))));
    assert!(text.contains("mala.png"));
    let events = ctx.events();
    assert!(events.len() >= 2);
    assert_eq!(events.last().unwrap().fraction, Some(1.0));

    // Pre-cancelado: no se crea nada.
    let out_cancel = dir.path().join("cancelado");
    let input_cancel = ToolInput::new()
        .with("files", path_text(&good))
        .with("format", "jpg")
        .with("output_folder", path_text(&out_cancel));
    let ctx = SimpleContext::new(dir.path());
    ctx.cancel_token().cancel();
    assert!(matches!(
        BatchConvert.run(&input_cancel, &ctx),
        Err(ToolError::Cancelled)
    ));
    assert!(!out_cancel.join("buena.jpg").exists());

    // Entradas inválidas.
    let empty = dir.path().join("vacia");
    fs::create_dir_all(&empty).unwrap();
    fs::write(empty.join("uno.txt"), b"x").unwrap();
    for input in [
        ToolInput::new().with("format", "jpg"),
        ToolInput::new()
            .with("files", path_text(&good))
            .with("folder", path_text(dir.path()))
            .with("format", "jpg"),
        ToolInput::new()
            .with("folder", path_text(&empty))
            .with("format", "jpg"),
        ToolInput::new()
            .with("files", path_text(&good))
            .with("format", "heic"),
        ToolInput::new()
            .with("files", path_text(&good))
            .with("format", "jpg")
            .with("quality", "150"),
        ToolInput::new()
            .with("folder", path_text(&dir.path().join("no-existe")))
            .with("format", "jpg"),
    ] {
        assert!(
            matches!(run(&BatchConvert, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
}
