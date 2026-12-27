use super::*;
use crate::image::test_util::{
    gradient_jpeg, gradient_png, load_rgba, path_text, rgba_png, run, save_jpeg, temp_dir,
};
use dux_contracts::result::{FileItemView, ResultView};
use dux_core::format::human_bytes;
use image::GenericImageView;
use std::io::BufReader;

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

const MINIMAL_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##;

#[test]
fn svg_a_png_con_tamano_fondo_y_errores() {
    let dir = temp_dir("svg");
    let svg = dir.path().join("logo.svg");
    fs::write(&svg, MINIMAL_SVG).unwrap();

    let result = run(&SvgToPng, tool_input(&svg)).unwrap();
    let out = dir.path().join("logo.png");
    assert_eq!(result.files, vec![out.clone()]);
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "logo.png");
    assert!(items[0].detail.contains("PNG"));
    assert!(
        items[0]
            .detail
            .contains(&human_bytes(fs::metadata(&out).unwrap().len()))
    );
    assert!(items[0].detail.ends_with("20×10 px"));
    assert_eq!(items[0].glyph, None);
    let image = load_rgba(&out);
    assert_eq!((image.width(), image.height()), (20, 10));
    assert_eq!(image.get_pixel(10, 5).0, [255, 0, 0, 255]);

    // Solo ancho: mantiene proporción (20x10 -> 40x20).
    let wide = run(&SvgToPng, tool_input(&svg).with("width", "40")).unwrap();
    let image = load_rgba(&wide.files[0]);
    assert_eq!((image.width(), image.height()), (40, 20));

    // Solo alto: 20x10 -> 10x5.
    run(
        &SvgToPng,
        tool_input(&svg)
            .with("height", "5")
            .with("output", path_text(&dir.path().join("alto.png"))),
    )
    .unwrap();
    let image = load_rgba(&dir.path().join("alto.png"));
    assert_eq!((image.width(), image.height()), (10, 5));

    // Fondo transparente y fondo de color con un SVG con zona vacía.
    let hueco = dir.path().join("hueco.svg");
    fs::write(
        &hueco,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="10" height="10" fill="#ff0000"/></svg>"##,
    )
    .unwrap();
    let transparent = run(&SvgToPng, tool_input(&hueco)).unwrap();
    let image = load_rgba(&transparent.files[0]);
    assert_eq!(image.get_pixel(15, 15).0[3], 0);
    assert_eq!(image.get_pixel(5, 5).0, [255, 0, 0, 255]);

    let filled = run(
        &SvgToPng,
        tool_input(&hueco)
            .with("background", "#0000FF")
            .with("width", "10")
            .with("height", "10"),
    )
    .unwrap();
    let image = load_rgba(&filled.files[0]);
    assert_eq!((image.width(), image.height()), (10, 10));
    assert_eq!(image.get_pixel(8, 8).0, [0, 0, 255, 255]);

    let bad_svg = dir.path().join("malo.svg");
    fs::write(&bad_svg, "<svg><rect").unwrap();
    assert!(matches!(
        run(&SvgToPng, tool_input(&bad_svg)),
        Err(ToolError::Invalid(_))
    ));
    for input in [
        tool_input(&svg).with("width", "0"),
        tool_input(&svg).with("height", "-5"),
        tool_input(&svg).with("background", "azul"),
        tool_input(&dir.path().join("no.svg")),
    ] {
        assert!(
            matches!(run(&SvgToPng, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
}

#[test]
fn png_a_ico_con_tamanos_personalizados() {
    let dir = temp_dir("ico");
    let png = dir.path().join("logo.png");
    gradient_png(&png, 64, 48);

    let result = run(&PngToIco, tool_input(&png)).unwrap();
    let out = dir.path().join("logo.ico");
    assert_eq!(result.files, vec![out.clone()]);
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "logo.ico");
    assert!(items[0].detail.contains("ICO"));
    assert!(items[0].detail.contains("16, 32, 48, 64, 128, 256 px"));
    assert!(
        items[0]
            .detail
            .contains(&human_bytes(fs::metadata(&out).unwrap().len()))
    );
    assert_eq!(items[0].glyph, None);
    let icon = ico::IconDir::read(BufReader::new(fs::File::open(&out).unwrap())).unwrap();
    let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
    assert_eq!(sizes, vec![16, 32, 48, 64, 128, 256]);
    assert!(
        icon.entries()
            .iter()
            .all(|entry| entry.width() == entry.height())
    );
    assert!(icon.entries()[0].decode().is_ok());

    let custom = run(&PngToIco, tool_input(&png).with("sizes", "32, 16, 32")).unwrap();
    let icon =
        ico::IconDir::read(BufReader::new(fs::File::open(&custom.files[0]).unwrap())).unwrap();
    let sizes: Vec<u32> = icon.entries().iter().map(|entry| entry.width()).collect();
    assert_eq!(sizes, vec![16, 32]);

    for input in [
        tool_input(&png).with("sizes", "0"),
        tool_input(&png).with("sizes", "257"),
        tool_input(&png).with("sizes", "16,abc"),
        tool_input(&png).with("sizes", " , "),
        tool_input(&dir.path().join("no.png")),
    ] {
        assert!(
            matches!(run(&PngToIco, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
}

#[test]
fn imagenes_a_pdf_y_extraer_de_vuelta() {
    let dir = temp_dir("pdf");
    let png = dir.path().join("primera.png");
    let jpg = dir.path().join("segunda.jpg");
    let mut pixels = Vec::new();
    for y in 0..30u32 {
        for x in 0..40u32 {
            pixels.push([(x * 6) as u8, (y * 8) as u8, 90, 255]);
        }
    }
    rgba_png(&png, 40, 30, &pixels);
    gradient_jpeg(&jpg, 20, 10, 85);

    let pdf = dir.path().join("album.pdf");
    let list = format!("{}\n{}", path_text(&png), path_text(&jpg));
    let result = run(
        &ToPdf,
        ToolInput::new()
            .with("files", list)
            .with("output", path_text(&pdf)),
    )
    .unwrap();
    assert_eq!(result.files, vec![pdf.clone()]);
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "album.pdf");
    assert!(items[0].detail.contains("PDF"));
    assert!(
        items[0]
            .detail
            .contains(&human_bytes(fs::metadata(&pdf).unwrap().len()))
    );
    assert!(
        items[0]
            .detail
            .contains(&format!("{}: 2", t("tools.image.to_pdf.out.pages")))
    );
    assert_eq!(items[0].glyph, None);
    assert!(
        result
            .text
            .unwrap()
            .contains(&format!("{}: 2", t("tools.image.to_pdf.out.pages")))
    );

    // Comprobar el PDF con lopdf: dos páginas y los dos XObject de imagen.
    let doc = Document::load(&pdf).unwrap();
    let pages = doc.get_pages();
    assert_eq!(pages.len(), 2);
    let sizes: Vec<(u32, u32)> = pages
        .values()
        .map(|page_id| {
            let dict = doc.get_dictionary(*page_id).unwrap();
            let media = dict.get(b"MediaBox").unwrap().as_array().unwrap();
            let values: Vec<i64> = media.iter().map(|value| value.as_i64().unwrap()).collect();
            (values[2] as u32, values[3] as u32)
        })
        .collect();
    assert_eq!(sizes, vec![(40, 30), (20, 10)]);
    let image_streams: Vec<&Stream> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            Object::Stream(stream) if is_image_stream(stream) => Some(stream),
            _ => None,
        })
        .collect();
    assert_eq!(image_streams.len(), 2);
    let filters: Vec<Vec<u8>> = image_streams
        .iter()
        .map(|stream| match stream.dict.get(b"Filter") {
            Ok(Object::Name(name)) => name.clone(),
            other => panic!("filtro inesperado: {other:?}"),
        })
        .collect();
    assert!(filters.iter().any(|name| name == b"FlateDecode"));
    assert!(filters.iter().any(|name| name == b"DCTDecode"));

    // Extraer imágenes del PDF generado.
    let extraidas = dir.path().join("extraidas");
    let output = run(
        &PdfExtract,
        tool_input(&pdf).with("output_folder", path_text(&extraidas)),
    )
    .unwrap();
    assert_eq!(output.folder, Some(extraidas.clone()));
    assert_eq!(output.files.len(), 2);
    assert_eq!(
        output.files,
        vec![
            extraidas.join("image_001.png"),
            extraidas.join("image_002.jpg")
        ]
    );
    assert_eq!(
        image::open(&output.files[0]).unwrap().dimensions(),
        (40, 30)
    );
    assert_eq!(
        image::open(&output.files[1]).unwrap().dimensions(),
        (20, 10)
    );
    let items = view_items(&output);
    assert_eq!(
        items
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        vec!["image_001.png", "image_002.jpg"]
    );
    assert!(items[0].detail.contains("PNG"));
    assert!(items[0].detail.contains("40×30 px"));
    assert!(items[1].detail.contains("JPG"));
    assert!(items[1].detail.contains("20×10 px"));
    assert!(items.iter().all(|item| item.glyph.is_none()));
    let text = output.text.unwrap();
    assert!(text.contains(&format!(
        "{}: 2",
        t("tools.image.pdf_extract.out.extracted")
    )));
    assert!(text.contains(&format!("{}: 0", t("tools.image.pdf_extract.out.omitted"))));

    // Extracción por defecto: junto al PDF.
    let salida_defecto = dir.path().join("salida.pdf");
    fs::copy(&pdf, &salida_defecto).unwrap();
    let _ = fs::remove_file(&pdf);
    let default_output = run(&PdfExtract, tool_input(&salida_defecto)).unwrap();
    assert_eq!(default_output.folder, Some(dir.path().to_path_buf()));
    assert_eq!(default_output.files.len(), 2);
    for path in default_output.files {
        let _ = fs::remove_file(path);
    }
}

#[test]
fn imagenes_a_pdf_por_carpeta_y_errores() {
    let dir = temp_dir("pdf-folder");
    let folder = dir.path().join("fotos");
    fs::create_dir_all(&folder).unwrap();
    gradient_png(&folder.join("b.png"), 8, 8);
    gradient_png(&folder.join("a.png"), 12, 6);
    fs::write(folder.join("nota.txt"), b"x").unwrap();

    let result = run(&ToPdf, ToolInput::new().with("folder", path_text(&folder))).unwrap();
    let expected = folder.join("a-imagenes.pdf");
    assert_eq!(result.files, vec![expected.clone()]);
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "a-imagenes.pdf");
    assert!(items[0].detail.contains("PDF"));
    assert_eq!(Document::load(&expected).unwrap().get_pages().len(), 2);

    // Una sola imagen: nombre por defecto <nombre>.pdf.
    let single = folder.join("a.png");
    let result = run(&ToPdf, ToolInput::new().with("files", path_text(&single))).unwrap();
    assert_eq!(result.files, vec![folder.join("a.pdf")]);
    assert_eq!(
        Document::load(&result.files[0]).unwrap().get_pages().len(),
        1
    );

    let bad = folder.join("malo.png");
    fs::write(&bad, b"no es imagen").unwrap();
    let empty = dir.path().join("vacia");
    fs::create_dir_all(&empty).unwrap();
    for input in [
        ToolInput::new(),
        ToolInput::new()
            .with("files", path_text(&single))
            .with("folder", path_text(&folder)),
        ToolInput::new().with("folder", path_text(&empty)),
        ToolInput::new().with("folder", path_text(&dir.path().join("no-existe"))),
        ToolInput::new().with("files", path_text(&folder.join("no.png"))),
        ToolInput::new().with("files", path_text(&bad)),
        ToolInput::new()
            .with("files", path_text(&single))
            .with("output", path_text(&single)),
    ] {
        assert!(
            matches!(run(&ToPdf, input), Err(ToolError::Invalid(_))),
            "debía fallar"
        );
    }
}

#[test]
fn pdf_extract_omite_formatos_no_admitidos_y_valida_entrada() {
    let dir = temp_dir("pdf-raro");
    // PDF mínimo con una imagen JPX (no admitida) y una imagen RGB sin comprimir.
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut jpx = Dictionary::new();
    jpx.set("Type", Object::Name(b"XObject".to_vec()));
    jpx.set("Subtype", Object::Name(b"Image".to_vec()));
    jpx.set("Width", 4i64);
    jpx.set("Height", 4i64);
    jpx.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    jpx.set("BitsPerComponent", 8i64);
    jpx.set("Filter", Object::Name(b"JPXDecode".to_vec()));
    let jpx_id = doc.add_object(Stream::new(jpx, vec![1, 2, 3, 4]));
    let raw_rgb: Vec<u8> = [255u8, 0, 0].repeat(4 * 4);
    let mut raw_dict = Dictionary::new();
    raw_dict.set("Type", Object::Name(b"XObject".to_vec()));
    raw_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    raw_dict.set("Width", 4i64);
    raw_dict.set("Height", 4i64);
    raw_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    raw_dict.set("BitsPerComponent", 8i64);
    let raw_id = doc.add_object(Stream::new(raw_dict, raw_rgb));
    let content_id = doc.add_object(Stream::new(Dictionary::new(), b"".to_vec()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        "Resources" => dictionary! {
            "XObject" => dictionary! { "J" => jpx_id, "R" => raw_id },
        },
        "Contents" => content_id,
    });
    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => vec![Object::Reference(page_id)],
        "Count" => 1,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let weird = dir.path().join("raro.pdf");
    doc.save(&weird).unwrap();

    let out_dir = dir.path().join("fuera");
    let result = run(
        &PdfExtract,
        tool_input(&weird).with("output_folder", path_text(&out_dir)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 1);
    assert_eq!(result.files[0].file_name().unwrap(), "image_001.png");
    let items = view_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "image_001.png");
    assert!(items[0].detail.contains("PNG"));
    assert!(items[0].detail.contains("4×4 px"));
    assert_eq!(image::open(&result.files[0]).unwrap().dimensions(), (4, 4));
    let text = result.text.unwrap();
    assert!(text.contains(&format!(
        "{}: 1",
        t("tools.image.pdf_extract.out.extracted")
    )));
    assert!(text.contains(&format!("{}: 1", t("tools.image.pdf_extract.out.omitted"))));

    // PDF sin imágenes: cero extraídas.
    let vacio = dir.path().join("vacio.pdf");
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 10.into(), 10.into()],
    });
    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => vec![Object::Reference(page_id)],
        "Count" => 1,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    doc.save(&vacio).unwrap();
    let result = run(
        &PdfExtract,
        tool_input(&vacio).with("output_folder", path_text(&dir.path().join("vacio-out"))),
    )
    .unwrap();
    assert!(result.files.is_empty());
    assert!(view_items(&result).is_empty());
    assert!(result.text.unwrap().contains(&format!(
        "{}: 0",
        t("tools.image.pdf_extract.out.extracted")
    )));

    let no_pdf = dir.path().join("texto.pdf");
    fs::write(&no_pdf, b"no soy un pdf").unwrap();
    assert!(matches!(
        run(&PdfExtract, tool_input(&no_pdf)),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&PdfExtract, tool_input(&dir.path().join("no.pdf"))),
        Err(ToolError::Invalid(_))
    ));
    // Un JPEG no es un PDF.
    let jpg = dir.path().join("imagen.jpg");
    save_jpeg(
        &DynamicImage::ImageRgb8(image::RgbImage::new(4, 4)),
        &jpg,
        80,
    );
    assert!(matches!(
        run(&PdfExtract, tool_input(&jpg)),
        Err(ToolError::Invalid(_))
    ));
}
