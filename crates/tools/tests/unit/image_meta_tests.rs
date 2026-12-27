use super::*;
use crate::image::ImgFormat;
use crate::image::test_util::{
    gradient_jpeg, gradient_png, gradient_rgb, path_text, rgba_png, run, save_webp, temp_dir,
};
use dux_contracts::result::ResultView;
use image::{DynamicImage, GenericImageView};
use img_parts::png::PngChunk;

fn tool_input(path: &Path) -> ToolInput {
    ToolInput::new().with("file", path_text(path))
}

fn tiff_with_make(make: &str) -> Vec<u8> {
    let mut text = make.as_bytes().to_vec();
    text.push(0);
    let mut data = Vec::new();
    data.extend_from_slice(b"II*\0");
    data.extend_from_slice(&8u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&0x010Fu16.to_le_bytes()); // Make
    data.extend_from_slice(&2u16.to_le_bytes()); // ASCII
    data.extend_from_slice(&(text.len() as u32).to_le_bytes());
    data.extend_from_slice(&26u32.to_le_bytes()); // offset de los datos
    data.extend_from_slice(&0u32.to_le_bytes()); // siguiente IFD
    data.extend_from_slice(&text);
    data
}

fn jpeg_with_exif(path: &Path, make: &str) {
    gradient_jpeg(path, 24, 16, 80);
    let base = fs::read(path).unwrap();
    let mut jpeg = Jpeg::from_bytes(Bytes::from(base)).unwrap();
    jpeg.set_exif(Some(Bytes::from(tiff_with_make(make))));
    fs::write(path, jpeg.encoder().bytes()).unwrap();
}

#[test]
fn selector_de_color_por_pixel() {
    let dir = temp_dir("pick");
    let png = dir.path().join("pixeles.png");
    let pixels = vec![
        [255, 0, 0, 255],
        [0, 128, 255, 255],
        [10, 20, 30, 255],
        [255, 255, 255, 255],
    ];
    rgba_png(&png, 2, 2, &pixels);
    let result = run(&PickColor, tool_input(&png).with("x", "1").with("y", "0")).unwrap();
    match result.view.as_ref().expect("vista de color") {
        ResultView::Color(color) => {
            assert_eq!((color.red, color.green, color.blue), (0, 128, 255));
            assert_eq!(color.hex, "#0080FF");
            assert_eq!(color.rgb, "rgb(0, 128, 255)");
            assert_eq!(color.hsl.as_deref(), Some("hsl(210, 100%, 50%)"));
            assert_eq!(color.extra.len(), 1);
            assert_eq!(color.extra[0].key, t("tools.image.pick_color.out.position"));
            assert_eq!(color.extra[0].value, "(1, 0)");
            assert!(color.extra[0].mono);
        }
        other => panic!("se esperaba vista Color, hay {other:?}"),
    }
    let out = result.text.unwrap();
    assert_eq!(
        out,
        format!(
            "{}: #0080FF\n{}: rgb(0, 128, 255)",
            t("tools.image.pick_color.out.hex"),
            t("tools.image.pick_color.out.rgb")
        )
    );
    let result = run(&PickColor, tool_input(&png).with("x", "1").with("y", "1")).unwrap();
    match result.view.as_ref().expect("vista de color") {
        ResultView::Color(color) => {
            assert_eq!(color.hex, "#FFFFFF");
            assert_eq!(color.extra[0].value, "(1, 1)");
        }
        other => panic!("se esperaba vista Color, hay {other:?}"),
    }
    let out = result.text.unwrap();
    assert!(out.contains("#FFFFFF"));
    assert!(out.contains("rgb(255, 255, 255)"));

    for input in [
        tool_input(&png).with("x", "2").with("y", "0"),
        tool_input(&png).with("x", "0").with("y", "2"),
        tool_input(&png).with("x", "-1").with("y", "0"),
        tool_input(&png).with("x", "0"),
        tool_input(&png).with("x", "a").with("y", "0"),
        tool_input(&dir.path().join("no.png"))
            .with("x", "0")
            .with("y", "0"),
    ] {
        assert!(
            matches!(run(&PickColor, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
}

#[test]
fn paleta_ordena_por_frecuencia() {
    let dir = temp_dir("palette");
    let png = dir.path().join("colores.png");
    // 4x1: tres rojos y un azul.
    let pixels = vec![
        [255, 0, 0, 255],
        [255, 0, 0, 255],
        [255, 0, 0, 255],
        [0, 0, 255, 255],
    ];
    rgba_png(&png, 4, 1, &pixels);
    // Con 3 colores, K-means separa el azul y los rojos; los dos tonos rojos
    // se fusionan por HEX y suman el 75 %.
    let result = run(&Palette, tool_input(&png).with("colors", "3")).unwrap();
    match result.view.as_ref().expect("vista de paleta") {
        ResultView::Palette(palette) => {
            assert_eq!(palette.title.as_deref(), Some("colores.png"));
            assert_eq!(palette.colors.len(), 2);
            assert_eq!(palette.colors[0].hex, "#FF0000");
            assert_eq!(palette.colors[0].rgb, [255, 0, 0]);
            assert!((palette.colors[0].percent - 75.0).abs() < 0.01);
            assert_eq!(palette.colors[1].hex, "#0000FF");
            assert_eq!(palette.colors[1].rgb, [0, 0, 255]);
            assert!((palette.colors[1].percent - 25.0).abs() < 0.01);
        }
        other => panic!("se esperaba vista Palette, hay {other:?}"),
    }
    let out = result.text.unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("#FF0000 "), "línea: {}", lines[0]);
    assert!(lines[0].ends_with("75.0%"), "línea: {}", lines[0]);
    assert!(lines[1].starts_with("#0000FF "), "línea: {}", lines[1]);
    assert!(lines[1].ends_with("25.0%"), "línea: {}", lines[1]);

    // Empate al 50 %: orden estable por HEX ascendente.
    let empate = dir.path().join("empate.png");
    rgba_png(&empate, 2, 1, &[[0, 0, 255, 255], [255, 0, 0, 255]]);
    let out = run(
        &Palette,
        ToolInput::new()
            .with("file", path_text(&empate))
            .with("colors", "2"),
    )
    .unwrap()
    .text
    .unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("#0000FF "));
    assert!(lines[1].starts_with("#FF0000 "));

    // Un degradado con 8 colores no supera el máximo pedido y suma ~100 %.
    let grad = dir.path().join("grad.png");
    gradient_png(&grad, 64, 32);
    let result = run(&Palette, tool_input(&grad).with("colors", "8")).unwrap();
    match result.view.as_ref().expect("vista de paleta") {
        ResultView::Palette(palette) => {
            assert!(!palette.colors.is_empty() && palette.colors.len() <= 8);
            let sum: f32 = palette.colors.iter().map(|color| color.percent).sum();
            assert!((sum - 100.0).abs() < 0.5, "suma: {sum}");
        }
        other => panic!("se esperaba vista Palette, hay {other:?}"),
    }
    let out = result.text.unwrap();
    let lines: Vec<&str> = out.lines().collect();
    assert!(!lines.is_empty() && lines.len() <= 8);
    let sum: f64 = lines
        .iter()
        .map(|line| {
            line.rsplit(' ')
                .next()
                .unwrap()
                .trim_end_matches('%')
                .parse::<f64>()
                .unwrap()
        })
        .sum();
    assert!((sum - 100.0).abs() < 0.5, "suma: {sum}");
    assert!(
        lines
            .iter()
            .all(|line| line.starts_with('#') && line.contains('%'))
    );

    for input in [
        tool_input(&png).with("colors", "1"),
        tool_input(&png).with("colors", "33"),
        tool_input(&png).with("colors", "ocho"),
        tool_input(&dir.path().join("no.png")),
    ] {
        assert!(
            matches!(run(&Palette, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
}

#[test]
fn visor_exif_lee_etiquetas_y_dimensiones() {
    let dir = temp_dir("exif");
    let jpg = dir.path().join("camara.jpg");
    jpeg_with_exif(&jpg, "DUX Camara");
    let result = run(&ExifView, tool_input(&jpg)).unwrap();
    match result.view.as_ref().expect("vista EXIF") {
        ResultView::KeyValues(view) => {
            assert_eq!(view.groups.len(), 2);
            let general = &view.groups[0];
            assert!(general.rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.format") && row.value == "JPEG" && row.mono
            }));
            assert!(general.rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.dimensions")
                    && row.value == "24×16 px"
                    && row.mono
            }));
            let exif_group = &view.groups[1];
            assert_eq!(exif_group.title, t("tools.image.exif_view.out.exif"));
            assert!(
                exif_group
                    .rows
                    .iter()
                    .any(|row| row.key == "Make" && row.value.contains("DUX Camara"))
            );
            assert!(exif_group.rows.iter().all(|row| row.mono));
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }
    let out = result.text.unwrap();
    assert!(out.contains(&format!("{}: JPEG", t("tools.image.exif_view.out.format"))));
    assert!(out.contains(&format!(
        "{}: 24×16 px",
        t("tools.image.exif_view.out.dimensions")
    )));
    assert!(out.contains(&format!("{}:", t("tools.image.exif_view.out.exif"))));
    assert!(out.contains("Make:"));
    assert!(out.contains("DUX Camara"), "salida: {out}");

    let sin_exif = dir.path().join("normal.png");
    gradient_png(&sin_exif, 10, 6);
    let result = run(&ExifView, tool_input(&sin_exif)).unwrap();
    match result.view.as_ref().expect("vista EXIF") {
        ResultView::KeyValues(view) => {
            assert_eq!(view.groups.len(), 2);
            let exif_group = &view.groups[1];
            assert_eq!(exif_group.title, t("tools.image.exif_view.out.exif"));
            assert_eq!(exif_group.rows.len(), 1);
            assert_eq!(
                exif_group.rows[0].key,
                t("tools.image.exif_view.out.no_exif")
            );
            assert_eq!(exif_group.rows[0].value, "—");
            assert_eq!(view.groups[0].rows[0].value, "PNG");
            assert_eq!(view.groups[0].rows[1].value, "10×6 px");
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }
    let out = result.text.unwrap();
    assert!(out.contains("PNG"));
    assert!(out.contains("10×6 px"));
    assert!(out.contains(&t("tools.image.exif_view.out.no_exif")));

    let falso = dir.path().join("falso.jpg");
    fs::write(&falso, b"no imagen").unwrap();
    assert!(matches!(
        run(&ExifView, tool_input(&falso)),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&ExifView, tool_input(&dir.path().join("no.jpg"))),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn eliminar_metadatos_jpeg_sin_recomprimir() {
    let dir = temp_dir("strip-jpeg");
    let jpg = dir.path().join("con_exif.jpg");
    gradient_jpeg(&jpg, 32, 24, 90);
    let base = fs::read(&jpg).unwrap();
    let mut jpeg = Jpeg::from_bytes(Bytes::from(base)).unwrap();
    jpeg.set_exif(Some(Bytes::from(tiff_with_make("DUX Camara"))));
    let segment = img_parts::jpeg::JpegSegment::new_with_contents(
        markers::APP1,
        Bytes::from_static(b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta/>"),
    );
    let comment = img_parts::jpeg::JpegSegment::new_with_contents(
        markers::COM,
        Bytes::from_static(b"comentario"),
    );
    jpeg.segments_mut().push(segment);
    jpeg.segments_mut().push(comment);
    let with_meta = jpeg.encoder().bytes().to_vec();
    fs::write(&jpg, &with_meta).unwrap();
    assert!(
        exif::Reader::new()
            .read_from_container(&mut BufReader::new(Cursor::new(&with_meta)))
            .is_ok()
    );

    let result = run(
        &StripMetadata,
        tool_input(&jpg).with("output", path_text(&dir.path().join("limpio.jpg"))),
    )
    .unwrap();
    let out = dir.path().join("limpio.jpg");
    assert_eq!(result.files, vec![out.clone()]);
    match result.view.as_ref().expect("vista de metadatos") {
        ResultView::KeyValues(view) => {
            assert_eq!(view.groups.len(), 1);
            let rows = &view.groups[0].rows;
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.format") && row.value == "JPEG" && row.mono
            }));
            assert!(rows.iter().any(|row| {
                row.key == t("tools.image.exif_view.out.dimensions") && row.value == "32×24 px"
            }));
            assert!(
                rows.iter()
                    .any(|row| row.key == t("tools.image.compress.out.before"))
            );
            assert!(
                rows.iter()
                    .any(|row| row.key == t("tools.image.compress.out.after"))
            );
            assert!(
                rows.iter()
                    .any(|row| row.key == t("tools.image.compress.out.saved"))
            );
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }
    let clean = fs::read(&out).unwrap();
    assert!(
        exif::Reader::new()
            .read_from_container(&mut BufReader::new(Cursor::new(&clean)))
            .is_err()
    );
    let parsed = Jpeg::from_bytes(Bytes::from(clean.clone())).unwrap();
    assert!(parsed.segments_by_marker(markers::APP1).next().is_none());
    assert!(parsed.segments_by_marker(markers::COM).next().is_none());
    assert!(parsed.exif().is_none());
    assert!(parsed.icc_profile().is_none());
    // La imagen sigue siendo válida y con los mismos píxeles.
    let original = image::load_from_memory(&fs::read(&jpg).unwrap())
        .unwrap()
        .to_rgba8();
    let stripped = image::load_from_memory(&clean).unwrap().to_rgba8();
    assert_eq!(original.dimensions(), stripped.dimensions());
    assert_eq!(original.as_raw(), stripped.as_raw());

    // Salida por defecto con sufijo.
    let default = run(&StripMetadata, tool_input(&jpg)).unwrap();
    assert_eq!(
        default.files,
        vec![dir.path().join("con_exif-sin-metadatos.jpg")]
    );
    match default.view.as_ref().expect("vista de metadatos") {
        ResultView::KeyValues(view) => {
            assert!(
                view.groups[0]
                    .rows
                    .iter()
                    .any(|row| row.key == t("tools.image.exif_view.out.format")
                        && row.value == "JPEG")
            );
        }
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    }
}

#[test]
fn eliminar_metadatos_png_y_webp_y_errores() {
    let dir = temp_dir("strip-png");
    let png = dir.path().join("grafico.png");
    gradient_png(&png, 16, 12);
    let mut parsed = Png::from_bytes(Bytes::from(fs::read(&png).unwrap())).unwrap();
    parsed.set_exif(Some(Bytes::from(tiff_with_make("DUX"))));
    parsed.chunks_mut().insert(
        1,
        PngChunk::new(*b"tEXt", Bytes::from_static(b"Comment\0hola")),
    );
    fs::write(&png, parsed.encoder().bytes()).unwrap();

    let result = run(&StripMetadata, tool_input(&png)).unwrap();
    let out = dir.path().join("grafico-sin-metadatos.png");
    assert_eq!(result.files, vec![out.clone()]);
    let clean = Png::from_bytes(Bytes::from(fs::read(&out).unwrap())).unwrap();
    assert!(clean.chunk_by_type(*b"eXIf").is_none());
    assert!(clean.chunk_by_type(*b"tEXt").is_none());
    assert_eq!(image::open(&out).unwrap().dimensions(), (16, 12));

    // WebP: quitar EXIF/ICC/XMP manteniendo la imagen.
    let webp = dir.path().join("foto.webp");
    save_webp(&DynamicImage::ImageRgb8(gradient_rgb(16, 12)), &webp, 80);
    let mut w = WebP::from_bytes(Bytes::from(fs::read(&webp).unwrap())).unwrap();
    w.set_exif(Some(Bytes::from(tiff_with_make("DUX"))));
    w.set_icc_profile(Some(Bytes::from_static(b"perfil-falso")));
    fs::write(&webp, w.encoder().bytes()).unwrap();
    let result = run(&StripMetadata, tool_input(&webp)).unwrap();
    let clean_webp = WebP::from_bytes(Bytes::from(fs::read(&result.files[0]).unwrap())).unwrap();
    assert!(!clean_webp.has_chunk(*b"EXIF"));
    assert!(!clean_webp.has_chunk(*b"ICCP"));
    assert!(!clean_webp.has_chunk(*b"XMP "));
    assert_eq!(
        image::open(&result.files[0]).unwrap().dimensions(),
        (16, 12)
    );

    // Cambio de formato al vuelo: PNG con metadatos -> JPEG limpio.
    let converted = run(
        &StripMetadata,
        ToolInput::new()
            .with("file", path_text(&png))
            .with("output", path_text(&dir.path().join("copia.jpg"))),
    )
    .unwrap();
    let jpg = dir.path().join("copia.jpg");
    assert_eq!(converted.files, vec![jpg.clone()]);
    assert!(
        exif::Reader::new()
            .read_from_container(&mut BufReader::new(Cursor::new(fs::read(&jpg).unwrap())))
            .is_err()
    );
    assert!(ImgFormat::from_extension(&jpg) == Some(ImgFormat::Jpeg));

    let falso = dir.path().join("falso.png");
    fs::write(&falso, b"no imagen").unwrap();
    assert!(matches!(
        run(&StripMetadata, tool_input(&falso)),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&StripMetadata, tool_input(&dir.path().join("no.png"))),
        Err(ToolError::Invalid(_))
    ));
}
