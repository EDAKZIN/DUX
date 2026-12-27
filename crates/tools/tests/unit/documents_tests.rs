//! Pruebas de la tanda 4 (PDF y documentos).

use std::collections::BTreeSet;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use dux_contracts::result::{
    CodeView, FileItemView, FilesView, KeyValuesView, ResultView, StatItem, StatsView,
};
use dux_contracts::tool::{Category, FieldKind, ToolError, ToolInput, ToolOutput};
use dux_core::i18n::t;
use image::GenericImageView;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use quick_xml::XmlVersion;
use quick_xml::events::Event as XmlEvent;
use quick_xml::reader::Reader as XmlReader;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::docxutil;
use super::pdfutil::{
    FontKind, PdfBuilder, decode_pdf_string, encode_winansi, escape_pdf_string, expand_ranges,
    parse_hex_color, parse_page_order, parse_page_ranges, parse_page_selection, pdf_literal,
    wrap_text,
};
use crate::SimpleContext;
use crate::temp_dir;

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn run(id: &str, input: ToolInput) -> Result<ToolOutput, ToolError> {
    let tools = super::tools();
    let tool = tools
        .iter()
        .find(|tool| tool.descriptor().id == id)
        .unwrap_or_else(|| panic!("herramienta no encontrada: {id}"));
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run(&input, &ctx)
}

fn stats_items(output: &ToolOutput) -> &[StatItem] {
    match output.view.as_ref() {
        Some(ResultView::Stats(StatsView { items })) => items,
        other => panic!("se esperaba vista Stats, hay {other:?}"),
    }
}

fn hero(output: &ToolOutput) -> &StatItem {
    let items = stats_items(output);
    assert_eq!(
        items.iter().filter(|item| item.hero).count(),
        1,
        "debe haber un único héroe: {items:?}"
    );
    items.iter().find(|item| item.hero).unwrap()
}

fn files_items(output: &ToolOutput) -> &[FileItemView] {
    match output.view.as_ref() {
        Some(ResultView::Files(FilesView { items, folder })) => {
            assert!(folder.is_none(), "la vista Files no repite la carpeta");
            items
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
}

fn assert_file_item(item: &FileItemView, name: &str, kind: &str) {
    assert_eq!(item.name, name);
    assert!(
        item.detail.ends_with(&format!(" · {kind}")),
        "detalle inesperado: {}",
        item.detail
    );
}

fn code_source(output: &ToolOutput) -> &str {
    match output.view.as_ref() {
        Some(ResultView::Code(CodeView { title, source })) => {
            assert!(title.is_none());
            source
        }
        other => panic!("se esperaba vista Code, hay {other:?}"),
    }
}

/// Crea un PDF A4 con una línea de texto por página.
fn fixture_pdf(path: &Path, pages: &[&str]) -> usize {
    let mut builder = PdfBuilder::new();
    for text in pages {
        let page = builder.add_a4_page();
        page.draw_text(FontKind::Regular, 12.0, 56.0, 80.0, (20, 20, 20), text);
    }
    let (count, _) = builder.save(path).unwrap();
    assert_eq!(count, pages.len());
    count
}

fn page_texts(path: &Path) -> Vec<String> {
    let doc = Document::load(path).unwrap();
    let mut texts = Vec::new();
    for number in 1..=doc.get_pages().len() as u32 {
        texts.push(doc.extract_text(&[number]).unwrap());
    }
    texts
}

fn page_content(path: &Path, page_number: u32) -> String {
    let doc = Document::load(path).unwrap();
    let pages = doc.get_pages();
    let page_id = pages[&page_number];
    String::from_utf8_lossy(&doc.get_page_content(page_id)).into_owned()
}

fn write_raw_docx(path: &Path, body_xml: &str) {
    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:body>{body_xml}</w:body></w:document>"
    );
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let entries: [(&str, &str); 4] = [
        (
            "[Content_Types].xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>",
        ),
        (
            "_rels/.rels",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>",
        ),
        ("word/document.xml", &document_xml),
        (
            "word/_rels/document.xml.rels",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>",
        ),
    ];
    for (name, content) in entries {
        writer.start_file(name, options).unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    let cursor = writer.finish().unwrap();
    fs::write(path, cursor.into_inner()).unwrap();
}

fn rich_docx_body() -> &'static str {
    "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Negrita</w:t></w:r><w:r><w:t xml:space=\"preserve\"> y texto normal</w:t></w:r></w:p>\
     <w:p><w:r><w:rPr><w:i/><w:sz w:val=\"28\"/></w:rPr><w:t>Cursiva grande</w:t></w:r></w:p>\
     <w:p><w:r><w:t>Con acentos: canción y ñandú</w:t></w:r></w:p>\
     <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Celda A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Celda B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>\
     <w:p><w:r><w:t>Final</w:t></w:r></w:p>"
}

#[test]
fn rangos_y_seleccion_de_paginas() {
    let ranges = parse_page_ranges("1-3,5,7-", 8).unwrap();
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[0].start, 1);
    assert_eq!(ranges[0].end, 3);
    assert_eq!(ranges[1].start, 5);
    assert_eq!(ranges[1].end, 5);
    assert_eq!(ranges[2].start, 7);
    assert_eq!(ranges[2].end, 8);
    assert_eq!(expand_ranges(&ranges), vec![1, 2, 3, 5, 7, 8]);

    let all = expand_ranges(&parse_page_ranges("-", 4).unwrap());
    assert_eq!(all, vec![1, 2, 3, 4]);
    let head = expand_ranges(&parse_page_ranges("-2", 5).unwrap());
    assert_eq!(head, vec![1, 2]);
    let dedup = expand_ranges(&parse_page_ranges("2,2-3,3,1", 5).unwrap());
    assert_eq!(dedup, vec![2, 3, 1]);

    assert_eq!(parse_page_selection("", 4, true).unwrap(), vec![1, 2, 3, 4]);
    assert!(matches!(
        parse_page_selection("", 4, false),
        Err(ToolError::Invalid(_))
    ));
    assert_eq!(parse_page_selection("4,2", 4, false).unwrap(), vec![4, 2]);
    for bad in ["0", "5", "3-2", "1-6", "a", "1-2-3", "1,", ",1"] {
        assert!(
            parse_page_ranges(bad, 4).is_err(),
            "debía fallar el especificador {bad}"
        );
    }
    assert!(parse_page_ranges("1", 0).is_err());
}

#[test]
fn orden_de_paginas_valida_permutacion() {
    assert_eq!(parse_page_order("3,1,2", 3).unwrap(), vec![3, 1, 2]);
    assert_eq!(parse_page_order(" 2 3 1 ", 3).unwrap(), vec![2, 3, 1]);
    assert_eq!(parse_page_order("2-3,1", 3).unwrap(), vec![2, 3, 1]);
    for bad in ["", "1,1,2", "1,2", "1,2,3,4", "0,1,2", "1,a,2", "4,1,2"] {
        assert!(
            parse_page_order(bad, 3).is_err(),
            "debía fallar el orden {bad}"
        );
    }
    assert!(parse_page_order("1", 0).is_err());
}

#[test]
fn winansi_escape_y_ajuste_de_linea() {
    assert_eq!(
        encode_winansi("áéíóúñÑ€"),
        vec![0xE1, 0xE9, 0xED, 0xF3, 0xFA, 0xF1, 0xD1, 0x80]
    );
    assert_eq!(encode_winansi("日"), vec![b'?']);
    assert_eq!(encode_winansi("a\tb"), vec![b'a', b'?', b'b']);
    assert_eq!(escape_pdf_string(b"a(b)\\c"), b"a\\(b\\)\\\\c".to_vec());
    assert_eq!(pdf_literal("hola (mundo)"), b"(hola \\(mundo\\))".to_vec());
    assert_eq!(parse_hex_color("#FF8000").unwrap(), (255, 128, 0));
    assert_eq!(parse_hex_color("0f8").unwrap(), (0, 255, 136));
    assert!(parse_hex_color("azul").is_err());

    // Helvetica: cada carácter ASCII mide 556/1000 en dígitos.
    assert!((FontKind::Regular.char_width('0', 10.0) - 5.56).abs() < 0.01);
    assert!((FontKind::Bold.char_width(' ', 10.0) - 2.78).abs() < 0.01);
    assert!((FontKind::Mono.char_width('a', 10.0) - 6.0).abs() < 0.01);
    let text = "palabra ".repeat(30);
    let lines = wrap_text(&text, FontKind::Regular, 11.0, 200.0);
    assert!(lines.len() > 3);
    for line in &lines {
        assert!(FontKind::Regular.text_width(line, 11.0) <= 200.0 + 0.01);
    }
    let long = wrap_text("abcdefghijklmnopqrstuvwxyz", FontKind::Regular, 12.0, 30.0);
    assert!(long.len() > 1);
    assert_eq!(long.concat(), "abcdefghijklmnopqrstuvwxyz");
}

#[test]
fn pdf_base_se_lee_y_extrae_texto() {
    let dir = temp_dir("base");
    let pdf = dir.path().join("base.pdf");
    fixture_pdf(
        &pdf,
        &["Contenido uno", "Canción y ñandú", "Tercera página"],
    );
    let doc = Document::load(&pdf).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
    assert!(doc.extract_text(&[1]).unwrap().contains("Contenido uno"));
    assert!(doc.extract_text(&[2]).unwrap().contains("Canción y ñandú"));
    assert!(doc.extract_text(&[3]).unwrap().contains("Tercera"));
    let bytes = fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
}

#[test]
fn unir_pdf_conserva_orden_y_paginas() {
    let dir = temp_dir("merge");
    let first = dir.path().join("a.pdf");
    let second = dir.path().join("b.pdf");
    fixture_pdf(&first, &["A uno", "A dos", "A tres"]);
    fixture_pdf(&second, &["B uno", "B dos"]);
    let output = dir.path().join("unido.pdf");
    let input = ToolInput::new()
        .with(
            "files",
            format!("{}\n{}", path_text(&first), path_text(&second)),
        )
        .with("output", path_text(&output));
    let result = run("pdf.merge", input).unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let items = stats_items(&result);
    assert_eq!(items.len(), 3);
    assert_eq!(hero(&result).label, t("tools.pdf.merge.out.pages"));
    assert_eq!(hero(&result).value, "5");
    assert_eq!(items[1].label, t("tools.pdf.merge.out.files"));
    assert_eq!(items[1].value, "2");
    assert_eq!(items[2].label, t("tools.pdf.merge.out.output"));
    assert_eq!(items[2].value, "unido.pdf");
    let text = result.text.unwrap();
    assert!(text.contains(&format!("{}: 5", t("tools.pdf.merge.out.pages"))));
    let texts = page_texts(&output);
    assert_eq!(texts.len(), 5);
    assert!(texts[0].contains("A uno"));
    assert!(texts[2].contains("A tres"));
    assert!(texts[3].contains("B uno"));
    assert!(texts[4].contains("B dos"));

    // Errores de entrada.
    assert!(matches!(
        run(
            "pdf.merge",
            ToolInput::new().with("files", path_text(&first))
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            "pdf.merge",
            ToolInput::new()
                .with(
                    "files",
                    format!("{}\n{}", path_text(&first), path_text(&first))
                )
                .with("output", path_text(&first))
        ),
        Err(ToolError::Invalid(_))
    ));
    // Cancelación antes de empezar.
    let tools = super::tools();
    let tool = tools
        .iter()
        .find(|tool| tool.descriptor().id == "pdf.merge")
        .unwrap();
    let ctx = SimpleContext::new(dir.path());
    ctx.cancel_token().cancel();
    let cancelled = tool.run(
        &ToolInput::new().with(
            "files",
            format!("{}\n{}", path_text(&first), path_text(&second)),
        ),
        &ctx,
    );
    assert!(matches!(cancelled, Err(ToolError::Cancelled)));
}

#[test]
fn dividir_pdf_por_rangos_y_cada_n() {
    let dir = temp_dir("split");
    let source = dir.path().join("cinco.pdf");
    fixture_pdf(
        &source,
        &[
            "Página uno",
            "Página dos",
            "Página tres",
            "Página cuatro",
            "Página cinco",
        ],
    );
    let folder = dir.path().join("partes");
    let result = run(
        "pdf.split",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("ranges", "1-2,4")
            .with("output_folder", path_text(&folder)),
    )
    .unwrap();
    assert_eq!(result.files.len(), 2);
    assert_eq!(result.folder, Some(folder.clone()));
    assert_eq!(result.files[0], folder.join("cinco-parte-01.pdf"));
    assert_eq!(result.files[1], folder.join("cinco-parte-02.pdf"));
    let items = files_items(&result);
    assert_eq!(items.len(), 2);
    assert_file_item(&items[0], "cinco-parte-01.pdf", "PDF");
    assert_file_item(&items[1], "cinco-parte-02.pdf", "PDF");
    assert!(page_texts(&result.files[0])[0].contains("Página uno"));
    assert_eq!(page_texts(&result.files[0]).len(), 2);
    assert_eq!(page_texts(&result.files[1]).len(), 1);
    assert!(page_texts(&result.files[1])[0].contains("Página cuatro"));
    let text = result.text.unwrap();
    assert!(text.contains(&format!("{}: 2", t("tools.pdf.split.out.parts"))));

    let each_two = dir.path().join("cada-dos");
    let result = run(
        "pdf.split",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("every", "2")
            .with("output_folder", path_text(&each_two)),
    )
    .unwrap();
    let counts: Vec<usize> = result
        .files
        .iter()
        .map(|path| Document::load(path).unwrap().get_pages().len())
        .collect();
    assert_eq!(counts, vec![2, 2, 1]);
    assert_eq!(result.files.len(), 3);
    let items = files_items(&result);
    assert_eq!(items.len(), 3);
    assert_file_item(&items[2], "cinco-parte-03.pdf", "PDF");

    // Por defecto crea la carpeta junto al PDF.
    let default = run(
        "pdf.split",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("ranges", "5"),
    )
    .unwrap();
    assert_eq!(default.folder, Some(dir.path().join("cinco-partes")));
    assert_eq!(files_items(&default).len(), 1);

    for input in [
        ToolInput::new().with("file", path_text(&source)),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("ranges", "1-2")
            .with("every", "2"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("ranges", "1-9"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("every", "0"),
    ] {
        assert!(matches!(
            run("pdf.split", input),
            Err(ToolError::Invalid(_))
        ));
    }
}

#[test]
fn extraer_eliminar_y_reordenar_paginas() {
    let dir = temp_dir("paginas");
    let source = dir.path().join("doc.pdf");
    fixture_pdf(&source, &["Uno", "Dos", "Tres", "Cuatro", "Cinco"]);

    // Extraer.
    let extracted = dir.path().join("extraido.pdf");
    let result = run(
        "pdf.extract_pages",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "1,3-4")
            .with("output", path_text(&extracted)),
    )
    .unwrap();
    assert_eq!(result.files, vec![extracted.clone()]);
    let item = hero(&result);
    assert_eq!(item.label, t("tools.pdf.extract_pages.out.pages"));
    assert_eq!(item.value, "3");
    assert_eq!(stats_items(&result).len(), 1);
    let texts = page_texts(&extracted);
    assert_eq!(texts.len(), 3);
    assert!(texts[0].contains("Uno"));
    assert!(texts[1].contains("Tres"));
    assert!(texts[2].contains("Cuatro"));

    let ordered = run(
        "pdf.extract_pages",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "4,2")
            .with("output", path_text(&dir.path().join("ordenado.pdf"))),
    )
    .unwrap();
    let texts = page_texts(&ordered.files[0]);
    assert!(texts[0].contains("Cuatro"));
    assert!(texts[1].contains("Dos"));

    // Eliminar.
    let removed = dir.path().join("restante.pdf");
    let result = run(
        "pdf.remove_pages",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "2,4-5")
            .with("output", path_text(&removed)),
    )
    .unwrap();
    let removed_hero = hero(&result);
    assert_eq!(removed_hero.label, t("tools.pdf.remove_pages.out.pages"));
    assert_eq!(removed_hero.value, "2");
    let removed_items = stats_items(&result);
    assert_eq!(removed_items.len(), 2);
    assert_eq!(
        removed_items[1].label,
        t("tools.pdf.remove_pages.out.removed")
    );
    assert_eq!(removed_items[1].value, "3");
    assert!(
        result
            .text
            .unwrap()
            .contains(&format!("{}: 2", t("tools.pdf.remove_pages.out.pages")))
    );
    let texts = page_texts(&removed);
    assert_eq!(texts.len(), 2);
    assert!(texts[0].contains("Uno"));
    assert!(texts[1].contains("Tres"));
    assert!(matches!(
        run(
            "pdf.remove_pages",
            ToolInput::new()
                .with("file", path_text(&source))
                .with("pages", "1-5")
        ),
        Err(ToolError::Invalid(_))
    ));

    // Reordenar.
    let reordered = dir.path().join("reordenado.pdf");
    let three = dir.path().join("tres.pdf");
    fixture_pdf(&three, &["Alfa", "Beta", "Gamma"]);
    let result = run(
        "pdf.reorder_pages",
        ToolInput::new()
            .with("file", path_text(&three))
            .with("order", "3,1,2")
            .with("output", path_text(&reordered)),
    )
    .unwrap();
    assert_eq!(result.files, vec![reordered.clone()]);
    let reordered_hero = hero(&result);
    assert_eq!(reordered_hero.label, t("tools.pdf.reorder_pages.out.pages"));
    assert_eq!(reordered_hero.value, "3");
    let texts = page_texts(&reordered);
    assert!(texts[0].contains("Gamma"));
    assert!(texts[1].contains("Alfa"));
    assert!(texts[2].contains("Beta"));
    for bad in ["1,1,2", "1,2", "4,1,2"] {
        assert!(matches!(
            run(
                "pdf.reorder_pages",
                ToolInput::new()
                    .with("file", path_text(&three))
                    .with("order", bad)
            ),
            Err(ToolError::Invalid(_))
        ));
    }
}

#[test]
fn rotar_paginas_y_persistencia() {
    let dir = temp_dir("rotar");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Uno", "Dos", "Tres"]);
    let rotated = dir.path().join("rotado.pdf");
    let result = run(
        "pdf.rotate_pages",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("angle", "90")
            .with("output", path_text(&rotated)),
    )
    .unwrap();
    assert_eq!(result.files, vec![rotated.clone()]);
    let rotate_hero = hero(&result);
    assert_eq!(rotate_hero.label, t("tools.pdf.rotate_pages.out.pages"));
    assert_eq!(rotate_hero.value, "3");
    let rotate_items = stats_items(&result);
    assert_eq!(rotate_items.len(), 2);
    assert_eq!(rotate_items[1].label, t("tools.pdf.rotate_pages.out.angle"));
    assert_eq!(rotate_items[1].value, "90");
    assert_eq!(rotate_items[1].unit.as_deref(), Some("°"));
    let doc = Document::load(&rotated).unwrap();
    for id in doc.get_pages().values() {
        let page = doc.get_dictionary(*id).unwrap();
        assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    }

    let partial = dir.path().join("parcial.pdf");
    run(
        "pdf.rotate_pages",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("angle", "180")
            .with("pages", "2")
            .with("output", path_text(&partial)),
    )
    .unwrap();
    let doc = Document::load(&partial).unwrap();
    let pages = doc.get_pages();
    assert!(!doc.get_dictionary(pages[&1]).unwrap().has(b"Rotate"));
    assert_eq!(
        doc.get_dictionary(pages[&2])
            .unwrap()
            .get(b"Rotate")
            .unwrap()
            .as_i64()
            .unwrap(),
        180
    );

    let again = dir.path().join("otra.pdf");
    run(
        "pdf.rotate_pages",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("angle", "270")
            .with("pages", "1")
            .with("output", path_text(&again)),
    )
    .unwrap();
    let twice = dir.path().join("dos-veces.pdf");
    run(
        "pdf.rotate_pages",
        ToolInput::new()
            .with("file", path_text(&again))
            .with("angle", "90")
            .with("pages", "1")
            .with("output", path_text(&twice)),
    )
    .unwrap();
    let doc = Document::load(&twice).unwrap();
    assert_eq!(
        doc.get_dictionary(doc.get_pages()[&1])
            .unwrap()
            .get(b"Rotate")
            .unwrap()
            .as_i64()
            .unwrap(),
        0
    );
    assert!(matches!(
        run(
            "pdf.rotate_pages",
            ToolInput::new()
                .with("file", path_text(&source))
                .with("angle", "45")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn marca_de_agua_visible_y_recursos() {
    let dir = temp_dir("marca");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Uno", "Dos"]);
    let output = dir.path().join("marca.pdf");
    let result = run(
        "pdf.watermark",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "CONFIDENCIAL")
            .with("position", "center")
            .with("size", "40")
            .with("opacity", "50")
            .with("color", "#FF0000")
            .with("pages", "1")
            .with("output", path_text(&output)),
    )
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let mark_hero = hero(&result);
    assert_eq!(mark_hero.label, t("tools.pdf.watermark.out.pages"));
    assert_eq!(mark_hero.value, "1");
    assert_eq!(mark_hero.detail.as_deref(), Some("CONFIDENCIAL"));
    let mark_items = stats_items(&result);
    assert_eq!(mark_items.len(), 5);
    let position_label = t("tools.pdf.watermark.field.position");
    let position_item = mark_items
        .iter()
        .find(|item| item.label == position_label)
        .expect("posición en el resultado");
    assert_eq!(position_item.value, t("tools.pdf.watermark.opt.center"));
    let color_label = t("tools.pdf.watermark.field.color");
    assert!(
        mark_items
            .iter()
            .any(|item| item.label == color_label && item.value == "#FF0000")
    );
    let doc = Document::load(&output).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    let content = page_content(&output, 1);
    assert!(content.contains("CONFIDENCIAL"));
    assert!(content.contains("/DuxH"));
    assert!(content.contains("/DuxGS"));
    assert!(content.contains("0.71"));
    assert!(!page_content(&output, 2).contains("CONFIDENCIAL"));
    let page_id = doc.get_pages()[&1];
    let resources = doc
        .get_dictionary(page_id)
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .as_reference()
        .unwrap();
    let resources = doc.get_dictionary(resources).unwrap();
    assert!(resources.has(b"Font"));
    let ext = resources.get(b"ExtGState").unwrap().as_dict().unwrap();
    let state = ext.get(b"DuxGS").unwrap();
    let state = match state {
        Object::Reference(id) => doc.get_dictionary(*id).unwrap(),
        other => other.as_dict().unwrap(),
    };
    let alpha = state.get(b"ca").unwrap().as_float().unwrap();
    assert!((alpha - 0.5).abs() < 0.01);
    assert!(page_texts(&output)[0].contains("CONFIDENCIAL"));

    // Esquina y errores de entrada.
    let corner = dir.path().join("esquina.pdf");
    run(
        "pdf.watermark",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "BORRADOR")
            .with("position", "top_right")
            .with("output", path_text(&corner)),
    )
    .unwrap();
    assert!(
        page_texts(&corner)
            .iter()
            .all(|text| text.contains("BORRADOR"))
    );
    for input in [
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "  "),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "X")
            .with("position", "inventada"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "X")
            .with("color", "verde"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "X")
            .with("opacity", "150"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("text", "X")
            .with("size", "2"),
    ] {
        assert!(matches!(
            run("pdf.watermark", input),
            Err(ToolError::Invalid(_))
        ));
    }
}

#[test]
fn numeracion_de_paginas_formatos_y_rango() {
    let dir = temp_dir("numeros");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["uno", "dos", "tres"]);

    let with_total = dir.path().join("total.pdf");
    let result = run(
        "pdf.page_numbers",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "number_total")
            .with("position", "bottom_center")
            .with("pages", "2-")
            .with("start", "1")
            .with("output", path_text(&with_total)),
    )
    .unwrap();
    let numbers_hero = hero(&result);
    assert_eq!(numbers_hero.label, t("tools.pdf.page_numbers.out.pages"));
    assert_eq!(numbers_hero.value, "2");
    let number_items = stats_items(&result);
    assert_eq!(number_items.len(), 5);
    let format_label = t("tools.pdf.page_numbers.field.format");
    assert!(number_items.iter().any(|item| item.label == format_label
        && item.value == t("tools.pdf.page_numbers.opt.number_total")));
    let start_label = t("tools.pdf.page_numbers.field.start");
    assert!(
        number_items
            .iter()
            .any(|item| item.label == start_label && item.value == "1")
    );
    let texts = page_texts(&with_total);
    assert!(!texts[0].contains("1/2"));
    assert!(texts[1].contains("1/2"));
    assert!(texts[2].contains("2/2"));

    let page_of = dir.path().join("page_of.pdf");
    let result = run(
        "pdf.page_numbers",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "page_of")
            .with("position", "bottom_right")
            .with("output", path_text(&page_of)),
    )
    .unwrap();
    assert_eq!(hero(&result).value, "3");
    let texts = page_texts(&page_of);
    let label = t("tools.pdf.page_numbers.label.page");
    assert!(texts[0].contains(&format!("{label} 1")));
    assert!(texts[2].contains(&format!("{label} 3")));
    assert!(texts[2].contains(&t("tools.pdf.page_numbers.label.of")));

    let plain = dir.path().join("plain.pdf");
    run(
        "pdf.page_numbers",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "number")
            .with("pages", "1")
            .with("start", "5")
            .with("output", path_text(&plain)),
    )
    .unwrap();
    let texts = page_texts(&plain);
    assert!(texts[0].contains('5'));
    assert!(!texts[1].contains('5'));

    for input in [
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "romano"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("position", "arriba"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("size", "200"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("start", "0"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "9"),
    ] {
        assert!(matches!(
            run("pdf.page_numbers", input),
            Err(ToolError::Invalid(_))
        ));
    }
}

#[test]
fn comprimir_pdf_reduce_o_iguala_y_conserva_texto() {
    let dir = temp_dir("comprimir");
    let source = dir.path().join("grande.pdf");
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });
    let repeated = "Hola mundo ".repeat(150);
    let content = format!("BT /F1 12 Tf 50 780 Td ({repeated}) Tj ET\n");
    let content_id = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        "Contents" => content_id,
    });
    // Objeto no referenciado que debe eliminarse.
    let _unused = doc.add_object(Stream::new(Dictionary::new(), vec![b'A'; 30_000]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).unwrap();
    let before = fs::metadata(&source).unwrap().len();

    let output = dir.path().join("pequeno.pdf");
    let result = run(
        "pdf.compress",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("output", path_text(&output)),
    )
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let after = fs::metadata(&output).unwrap().len();
    assert!(after <= before, "antes {before}, después {after}");
    assert!(after < before, "debía reducir el PDF de prueba");
    let compress_items = stats_items(&result);
    assert_eq!(compress_items.len(), 3);
    assert!(compress_items[0].hero);
    assert_eq!(compress_items[0].label, t("tools.pdf.compress.out.saved"));
    assert_eq!(compress_items[0].unit.as_deref(), Some("%"));
    let percent: f64 = compress_items[0].value.parse().unwrap();
    assert!(percent > 0.0 && percent <= 100.0, "ahorro: {percent}");
    assert_eq!(compress_items[1].label, t("tools.pdf.compress.out.before"));
    assert_eq!(compress_items[2].label, t("tools.pdf.compress.out.after"));
    let loaded = Document::load(&output).unwrap();
    assert_eq!(loaded.get_pages().len(), 1);
    assert!(loaded.extract_text(&[1]).unwrap().contains("Hola mundo"));
    let text = result.text.unwrap();
    assert!(text.contains(&format!("{}:", t("tools.pdf.compress.out.before"))));
    assert!(text.contains(&format!("{}:", t("tools.pdf.compress.out.after"))));
    assert!(text.contains(&format!("{}:", t("tools.pdf.compress.out.saved"))));
    // Un PDF ya optimizado no crece.
    let again = dir.path().join("otra-vez.pdf");
    let result = run(
        "pdf.compress",
        ToolInput::new()
            .with("file", path_text(&output))
            .with("output", path_text(&again)),
    )
    .unwrap();
    let again_hero = hero(&result);
    assert_eq!(again_hero.label, t("tools.pdf.compress.out.saved"));
    assert_eq!(again_hero.value, "0");
    assert!(fs::metadata(&again).unwrap().len() <= after);
}

#[test]
fn extraer_texto_con_separador_y_paginas() {
    let dir = temp_dir("texto");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["alfa", "beta", "gamma"]);
    let result = run(
        "pdf.extract_text",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    assert_eq!(code_source(&result), result.text.as_deref().unwrap());
    let text = result.text.unwrap();
    assert!(text.contains("alfa"));
    assert!(text.contains("beta"));
    assert!(text.contains("gamma"));
    let page_label = t("tools.pdf.extract_text.out.page");
    assert!(
        text.contains(&format!("--- {page_label} 1 ---")),
        "texto extraído: {text}"
    );
    assert!(text.contains(&format!("--- {page_label} 3 ---")));

    let only = run(
        "pdf.extract_text",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "2")
            .with("page_breaks", "false"),
    )
    .unwrap();
    assert_eq!(code_source(&only), only.text.as_deref().unwrap());
    let text = only.text.unwrap();
    assert!(text.contains("beta"));
    assert!(!text.contains("alfa"));
    assert!(!text.contains(&format!("--- {page_label}")));

    assert!(matches!(
        run(
            "pdf.extract_text",
            ToolInput::new()
                .with("file", path_text(&source))
                .with("pages", "9")
        ),
        Err(ToolError::Invalid(_))
    ));
    // PDF sin texto extraíble.
    let empty = dir.path().join("vacio.pdf");
    let mut builder = PdfBuilder::new();
    builder.add_a4_page();
    builder.save(&empty).unwrap();
    let result = run(
        "pdf.extract_text",
        ToolInput::new().with("file", path_text(&empty)),
    )
    .unwrap();
    assert_eq!(
        result.text.as_deref(),
        Some(t("tools.pdf.extract_text.out.empty").as_str())
    );
    assert!(result.view.is_none(), "sin texto no hay vista Code");
}

#[test]
fn metadatos_lee_actualiza_y_guarda() {
    let dir = temp_dir("metadatos");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Contenido"]);
    let output = dir.path().join("meta.pdf");
    let result = run(
        "pdf.metadata",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("title", "Título ñ")
            .with("author", "Autor & <co>")
            .with("subject", "Tema de prueba")
            .with("keywords", "uno, dos")
            .with("creator", "DUX")
            .with("output", path_text(&output)),
    )
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let groups = match result.view.as_ref() {
        Some(ResultView::KeyValues(KeyValuesView { groups })) => groups,
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    };
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].title, t("tools.pdf.metadata.view.document"));
    assert_eq!(groups[0].rows.len(), 6);
    assert_eq!(groups[0].rows[0].key, t("tools.pdf.metadata.out.updated"));
    assert_eq!(groups[0].rows[0].value, "5");
    assert!(groups[0].rows[0].mono);
    assert!(
        groups[0].rows.iter().any(|row| {
            row.key == t("tools.pdf.metadata.out.title") && row.value == "Título ñ"
        })
    );
    assert!(groups[0].rows.iter().any(|row| {
        row.key == t("tools.pdf.metadata.out.author") && row.value == "Autor & <co>"
    }));
    let text = result.text.unwrap();
    assert!(text.contains("Título ñ"));
    assert!(text.contains("Autor & <co>"));
    assert!(text.contains("uno, dos"));
    assert!(text.contains(&format!("{}: 5", t("tools.pdf.metadata.out.updated"))));

    let doc = Document::load(&output).unwrap();
    let info_id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = doc.get_dictionary(info_id).unwrap();
    let value = |key: &[u8]| -> String {
        match info.get(key).unwrap() {
            Object::String(bytes, _) => decode_pdf_string(bytes),
            other => panic!("tipo inesperado: {other:?}"),
        }
    };
    assert_eq!(value(b"Title"), "Título ñ");
    assert_eq!(value(b"Author"), "Autor & <co>");
    assert_eq!(value(b"Subject"), "Tema de prueba");
    assert_eq!(value(b"Keywords"), "uno, dos");
    assert_eq!(value(b"Creator"), "DUX");

    // Campos vacíos conservan los valores existentes.
    let output2 = dir.path().join("meta2.pdf");
    let result = run(
        "pdf.metadata",
        ToolInput::new()
            .with("file", path_text(&output))
            .with("author", "Otro autor")
            .with("output", path_text(&output2)),
    )
    .unwrap();
    let groups = match result.view.as_ref() {
        Some(ResultView::KeyValues(KeyValuesView { groups })) => groups,
        other => panic!("se esperaba vista KeyValues, hay {other:?}"),
    };
    assert_eq!(groups[0].rows[0].value, "1");
    assert!(
        groups[0].rows.iter().any(|row| {
            row.key == t("tools.pdf.metadata.out.title") && row.value == "Título ñ"
        })
    );
    assert!(
        groups[0].rows.iter().any(|row| {
            row.key == t("tools.pdf.metadata.out.author") && row.value == "Otro autor"
        })
    );
    let text = result.text.unwrap();
    assert!(text.contains("Título ñ"));
    assert!(text.contains("Otro autor"));
    let doc = Document::load(&output2).unwrap();
    let info_id = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = doc.get_dictionary(info_id).unwrap();
    let title = match info.get(b"Title").unwrap() {
        Object::String(bytes, _) => decode_pdf_string(bytes),
        other => panic!("tipo inesperado: {other:?}"),
    };
    assert_eq!(title, "Título ñ");
}

#[test]
fn proteger_pdf_y_descifrar_con_contrasena() {
    let dir = temp_dir("proteger");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Secreto uno", "Secreto dos"]);
    let output = dir.path().join("protegido.pdf");
    let result = run(
        "pdf.protect",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("password", "clave-segura")
            .with("output", path_text(&output)),
    )
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let protect_items = files_items(&result);
    assert_eq!(protect_items.len(), 1);
    assert_file_item(&protect_items[0], "protegido.pdf", "PDF");
    let bytes = fs::read(&output).unwrap();
    assert!(
        bytes.windows(8).any(|window| window == b"/Encrypt"),
        "el PDF cifrado debe llevar /Encrypt"
    );
    let raw = Document::load(&output).unwrap();
    assert!(raw.is_encrypted());
    assert!(
        Document::load_with_options(&output, lopdf::LoadOptions::with_password("incorrecta"))
            .is_err()
    );
    let doc =
        Document::load_with_options(&output, lopdf::LoadOptions::with_password("clave-segura"))
            .unwrap();
    assert!(!doc.is_encrypted());
    assert_eq!(doc.get_pages().len(), 2);
    assert!(doc.extract_text(&[1]).unwrap().contains("Secreto uno"));
    assert!(doc.extract_text(&[2]).unwrap().contains("Secreto dos"));

    // El PDF original no se modifica y sigue sin cifrar.
    let original = Document::load(&source).unwrap();
    assert!(!original.is_encrypted());

    // Entradas inválidas.
    assert!(matches!(
        run(
            "pdf.protect",
            ToolInput::new()
                .with("file", path_text(&source))
                .with("password", "")
        ),
        Err(ToolError::Invalid(_))
    ));
    // Volver a proteger un PDF cifrado falla.
    assert!(
        run(
            "pdf.protect",
            ToolInput::new()
                .with("file", path_text(&output))
                .with("password", "otra")
        )
        .is_err()
    );
}

#[test]
fn pdf_a_word_genera_docx_valido() {
    let dir = temp_dir("pdf_word");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Hola mundo", "A & B < C"]);
    let result = run(
        "pdf.pdf_to_word",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("base.docx");
    assert_eq!(result.files, vec![output.clone()]);
    let pdf_word_items = stats_items(&result);
    assert_eq!(
        pdf_word_items[0].label,
        t("tools.pdf.pdf_to_word.out.pages")
    );
    assert_eq!(pdf_word_items[0].value, "2");
    assert!(pdf_word_items[0].hero);
    for key in ["headings", "tables", "images"] {
        let label = t(&format!("tools.pdf.pdf_to_word.out.{key}"));
        assert!(
            pdf_word_items.iter().any(|item| item.label == label),
            "falta la métrica {key}"
        );
    }
    let bytes = fs::read(&output).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/styles.xml",
        "word/numbering.xml",
        "word/_rels/document.xml.rels",
    ] {
        assert!(archive.by_name(name).is_ok(), "falta {name}");
    }
    let mut document_xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document_xml)
        .unwrap();
    assert!(document_xml.contains("Hola mundo"));
    assert!(document_xml.contains("A &amp; B &lt; C"));
    assert!(document_xml.contains("<w:p>"));
    assert!(document_xml.contains("<w:br w:type=\"page\"/>"));
    let paragraphs = docxutil::read_docx_paragraphs(&bytes).unwrap();
    let texts: Vec<String> = paragraphs.iter().map(|p| p.plain_text()).collect();
    assert!(
        texts.iter().any(|line| line == "Hola mundo"),
        "párrafos: {texts:?}"
    );
    assert!(
        texts.iter().any(|line| line == "A & B < C"),
        "párrafos: {texts:?}"
    );
    let result_text = result.text.unwrap();
    assert!(result_text.contains(&format!("{}: 2", t("tools.pdf.pdf_to_word.out.pages"))));
    assert!(result_text.contains(&format!("{}: 0", t("tools.pdf.pdf_to_word.out.headings"))));
    assert!(result_text.contains(&format!(
        "{}: {}",
        t("tools.pdf.pdf_to_word.out.output"),
        output.display()
    )));
}

/// PDF A4 de dos páginas con título, párrafos, listas, tabla, enlace e imagen.
fn rich_pdf(path: &Path) {
    use crate::documents::pdfutil::FontKind;
    let mut builder = PdfBuilder::new();
    let color = (20, 20, 20);
    {
        let page = builder.add_a4_page();
        page.draw_text(FontKind::Bold, 24.0, 56.0, 80.0, color, "Informe de prueba");
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            140.0,
            color,
            "Este párrafo de prueba tiene varias líneas",
        );
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            158.0,
            color,
            "que deben unirse en un solo bloque de texto.",
        );
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            188.0,
            color,
            "Segundo párrafo con listas y una tabla",
        );
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            206.0,
            color,
            "para comprobar el analizador.",
        );
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            250.0,
            color,
            "• Primer elemento",
        );
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            268.0,
            color,
            "• Segundo elemento",
        );
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            292.0,
            color,
            "1. Paso numerado",
        );
        page.draw_text(FontKind::Regular, 12.0, 56.0, 310.0, color, "2. Otro paso");
        page.draw_text(
            FontKind::Regular,
            12.0,
            56.0,
            342.0,
            color,
            "Visita DUX ahora",
        );
        let table_rows: [(&str, &str, &str); 3] = [
            ("Producto", "Cantidad", "Precio"),
            ("Manzanas", "3", "2,50"),
            ("Peras", "10", "4,00"),
        ];
        for (index, (first, second, third)) in table_rows.iter().enumerate() {
            let baseline = 390.0 + index as f32 * 20.0;
            page.draw_text(FontKind::Regular, 12.0, 56.0, baseline, color, first);
            page.draw_text(FontKind::Regular, 12.0, 200.0, baseline, color, second);
            page.draw_text(FontKind::Regular, 12.0, 340.0, baseline, color, third);
        }
    }
    {
        let page = builder.add_a4_page();
        page.draw_text(
            FontKind::Bold,
            16.0,
            56.0,
            80.0,
            color,
            "Sección de columnas",
        );
        let left = [
            "Columna izquierda con texto",
            "que sigue en la siguiente",
            "línea y termina aquí.",
            "Fin de la izquierda.",
        ];
        let right = [
            "Columna derecha con texto",
            "que continúa de forma",
            "independiente y clara.",
            "Fin de la derecha.",
        ];
        for (index, line) in left.iter().enumerate() {
            let baseline = 130.0 + index as f32 * 18.0;
            page.draw_text(FontKind::Regular, 12.0, 56.0, baseline, color, line);
            page.draw_text(
                FontKind::Regular,
                12.0,
                320.0,
                baseline,
                color,
                right[index],
            );
        }
    }
    let mut doc = builder.build().unwrap();
    // Enlace sobre la palabra DUX desde una anotación /A /URI.
    let page_id = doc.get_pages()[&1];
    let baseline_top = 342.0_f32;
    let baseline_pdf = crate::documents::pdfutil::A4_HEIGHT - baseline_top;
    let prefix = FontKind::Regular.text_width("Visita ", 12.0);
    let link_width = FontKind::Regular.text_width("DUX", 12.0);
    let annot_id = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Link",
        "Rect" => vec![
            Object::Real(f64::from(56.0 + prefix - 1.0)),
            Object::Real(f64::from(baseline_pdf - 3.0)),
            Object::Real(f64::from(56.0 + prefix + link_width + 1.0)),
            Object::Real(f64::from(baseline_pdf + 12.0)),
        ],
        "Border" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(0)],
        "A" => dictionary! {
            "S" => "URI",
            "URI" => Object::String(b"https://dux.local/guia".to_vec(), lopdf::StringFormat::Literal),
        },
    });
    doc.get_object_mut(page_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
    // Imagen JPEG incrustada como XObject (DCTDecode) en la página 1.
    let mut jpeg = Vec::new();
    let pixels = image::RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([(x * 30) as u8, (y * 30) as u8, 120])
    });
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&pixels)
        .unwrap();
    let stream = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => 8,
            "Height" => 8,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "Filter" => "DCTDecode",
        },
        jpeg,
    );
    crate::documents::pdfutil::add_page_resource_object(
        &mut doc,
        page_id,
        b"XObject",
        b"Im0",
        Object::Stream(stream),
    )
    .unwrap();
    crate::documents::save_document(&mut doc, path).unwrap();
}

#[test]
fn pdf_a_docx_editable_con_estilos_tabla_enlace_e_imagen() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        let dir = temp_dir("pdf_docx_sin_pdfium");
        let source = dir.path().join("rico.pdf");
        fixture_pdf(&source, &["Hola"]);
        let error = run(
            "pdf.pdf_to_word",
            ToolInput::new().with("file", path_text(&source)),
        )
        .unwrap_err();
        assert!(matches!(error, ToolError::Failed(_)));
        assert!(error.to_string().contains("No se pudo leer el PDF."));
        return;
    }
    let dir = temp_dir("pdf_docx");
    let source = dir.path().join("rico.pdf");
    rich_pdf(&source);
    let result = run(
        "pdf.pdf_to_word",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("rico.docx");
    assert_eq!(result.files, vec![output.clone()]);
    let items = stats_items(&result);
    assert_eq!(items[0].label, t("tools.pdf.pdf_to_word.out.pages"));
    assert_eq!(items[0].value, "2");
    assert!(items[0].hero);
    for (key, value) in [("headings", "2"), ("tables", "1"), ("images", "1")] {
        let label = t(&format!("tools.pdf.pdf_to_word.out.{key}"));
        let item = items
            .iter()
            .find(|item| item.label == label)
            .unwrap_or_else(|| panic!("falta la métrica {key}"));
        assert_eq!(item.value, value, "{key}");
    }
    let text = result.text.unwrap();
    for fragment in [
        format!("{}: 2", t("tools.pdf.pdf_to_word.out.pages")),
        format!("{}: 2", t("tools.pdf.pdf_to_word.out.headings")),
        format!("{}: 1", t("tools.pdf.pdf_to_word.out.tables")),
        format!("{}: 1", t("tools.pdf.pdf_to_word.out.images")),
        format!(
            "{}: {}",
            t("tools.pdf.pdf_to_word.out.output"),
            output.display()
        ),
    ] {
        assert!(text.contains(&fragment), "falta '{fragment}' en: {text}");
    }
    assert!(!text.contains(&t("tools.pdf.pdf_to_word.out.scanned")));

    let bytes = fs::read(&output).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
    let mut entries = std::collections::BTreeSet::new();
    for index in 0..archive.len() {
        entries.insert(archive.by_index(index).unwrap().name().unwrap().to_string());
    }
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/styles.xml",
        "word/numbering.xml",
        "word/_rels/document.xml.rels",
        "word/media/image1.jpg",
    ] {
        assert!(entries.contains(name), "falta {name} en {entries:?}");
    }
    fn read_entry<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>, name: &str) -> String {
        let mut content = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        content
    }
    let document_xml = read_entry(&mut archive, "word/document.xml");
    assert!(document_xml.contains("<w:pStyle w:val=\"Heading1\"/>"));
    assert!(document_xml.contains("<w:pStyle w:val=\"Heading2\"/>"));
    assert!(document_xml.contains("<w:tbl>"));
    assert!(document_xml.contains("<w:tr>"));
    assert!(document_xml.contains("<w:hyperlink r:id=\"rId"));
    assert!(document_xml.contains("<w:drawing>"));
    assert!(document_xml.contains("<w:numPr>"));
    assert!(document_xml.contains("<w:numId w:val=\"1\"/>"));
    assert!(document_xml.contains("<w:numId w:val=\"3\"/>"));
    assert!(document_xml.contains("<w:br w:type=\"page\"/>"));
    assert!(!document_xml.contains("Heading3"));
    assert!(
        document_xml.contains("<w:pgSz w:w=\"11906\" w:h=\"16838\"/>"),
        "tamaño de página A4 en twips"
    );
    let styles_xml = read_entry(&mut archive, "word/styles.xml");
    for style in [
        "Normal",
        "Heading1",
        "Heading2",
        "Heading3",
        "ListBullet",
        "ListNumber",
        "TableGrid",
    ] {
        assert!(
            styles_xml.contains(&format!("w:styleId=\"{style}\"")),
            "falta el estilo {style}"
        );
    }
    let numbering_xml = read_entry(&mut archive, "word/numbering.xml");
    assert!(numbering_xml.contains("w:abstractNumId=\"0\""));
    assert!(numbering_xml.contains("w:abstractNumId=\"1\""));
    assert!(numbering_xml.contains("w:numId=\"3\""));
    let rels_xml = read_entry(&mut archive, "word/_rels/document.xml.rels");
    assert!(rels_xml.contains("Target=\"styles.xml\""));
    assert!(rels_xml.contains("Target=\"numbering.xml\""));
    assert!(rels_xml.contains("Target=\"media/image1.jpg\""));
    assert!(rels_xml.contains("Target=\"https://dux.local/guia\" TargetMode=\"External\""));
    // Cada relación interna apunta a una entrada presente del zip.
    let mut target = String::new();
    for chunk in rels_xml.split("Target=\"").skip(1) {
        target.clear();
        for ch in chunk.chars() {
            if ch == '"' {
                break;
            }
            target.push(ch);
        }
        if target.starts_with("http") {
            continue;
        }
        let path_in_zip = format!("word/{target}");
        assert!(
            entries.contains(&path_in_zip),
            "la relación apunta a {path_in_zip}, que no existe"
        );
    }
    // Los r:embed / r:id del documento existen en las relaciones.
    for marker in ["r:embed=\"", "r:id=\""] {
        for chunk in document_xml.split(marker).skip(1) {
            let id: String = chunk.chars().take_while(|ch| *ch != '"').collect();
            assert!(
                rels_xml.contains(&format!("Id=\"{id}\"")),
                "relación {id} no declarada"
            );
        }
    }
    let content_types = read_entry(&mut archive, "[Content_Types].xml");
    for part in [
        "/word/document.xml",
        "/word/styles.xml",
        "/word/numbering.xml",
    ] {
        assert!(
            content_types.contains(&format!("PartName=\"{part}\"")),
            "falta el tipo de {part}"
        );
    }
    assert!(content_types.contains("Extension=\"jpg\" ContentType=\"image/jpeg\""));
    assert!(content_types.contains("Extension=\"png\" ContentType=\"image/png\""));

    let paragraphs = docxutil::read_docx_paragraphs(&bytes).unwrap();
    let texts: Vec<String> = paragraphs.iter().map(|p| p.plain_text()).collect();
    let joined = texts.join("\n");
    for expected in [
        "Informe de prueba",
        "Este párrafo de prueba tiene varias líneas que deben unirse en un solo bloque de texto.",
        "Segundo párrafo con listas y una tabla para comprobar el analizador.",
        "Primer elemento",
        "Segundo elemento",
        "Paso numerado",
        "Otro paso",
        "Producto\tCantidad\tPrecio",
        "Manzanas\t3\t2,50",
        "Peras\t10\t4,00",
        "Visita DUX ahora",
        "Sección de columnas",
    ] {
        assert!(
            joined.contains(expected),
            "falta '{expected}' en:\n{joined}"
        );
    }

    // Páginas concretas: solo la 2 y con salida personalizada.
    let page2 = dir.path().join("solo-dos.docx");
    let only = run(
        "pdf.pdf_to_word",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "2")
            .with("output", path_text(&page2)),
    )
    .unwrap();
    assert_eq!(only.files, vec![page2.clone()]);
    let only_bytes = fs::read(&page2).unwrap();
    let only_paras = docxutil::read_docx_paragraphs(&only_bytes).unwrap();
    let only_text: String = only_paras
        .iter()
        .map(|p| p.plain_text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(only_text.contains("Sección de columnas"));
    assert!(!only_text.contains("Informe de prueba"));
    assert_eq!(stats_items(&only)[0].value, "1");

    // Errores de entrada.
    for input in [
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "9"),
        ToolInput::new().with("file", path_text(&dir.path().join("no.pdf"))),
    ] {
        assert!(matches!(
            run("pdf.pdf_to_word", input),
            Err(ToolError::Invalid(_))
        ));
    }
}

#[test]
fn pdf_a_markdown_con_tabla_listas_enlace_e_imagenes() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("pdf_md");
    let source = dir.path().join("rico.pdf");
    rich_pdf(&source);
    let result = run(
        "pdf.pdf_to_markdown",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let markdown_path = dir.path().join("rico.md");
    let images_dir = dir.path().join("rico_files");
    let image_path = images_dir.join("imagen-1.jpg");
    assert_eq!(
        result.files,
        vec![markdown_path.clone(), image_path.clone()]
    );
    assert_eq!(result.folder.as_deref(), Some(images_dir.as_path()));
    let items = files_items(&result);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].name, "rico.md");
    assert_eq!(items[1].name, "imagen-1.jpg");
    let markdown = fs::read_to_string(&markdown_path).unwrap();
    for fragment in [
        "# Informe de prueba",
        "Este párrafo de prueba tiene varias líneas que deben unirse en un solo bloque de texto.",
        "Visita [DUX](https://dux.local/guia) ahora",
        "- Primer elemento",
        "- Segundo elemento",
        "1. Paso numerado",
        "1. Otro paso",
        "| Producto | Cantidad | Precio |\n| --- | --- | --- |\n| Manzanas | 3 | 2,50 |\n| Peras | 10 | 4,00 |",
        "![Imagen 1](rico_files/imagen-1.jpg)",
        "---",
        "## Sección de columnas",
        "Columna izquierda con texto",
        "Columna derecha con texto",
    ] {
        assert!(
            markdown.contains(fragment),
            "falta '{fragment}' en:\n{markdown}"
        );
    }
    assert_eq!(markdown.matches("\n\n---\n\n").count(), 1);
    let image_bytes = fs::read(&image_path).unwrap();
    assert!(image_bytes.starts_with(&[0xFF, 0xD8]), "JPEG incrustado");
    let text = result.text.unwrap();
    for fragment in [
        format!("{}: 2", t("tools.pdf.pdf_to_markdown.out.pages")),
        format!("{}: 2", t("tools.pdf.pdf_to_markdown.out.headings")),
        format!("{}: 4", t("tools.pdf.pdf_to_markdown.out.lists")),
        format!("{}: 1", t("tools.pdf.pdf_to_markdown.out.tables")),
        format!(
            "{}: {}",
            t("tools.pdf.pdf_to_markdown.out.output"),
            markdown_path.display()
        ),
    ] {
        assert!(text.contains(&fragment), "falta '{fragment}' en: {text}");
    }

    // Solo la página 2 y salida personalizada: sin imágenes ni separador de página.
    let page2 = dir.path().join("solo-dos.md");
    let only = run(
        "pdf.pdf_to_markdown",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "2")
            .with("output", path_text(&page2)),
    )
    .unwrap();
    assert_eq!(only.files, vec![page2.clone()]);
    assert!(only.folder.is_none());
    let only_md = fs::read_to_string(&page2).unwrap();
    assert!(only_md.contains("## Sección de columnas"));
    assert!(!only_md.contains("Informe de prueba"));
    assert!(!only_md.contains("\n\n---\n\n"));
    assert!(!only_md.contains("![Imagen"));
    assert!(!dir.path().join("solo-dos_files").exists());

    // Errores de entrada.
    assert!(matches!(
        run(
            "pdf.pdf_to_markdown",
            ToolInput::new()
                .with("file", path_text(&source))
                .with("pages", "0-9")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run("pdf.pdf_to_markdown", ToolInput::new()),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn pdf_escaneado_se_inserta_como_imagen_sin_ocr() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("pdf_escaneado");
    let source = dir.path().join("escaneado.pdf");
    let mut builder = PdfBuilder::new();
    {
        let page = builder.add_a4_page();
        page.fill_rect(60.0, 60.0, 200.0, 80.0, (200, 30, 30));
        page.fill_rect(60.0, 200.0, 300.0, 20.0, (30, 30, 200));
    }
    builder.save(&source).unwrap();

    let word = run(
        "pdf.pdf_to_word",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let docx = dir.path().join("escaneado.docx");
    assert_eq!(word.files, vec![docx.clone()]);
    let items = stats_items(&word);
    let scanned_label = t("tools.pdf.pdf_to_word.out.scanned");
    let scanned_item = items
        .iter()
        .find(|item| item.label == scanned_label)
        .expect("aviso de páginas sin texto");
    assert_eq!(scanned_item.value, "1");
    let text = word.text.unwrap();
    assert!(text.contains(&format!("{scanned_label}: 1")), "{text}");
    let bytes = fs::read(&docx).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let names: Vec<String> = (0..archive.len())
        .map(|index| archive.by_index(index).unwrap().name().unwrap().to_string())
        .collect();
    assert!(
        names.iter().any(|name| name == "word/media/image1.png"),
        "imagen de página: {names:?}"
    );
    let mut document_xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document_xml)
        .unwrap();
    assert!(document_xml.contains("<w:drawing>"));
    assert!(document_xml.contains("r:embed=\"rId3\""));
    assert!(docxutil::read_docx_paragraphs(&bytes).unwrap().is_empty());

    let markdown = run(
        "pdf.pdf_to_markdown",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let md_path = dir.path().join("escaneado.md");
    let image_path = dir.path().join("escaneado_files").join("imagen-1.png");
    assert_eq!(markdown.files, vec![md_path.clone(), image_path.clone()]);
    let md_text = fs::read_to_string(&md_path).unwrap();
    assert_eq!(md_text.trim(), "![Imagen 1](escaneado_files/imagen-1.png)");
    let image = image::open(&image_path).unwrap();
    assert_eq!(image.dimensions(), (794, 1123));
}

#[test]
fn pdf_strip_metadata_quita_info_y_xmp_y_conserva_contenido() {
    let dir = temp_dir("pdf_meta");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Contenido intacto"]);
    let mut doc = Document::load(&source).unwrap();
    let info_id = doc.add_object(dictionary! {
        "Title" => crate::documents::pdfutil::pdf_text_object("Título secreto"),
        "Author" => crate::documents::pdfutil::pdf_text_object("Ana Autora"),
        "Producer" => crate::documents::pdfutil::pdf_text_object("DUX"),
    });
    doc.trailer.set("Info", Object::Reference(info_id));
    let xmp_id = doc.add_object(Object::Stream(Stream::new(
        dictionary! {
            "Type" => "Metadata",
            "Subtype" => "XML",
        },
        b"<x:xmpmeta>secreto-xmp</x:xmpmeta>".to_vec(),
    )));
    let catalog_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    let catalog = doc
        .get_object_mut(catalog_id)
        .unwrap()
        .as_dict_mut()
        .unwrap();
    catalog.set("Metadata", Object::Reference(xmp_id));
    catalog.set("PieceInfo", Object::Dictionary(Dictionary::new()));
    let dirty = dir.path().join("sucia.pdf");
    doc.save(&dirty).unwrap();
    let before_text = Document::load(&dirty).unwrap().extract_text(&[1]).unwrap();
    assert!(before_text.contains("Contenido intacto"));

    let result = run(
        "pdf.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty)),
    )
    .unwrap();
    let output = dir.path().join("sucia-sin-metadatos.pdf");
    assert_eq!(result.files, vec![output.clone()]);
    let items = stats_items(&result);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].label, t("tools.pdf.strip_metadata.out.count"));
    // 3 campos de /Info + XMP + PieceInfo.
    assert_eq!(items[0].value, "5");
    assert!(items[0].hero);
    assert_eq!(items[1].label, t("tools.pdf.strip_metadata.out.before"));
    assert_eq!(items[2].label, t("tools.pdf.strip_metadata.out.after"));
    let text = result.text.unwrap();
    for key in ["title", "author", "producer", "xmp", "piece_info"] {
        let label = t(&format!("tools.pdf.strip_metadata.out.{key}"));
        assert!(text.contains(&label), "falta '{label}' en: {text}");
    }
    assert!(text.contains(&format!("{}: 5", t("tools.pdf.strip_metadata.out.count"))));
    assert!(text.contains(&format!(
        "{}: {}",
        t("tools.pdf.strip_metadata.out.output"),
        output.display()
    )));

    let clean = Document::load(&output).unwrap();
    assert!(clean.trailer.get(b"Info").is_err());
    let catalog = clean.catalog().unwrap();
    assert!(catalog.get(b"Metadata").is_err());
    assert!(catalog.get(b"PieceInfo").is_err());
    let after_text = clean.extract_text(&[1]).unwrap();
    assert_eq!(after_text.trim(), before_text.trim());
    let raw = fs::read(&output).unwrap();
    let raw_text = String::from_utf8_lossy(&raw);
    assert!(!raw_text.contains("xmpmeta"));
    assert!(!raw_text.contains("Título secreto"));
    assert!(!raw_text.contains("Ana Autora"));

    // Un PDF ya limpio no tiene nada que quitar.
    let again = run(
        "pdf.strip_metadata",
        ToolInput::new()
            .with("file", path_text(&output))
            .with("output", path_text(&dir.path().join("limpio2.pdf"))),
    )
    .unwrap();
    let again_items = stats_items(&again);
    assert_eq!(again_items[0].value, "0");
    let again_text = again.text.unwrap();
    assert!(again_text.contains(&t("tools.pdf.strip_metadata.out.none")));

    // PDF cifrado: error humano.
    let protected = dir.path().join("protegido.pdf");
    run(
        "pdf.protect",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("password", "clave")
            .with("output", path_text(&protected)),
    )
    .unwrap();
    let error = run(
        "pdf.strip_metadata",
        ToolInput::new().with("file", path_text(&protected)),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Failed(_)));
    assert!(error.to_string().contains("protegido con contraseña"));
}

/// DOCX mínimo con `docProps/core.xml`, `app.xml` y `custom.xml` llenos de metadatos.
fn dirty_docx(path: &Path) {
    let document_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>\
<w:p><w:r><w:t>Hola DOCX</w:t></w:r></w:p></w:body></w:document>";
    let core = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<dc:title>Título secreto</dc:title><dc:creator>Ana</dc:creator><cp:lastModifiedBy>Luis</cp:lastModifiedBy>\
<dc:subject>Asunto</dc:subject><dc:description>Descripción</dc:description><cp:keywords>uno, dos</cp:keywords>\
<cp:category>Categoría</cp:category><dcterms:created xsi:type=\"dcterms:W3CDTF\">2026-01-01T00:00:00Z</dcterms:created>\
<dcterms:modified xsi:type=\"dcterms:W3CDTF\">2026-01-02T00:00:00Z</dcterms:modified></cp:coreProperties>";
    let app = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\">\
<Application>Microsoft Office Word</Application><Company>Empresa X</Company></Properties>";
    let custom = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/custom-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\">\
<property fmtid=\"{D5CDD505-2E9C-101B-9397-08002B2CF9AE}\" pid=\"2\" name=\"Proyecto\"><vt:lpwstr>Secreto</vt:lpwstr></property></Properties>";
    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
<Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
<Override PartName=\"/docProps/custom.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.custom-properties+xml\"/>\
</Types>";
    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
<Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/>\
<Relationship Id=\"rId4\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties\" Target=\"docProps/custom.xml\"/>\
</Relationships>";
    let document_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>";
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, content) in [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", root_rels),
        ("word/document.xml", document_xml),
        ("word/_rels/document.xml.rels", document_rels),
        ("docProps/core.xml", core),
        ("docProps/app.xml", app),
        ("docProps/custom.xml", custom),
    ] {
        writer.start_file(name, options).unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    fs::write(path, writer.finish().unwrap().into_inner()).unwrap();
}

#[test]
fn docx_blocks_apaisado_y_saltos_de_pagina() {
    use super::layout::{Block, Run};
    let dir = temp_dir("docx_bloques");
    let output = dir.path().join("apaisado.docx");
    let run = |text: &str| Run {
        text: text.to_string(),
        bold: false,
        italic: false,
        url: None,
    };
    let blocks = [
        Block::Heading {
            level: 2,
            runs: vec![run("Título")],
        },
        Block::Paragraph {
            runs: vec![run("Cuerpo")],
        },
        Block::PageBreak,
        Block::ListItem {
            ordered: true,
            indent: 1,
            runs: vec![run("Punto")],
        },
    ];
    docxutil::write_docx_blocks(&output, &blocks, (841.89, 595.28)).unwrap();
    let bytes = fs::read(&output).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("<w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/>"));
    assert!(xml.contains("<w:pStyle w:val=\"Heading2\"/>"));
    assert!(xml.contains("<w:br w:type=\"page\"/>"));
    assert!(xml.contains("<w:ilvl w:val=\"1\"/>"));
    let paragraphs = docxutil::read_docx_paragraphs(&bytes).unwrap();
    let texts: Vec<String> = paragraphs.iter().map(|p| p.plain_text()).collect();
    assert!(texts.contains(&"Título".to_string()));
    assert!(texts.contains(&"Cuerpo".to_string()));
    assert!(texts.contains(&"Punto".to_string()));
}

#[test]
fn docx_strip_metadata_vacia_docprops_y_conserva_el_documento() {
    let dir = temp_dir("docx_meta");
    let source = dir.path().join("doc.docx");
    dirty_docx(&source);
    let original = fs::read(&source).unwrap();
    let result = run(
        "doc.docx_strip_metadata",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("doc-sin-metadatos.docx");
    assert_eq!(result.files, vec![output.clone()]);
    let items = stats_items(&result);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].label, t("tools.doc.docx_strip_metadata.out.count"));
    assert_eq!(items[0].value, "12");
    assert!(items[0].hero);
    let title_label = t("tools.doc.docx_strip_metadata.out.title");
    assert!(
        items[0]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains(&title_label))
    );
    assert_eq!(items[1].label, t("tools.doc.docx_strip_metadata.out.saved"));
    assert_eq!(items[1].value, "doc-sin-metadatos.docx");
    let text = result.text.unwrap();
    for key in [
        "title",
        "author",
        "last_modified_by",
        "subject",
        "keywords",
        "description",
        "category",
        "created",
        "modified",
        "application",
        "company",
        "custom",
    ] {
        let label = t(&format!("tools.doc.docx_strip_metadata.out.{key}"));
        assert!(text.contains(&label), "falta '{label}' en: {text}");
    }
    assert!(text.contains(&format!(
        "{}: 12",
        t("tools.doc.docx_strip_metadata.out.count")
    )));

    let bytes = fs::read(&output).unwrap();
    let mut original_archive = ZipArchive::new(Cursor::new(original.as_slice())).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    assert_eq!(archive.len(), original_archive.len());
    for index in 0..archive.len() {
        let name = archive.by_index(index).unwrap().name().unwrap().to_string();
        assert_eq!(
            name,
            original_archive.by_index(index).unwrap().name().unwrap()
        );
    }
    let read = |archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str| -> Vec<u8> {
        let mut content = Vec::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        content
    };
    let core = String::from_utf8(read(&mut archive, "docProps/core.xml")).unwrap();
    assert!(core.contains("<cp:coreProperties"));
    assert!(core.contains("/>"));
    for secret in ["Título secreto", "Ana", "Luis", "uno, dos", "2026-01-01"] {
        assert!(!core.contains(secret), "queda '{secret}' en core.xml");
    }
    let app = String::from_utf8(read(&mut archive, "docProps/app.xml")).unwrap();
    assert!(!app.contains("Microsoft Office Word"));
    assert!(!app.contains("Empresa X"));
    assert!(app.contains("<Properties"));
    let custom = String::from_utf8(read(&mut archive, "docProps/custom.xml")).unwrap();
    assert!(!custom.contains("Proyecto"));
    assert!(!custom.contains("Secreto"));
    assert!(custom.contains("<Properties"));
    // El documento y las relaciones se copian tal cual.
    let document_after = read(&mut archive, "word/document.xml");
    let document_before = {
        let mut content = Vec::new();
        original_archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        content
    };
    assert_eq!(document_after, document_before);
    let rels = String::from_utf8(read(&mut archive, "word/_rels/document.xml.rels")).unwrap();
    assert!(rels.contains("Relationships"));
    let paragraphs = docxutil::read_docx_paragraphs(&bytes).unwrap();
    assert_eq!(paragraphs[0].plain_text(), "Hola DOCX");

    // Un DOCX ya limpio no tiene campos que quitar.
    let again = run(
        "doc.docx_strip_metadata",
        ToolInput::new()
            .with("file", path_text(&output))
            .with("output", path_text(&dir.path().join("limpio2.docx"))),
    )
    .unwrap();
    let again_text = again.text.clone().unwrap_or_default();
    let again_items = stats_items(&again);
    let none = t("tools.doc.docx_strip_metadata.out.none");
    assert_eq!(again_items[0].value, "0");
    assert_eq!(again_items[0].detail.as_deref(), Some(none.as_str()));
    assert_eq!(again_items[1].value, "limpio2.docx");
    assert!(again_text.contains(&none));

    // Un archivo que no es DOCX falla como entrada inválida.
    let bad = dir.path().join("malo.docx");
    fs::write(&bad, b"no es un docx").unwrap();
    assert!(matches!(
        run(
            "doc.docx_strip_metadata",
            ToolInput::new().with("file", path_text(&bad))
        ),
        Err(ToolError::Invalid(_))
    ));
    // Entrada obligatoria.
    assert!(matches!(
        run("doc.docx_strip_metadata", ToolInput::new()),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn word_a_pdf_respeta_parrafos_formato_y_tablas() {
    let dir = temp_dir("word_pdf");
    let source = dir.path().join("doc.docx");
    write_raw_docx(&source, rich_docx_body());
    let result = run(
        "doc.word_to_pdf",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("doc.pdf");
    assert_eq!(result.files, vec![output.clone()]);
    let doc = Document::load(&output).unwrap();
    assert!(!doc.get_pages().is_empty());
    let generated_pages = doc.get_pages().len();
    let word_items = stats_items(&result);
    assert_eq!(word_items.len(), 2);
    assert_eq!(word_items[0].label, t("tools.doc.word_to_pdf.out.pages"));
    assert_eq!(word_items[0].value, generated_pages.to_string());
    assert!(word_items[0].hero);
    assert_eq!(
        word_items[1].label,
        t("tools.doc.word_to_pdf.out.paragraphs")
    );
    assert_eq!(word_items[1].value, "5");
    let all = doc
        .extract_text(&(1..=doc.get_pages().len() as u32).collect::<Vec<_>>())
        .unwrap();
    for fragment in [
        "Negrita",
        "texto normal",
        "Cursiva grande",
        "canción",
        "ñandú",
        "Celda A",
        "Celda B",
        "Final",
    ] {
        assert!(all.contains(fragment), "falta '{fragment}' en: {all}");
    }
    let content = page_content(&output, 1);
    assert!(content.contains("/F2"), "debe usar Helvetica-Bold");
    assert!(content.contains("/F3"), "debe usar Helvetica-Oblique");
    // El tamaño de 28 medios puntos (14 pt) debe aparecer en el content stream.
    assert!(content.contains(" 14 Tf"));
    assert!(
        result
            .text
            .unwrap()
            .contains(&format!("{}: 5", t("tools.doc.word_to_pdf.out.paragraphs")))
    );

    // Un DOCX inválido falla con error de entrada.
    let bad = dir.path().join("malo.docx");
    fs::write(&bad, b"no es un docx").unwrap();
    assert!(matches!(
        run(
            "doc.word_to_pdf",
            ToolInput::new().with("file", path_text(&bad))
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn docx_a_txt_con_tablas_y_parrafos() {
    let dir = temp_dir("docx_txt");
    let source = dir.path().join("doc.docx");
    write_raw_docx(&source, rich_docx_body());
    let result = run(
        "doc.docx_to_txt",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("doc.txt");
    assert_eq!(result.files, vec![output.clone()]);
    let content = fs::read_to_string(&output).unwrap();
    assert_eq!(code_source(&result), content.as_str());
    let lines: Vec<&str> = content.lines().collect();
    assert!(lines.contains(&"Negrita y texto normal"));
    assert!(lines.contains(&"Cursiva grande"));
    assert!(lines.contains(&"Con acentos: canción y ñandú"));
    assert!(lines.contains(&"Celda A\tCelda B"));
    assert!(lines.contains(&"Final"));
    assert!(
        result
            .text
            .unwrap()
            .contains(&format!("{}: 5", t("tools.doc.docx_to_txt.out.paragraphs")))
    );
}

#[test]
fn txt_a_pdf_detecta_utf8_latin1_y_ajusta_lineas() {
    let dir = temp_dir("txt_pdf");
    let source = dir.path().join("texto.txt");
    let mut content = String::from("Canción de prueba ñandú\r\n\r\n");
    for index in 0..90 {
        content.push_str(&format!(
            "Línea {index} con bastante texto para forzar el ajuste automático de líneas dentro de la página de ancho A4 y seguir escribiendo palabras hasta completar varias líneas.\n"
        ));
    }
    fs::write(&source, content.as_bytes()).unwrap();
    let result = run(
        "doc.txt_to_pdf",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("texto.pdf");
    assert_eq!(result.files, vec![output.clone()]);
    let doc = Document::load(&output).unwrap();
    let pages = doc.get_pages().len();
    assert!(pages >= 3, "debía ocupar varias páginas, tiene {pages}");
    let txt_hero = hero(&result);
    assert_eq!(txt_hero.label, t("tools.doc.txt_to_pdf.out.pages"));
    assert_eq!(txt_hero.value, pages.to_string());
    let all = doc
        .extract_text(&(1..=pages as u32).collect::<Vec<_>>())
        .unwrap();
    assert!(all.contains("Canción"));
    assert!(all.contains("ñandú"));
    assert!(all.contains("Línea 0"));
    assert!(all.contains("Línea 89"));

    // Latin-1 si no es UTF-8 válido.
    let latin = dir.path().join("latin.txt");
    fs::write(&latin, b"Ma\xf1ana\r\nl\xednea dos\r\n").unwrap();
    let output_latin = dir.path().join("latin.pdf");
    let latin_result = run(
        "doc.txt_to_pdf",
        ToolInput::new()
            .with("file", path_text(&latin))
            .with("output", path_text(&output_latin)),
    )
    .unwrap();
    assert_eq!(hero(&latin_result).value, "1");
    let doc = Document::load(&output_latin).unwrap();
    let all = doc.extract_text(&[1]).unwrap();
    assert!(all.contains("Mañana"));
    assert!(all.contains("línea dos"));
}

#[test]
fn markdown_a_pdf_soporta_subconjunto() {
    let dir = temp_dir("md_pdf");
    let source = dir.path().join("doc.md");
    let mut markdown = String::from(
        "# Título principal\n\n\
         ## Sección dos\n\n\
         Un párrafo con **texto en negrita**, *texto en cursiva* y `código` en línea.\n\n\
         ### Lista y cita\n\n\
         - Elemento uno\n\
         - Elemento dos\n\n\
         1. Primer paso\n\
         2. Segundo paso\n\n\
         > Cita importante y breve\n\n\
         ```\n\
         fn main() {\n\
             println!(\"hola\");\n\
         }\n\
         ```\n\n\
         ---\n\n",
    );
    for index in 0..70 {
        markdown.push_str(&format!(
            "Relleno {index}: párrafo largo con varias palabras para que el documento ocupe más de una página al convertirse a PDF.\n\n"
        ));
    }
    fs::write(&source, markdown.as_bytes()).unwrap();
    let result = run(
        "doc.markdown_to_pdf",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("doc.pdf");
    assert_eq!(result.files, vec![output.clone()]);
    let doc = Document::load(&output).unwrap();
    let pages = doc.get_pages().len();
    assert!(pages >= 2, "debía ocupar varias páginas, tiene {pages}");
    let md_hero = hero(&result);
    assert_eq!(md_hero.label, t("tools.doc.markdown_to_pdf.out.pages"));
    assert_eq!(md_hero.value, pages.to_string());
    let all = doc
        .extract_text(&(1..=pages as u32).collect::<Vec<_>>())
        .unwrap();
    for fragment in [
        "Título principal",
        "Sección dos",
        "texto en negrita",
        "texto en cursiva",
        "código",
        "Elemento uno",
        "Primer paso",
        "Cita importante",
        "fn main()",
        "println",
        "Relleno 0",
        "Relleno 69",
    ] {
        assert!(all.contains(fragment), "falta '{fragment}' en: {all}");
    }
    let content = page_content(&output, 1);
    assert!(
        content.contains("/F2"),
        "negrita/títulos con Helvetica-Bold"
    );
    assert!(
        content.contains("/F3"),
        "cursiva/citas con Helvetica-Oblique"
    );
    assert!(content.contains("/F5"), "código con Courier");
    assert!(result.text.unwrap().contains(&format!(
        "{}: {pages}",
        t("tools.doc.markdown_to_pdf.out.pages")
    )));
}

#[test]
fn markdown_a_pdf_enlaces_listas_y_estilos() {
    let dir = temp_dir("md_pdf_extra");
    let source = dir.path().join("extra.md");
    let markdown = "# Título con **negrita** y `código`\n\n\
        Un párrafo con *cursiva* y [enlace a DUX](https://dux.local/docs).\n\n\
        ## Lista anidada\n\n\
        - uno\n\
          - dentro\n\
        - dos\n\n\
        1. primero\n\
        2. segundo\n\n\
        > cita con **negrita**\n\n\
        ---\n\n\
        ### Tareas\n\n\
        - [x] hecha\n\
        - [ ] pendiente\n";
    fs::write(&source, markdown.as_bytes()).unwrap();
    let result = run(
        "doc.markdown_to_pdf",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("extra.pdf");
    assert_eq!(result.files, vec![output.clone()]);
    let doc = Document::load(&output).unwrap();
    let pages = doc.get_pages().len() as u32;
    assert_eq!(
        hero(&result).label,
        t("tools.doc.markdown_to_pdf.out.pages")
    );
    assert_eq!(hero(&result).value, pages.to_string());
    let all = doc.extract_text(&(1..=pages).collect::<Vec<_>>()).unwrap();
    for fragment in [
        "Título con negrita y código",
        "enlace a DUX",
        "https://dux.local/docs",
        "dentro",
        "primero",
        "segundo",
        "cita con negrita",
        "[x] hecha",
        "[ ] pendiente",
    ] {
        assert!(all.contains(fragment), "falta '{fragment}' en: {all}");
    }
    let content = page_content(&output, 1);
    assert!(content.contains("/F2"), "negrita con Helvetica-Bold");
    assert!(content.contains("/F3"), "cursiva con Helvetica-Oblique");
    assert!(content.contains("/F5"), "código con Courier");
}

#[test]
fn pdf_a_imagenes_con_pdfium() {
    let dir = temp_dir("pdf_imagenes");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Página uno", "Página dos"]);
    let folder = dir.path().join("imagenes");
    let result = run(
        "pdf.pdf_to_images",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "png")
            .with("dpi", "72")
            .with("output_folder", path_text(&folder)),
    );
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        let error = result.unwrap_err();
        assert!(matches!(error, ToolError::Failed(_)));
        assert!(error.to_string().contains("PDFium"));
        return;
    }
    let result = result.unwrap();
    assert_eq!(result.folder, Some(folder.clone()));
    assert_eq!(result.files.len(), 2);
    assert_eq!(result.files[0], folder.join("pagina-001.png"));
    assert_eq!(result.files[1], folder.join("pagina-002.png"));
    let image_items = files_items(&result);
    assert_eq!(image_items.len(), 2);
    assert_file_item(&image_items[0], "pagina-001.png", "PNG");
    assert_file_item(&image_items[1], "pagina-002.png", "PNG");
    for path in &result.files {
        let bytes = fs::read(path).unwrap();
        assert!(bytes.len() > 1000);
        let image = image::open(path).unwrap();
        let (width, height) = image.dimensions();
        assert_eq!((width, height), (595, 842));
    }
    assert!(
        result
            .text
            .unwrap()
            .contains(&format!("{}: 2", t("tools.pdf.pdf_to_images.out.pages")))
    );

    // Solo una página en JPG y a 72 ppp.
    let jpg_folder = dir.path().join("jpg");
    let jpg = run(
        "pdf.pdf_to_images",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "jpg")
            .with("dpi", "72")
            .with("quality", "80")
            .with("pages", "2")
            .with("output_folder", path_text(&jpg_folder)),
    )
    .unwrap();
    assert_eq!(jpg.files, vec![jpg_folder.join("pagina-002.jpg")]);
    let jpg_items = files_items(&jpg);
    assert_eq!(jpg_items.len(), 1);
    assert_file_item(&jpg_items[0], "pagina-002.jpg", "JPG");
    let image = image::open(&jpg.files[0]).unwrap();
    assert_eq!(image.dimensions(), (595, 842));

    // A 150 ppp crece el tamaño.
    let high_folder = dir.path().join("alta");
    let high = run(
        "pdf.pdf_to_images",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "png")
            .with("dpi", "150")
            .with("pages", "1")
            .with("output_folder", path_text(&high_folder)),
    )
    .unwrap();
    assert_file_item(&files_items(&high)[0], "pagina-001.png", "PNG");
    let image = image::open(&high.files[0]).unwrap();
    assert_eq!(image.dimensions(), (1240, 1754));

    for input in [
        ToolInput::new()
            .with("file", path_text(&source))
            .with("format", "gif"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("dpi", "100"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("quality", "0"),
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "9"),
    ] {
        assert!(matches!(
            run("pdf.pdf_to_images", input),
            Err(ToolError::Invalid(_))
        ));
    }
}

#[test]
fn vistas_auxiliares_de_archivos_y_estadisticas() {
    let dir = temp_dir("vistas");
    let pdf = dir.path().join("muestra.PDF");
    fs::write(&pdf, b"%PDF-1.5\n").unwrap();
    assert_eq!(super::file_kind(&pdf), "PDF");
    assert_eq!(super::file_kind(&dir.path().join("a.docx")), "DOCX");
    assert_eq!(super::file_kind(&dir.path().join("a.txt")), "TXT");
    assert_eq!(super::file_kind(&dir.path().join("a.png")), "PNG");
    assert_eq!(super::file_kind(&dir.path().join("a.jpeg")), "JPG");
    assert_eq!(super::file_kind(&dir.path().join("a.zip")), "ZIP");
    assert_eq!(super::file_kind(&dir.path().join("sin_extension")), "");
    let size = fs::metadata(&pdf).unwrap().len();
    let item = super::file_item(&pdf);
    assert_eq!(item.name, "muestra.PDF");
    assert_eq!(
        item.detail,
        format!("{} · PDF", dux_core::format::human_bytes(size))
    );
    assert!(item.glyph.is_none());
    let view = super::files_view(std::slice::from_ref(&pdf));
    match view {
        ResultView::Files(FilesView { items, folder }) => {
            assert_eq!(items, vec![item]);
            assert!(folder.is_none());
        }
        other => panic!("se esperaba vista Files, hay {other:?}"),
    }
    let view = super::stats_view(
        StatItem::new("Etiqueta", "3").hero(),
        vec![StatItem::new("Extra", "2")],
    );
    match view {
        ResultView::Stats(StatsView { items }) => {
            assert_eq!(items.len(), 2);
            assert!(items[0].hero);
            assert!(!items[1].hero);
        }
        other => panic!("se esperaba vista Stats, hay {other:?}"),
    }
}

#[test]
fn catalogo_documentos_respeta_nomenclatura() {
    let tools = super::tools();
    assert_eq!(tools.len(), 27, "herramientas de PDF y documentos");
    let mut ids = BTreeSet::new();
    for tool in &tools {
        let descriptor = tool.descriptor();
        assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
        assert!(
            descriptor.id.starts_with("pdf.") || descriptor.id.starts_with("doc."),
            "id fuera de la tanda: {}",
            descriptor.id
        );
        assert!(!descriptor.id.starts_with("image."));
        assert_eq!(descriptor.categories, &[Category::Pdf]);
        assert!(!descriptor.custom_view);
        assert_eq!(
            descriptor.name_key,
            format!("tools.{}.title", descriptor.id)
        );
        assert_eq!(
            descriptor.description_key,
            format!("tools.{}.description", descriptor.id)
        );
        let mut field_keys = BTreeSet::new();
        for field in descriptor.fields {
            assert!(
                field_keys.insert(field.key),
                "campo repetido en {}",
                descriptor.id
            );
            assert_eq!(
                field.label_key,
                format!("tools.{}.field.{}", descriptor.id, field.key)
            );
            if let Some(hint) = field.hint_key {
                assert!(
                    crate::field_aux_key_matches(hint, descriptor.id, field.key, "hint"),
                    "hint fuera de nomenclatura en {}: {hint}",
                    descriptor.id
                );
            }
            if let Some(placeholder) = field.placeholder_key {
                assert!(
                    crate::field_aux_key_matches(
                        placeholder,
                        descriptor.id,
                        field.key,
                        "placeholder"
                    ),
                    "placeholder fuera de nomenclatura en {}: {placeholder}",
                    descriptor.id
                );
            }
            if let FieldKind::Choice(choices) = field.kind {
                assert!(!choices.is_empty(), "choice vacío en {}", descriptor.id);
                for choice in choices {
                    assert_eq!(
                        choice.label_key,
                        format!("tools.{}.opt.{}", descriptor.id, choice.value),
                        "opción de {}",
                        descriptor.id
                    );
                }
                if let Some(default) = field.default {
                    assert!(
                        choices.iter().any(|choice| choice.value == default),
                        "valor por defecto inválido en {}.{}",
                        descriptor.id,
                        field.key
                    );
                }
            }
            if let FieldKind::Bool = field.kind
                && let Some(default) = field.default
            {
                assert!(matches!(default, "true" | "false"));
            }
        }
    }
    assert_eq!(ids.len(), 27);
    for expected in [
        "pdf.merge",
        "pdf.split",
        "pdf.compress",
        "pdf.pdf_to_word",
        "doc.word_to_pdf",
        "pdf.pdf_to_images",
        "pdf.extract_pages",
        "pdf.remove_pages",
        "pdf.reorder_pages",
        "pdf.rotate_pages",
        "pdf.watermark",
        "pdf.page_numbers",
        "pdf.protect",
        "pdf.extract_text",
        "pdf.metadata",
        "doc.docx_to_txt",
        "doc.txt_to_pdf",
        "doc.markdown_to_pdf",
        "pdf.sign",
        "pdf.strip_metadata",
        "pdf.pdf_to_markdown",
        "doc.docx_strip_metadata",
        "pdf.crop",
        "pdf.repair",
        "pdf.compare",
        "pdf.pdf_to_excel",
        "pdf.pdf_to_powerpoint",
    ] {
        assert!(ids.contains(expected), "falta {expected}");
    }
}

#[test]
fn claves_i18n_de_documentos_existen_en_los_idiomas() {
    let documented: BTreeSet<String> = crate::locale_keys();
    let mut required: BTreeSet<String> = BTreeSet::new();
    for key in [
        "tools.pdf.filter.pdf",
        "tools.pdf.filter.docx",
        "tools.pdf.filter.txt",
        "tools.pdf.filter.md",
        "tools.pdf.filter.xlsx",
        "tools.pdf.filter.pptx",
    ] {
        required.insert(key.to_string());
    }
    for tool in super::tools() {
        let descriptor = tool.descriptor();
        required.insert(descriptor.name_key.to_string());
        required.insert(descriptor.description_key.to_string());
        for field in descriptor.fields {
            required.insert(field.label_key.to_string());
            if let Some(hint) = field.hint_key {
                required.insert(hint.to_string());
            }
            if let Some(placeholder) = field.placeholder_key {
                required.insert(placeholder.to_string());
            }
            if let FieldKind::Choice(choices) = field.kind {
                for choice in choices {
                    required.insert(choice.label_key.to_string());
                }
            }
        }
    }
    for key in RUNTIME_KEYS {
        required.insert((*key).to_string());
    }
    let missing: Vec<&String> = required.difference(&documented).collect();
    assert!(missing.is_empty(), "claves sin traducir: {missing:#?}");
}

const RUNTIME_KEYS: &[&str] = &[
    "tools.pdf.merge.progress",
    "tools.pdf.merge.out.files",
    "tools.pdf.merge.out.pages",
    "tools.pdf.merge.out.output",
    "tools.pdf.split.progress",
    "tools.pdf.split.out.parts",
    "tools.pdf.split.out.folder",
    "tools.pdf.extract_pages.progress",
    "tools.pdf.extract_pages.out.pages",
    "tools.pdf.extract_pages.out.output",
    "tools.pdf.remove_pages.out.removed",
    "tools.pdf.remove_pages.out.pages",
    "tools.pdf.remove_pages.out.output",
    "tools.pdf.reorder_pages.out.pages",
    "tools.pdf.reorder_pages.out.output",
    "tools.pdf.rotate_pages.progress",
    "tools.pdf.rotate_pages.out.pages",
    "tools.pdf.rotate_pages.out.angle",
    "tools.pdf.rotate_pages.out.output",
    "tools.pdf.watermark.progress",
    "tools.pdf.watermark.out.pages",
    "tools.pdf.watermark.out.output",
    "tools.pdf.page_numbers.progress",
    "tools.pdf.page_numbers.label.page",
    "tools.pdf.page_numbers.label.of",
    "tools.pdf.page_numbers.out.pages",
    "tools.pdf.page_numbers.out.output",
    "tools.pdf.protect.progress",
    "tools.pdf.protect.out.encrypted",
    "tools.pdf.protect.out.output",
    "tools.pdf.sign.progress",
    "tools.pdf.sign.label.signed",
    "tools.pdf.sign.label.date",
    "tools.pdf.sign.out.signed",
    "tools.pdf.sign.out.pages",
    "tools.pdf.sign.out.output",
    "tools.pdf.compress.progress",
    "tools.pdf.compress.out.before",
    "tools.pdf.compress.out.after",
    "tools.pdf.compress.out.saved",
    "tools.pdf.compress.out.output",
    "tools.pdf.pdf_to_word.progress",
    "tools.pdf.pdf_to_word.out.pages",
    "tools.pdf.pdf_to_word.out.headings",
    "tools.pdf.pdf_to_word.out.tables",
    "tools.pdf.pdf_to_word.out.images",
    "tools.pdf.pdf_to_word.out.scanned",
    "tools.pdf.pdf_to_word.out.output",
    "tools.pdf.pdf_to_markdown.progress",
    "tools.pdf.pdf_to_markdown.out.pages",
    "tools.pdf.pdf_to_markdown.out.headings",
    "tools.pdf.pdf_to_markdown.out.lists",
    "tools.pdf.pdf_to_markdown.out.tables",
    "tools.pdf.pdf_to_markdown.out.output",
    "tools.pdf.strip_metadata.progress",
    "tools.pdf.strip_metadata.out.removed",
    "tools.pdf.strip_metadata.out.none",
    "tools.pdf.strip_metadata.out.count",
    "tools.pdf.strip_metadata.out.before",
    "tools.pdf.strip_metadata.out.after",
    "tools.pdf.strip_metadata.out.output",
    "tools.pdf.strip_metadata.out.title",
    "tools.pdf.strip_metadata.out.author",
    "tools.pdf.strip_metadata.out.subject",
    "tools.pdf.strip_metadata.out.keywords",
    "tools.pdf.strip_metadata.out.creator",
    "tools.pdf.strip_metadata.out.producer",
    "tools.pdf.strip_metadata.out.creation_date",
    "tools.pdf.strip_metadata.out.mod_date",
    "tools.pdf.strip_metadata.out.xmp",
    "tools.pdf.strip_metadata.out.piece_info",
    "tools.pdf.pdf_to_images.progress",
    "tools.pdf.pdf_to_images.out.pages",
    "tools.pdf.pdf_to_images.out.dpi",
    "tools.pdf.pdf_to_images.out.folder",
    "tools.pdf.extract_text.progress",
    "tools.pdf.extract_text.out.page",
    "tools.pdf.extract_text.out.empty",
    "tools.pdf.metadata.out.updated",
    "tools.pdf.metadata.out.title",
    "tools.pdf.metadata.out.author",
    "tools.pdf.metadata.out.subject",
    "tools.pdf.metadata.out.keywords",
    "tools.pdf.metadata.out.creator",
    "tools.pdf.metadata.out.empty",
    "tools.pdf.metadata.out.output",
    "tools.doc.word_to_pdf.progress",
    "tools.doc.word_to_pdf.out.paragraphs",
    "tools.doc.word_to_pdf.out.pages",
    "tools.doc.word_to_pdf.out.output",
    "tools.doc.docx_to_txt.progress",
    "tools.doc.docx_to_txt.out.paragraphs",
    "tools.doc.docx_to_txt.out.output",
    "tools.doc.txt_to_pdf.progress",
    "tools.doc.txt_to_pdf.out.pages",
    "tools.doc.txt_to_pdf.out.output",
    "tools.doc.markdown_to_pdf.progress",
    "tools.doc.markdown_to_pdf.out.pages",
    "tools.doc.markdown_to_pdf.out.output",
    "tools.doc.docx_strip_metadata.progress",
    "tools.doc.docx_strip_metadata.out.removed",
    "tools.doc.docx_strip_metadata.out.none",
    "tools.doc.docx_strip_metadata.out.count",
    "tools.doc.docx_strip_metadata.out.saved",
    "tools.doc.docx_strip_metadata.out.title",
    "tools.doc.docx_strip_metadata.out.author",
    "tools.doc.docx_strip_metadata.out.last_modified_by",
    "tools.doc.docx_strip_metadata.out.subject",
    "tools.doc.docx_strip_metadata.out.keywords",
    "tools.doc.docx_strip_metadata.out.description",
    "tools.doc.docx_strip_metadata.out.category",
    "tools.doc.docx_strip_metadata.out.created",
    "tools.doc.docx_strip_metadata.out.modified",
    "tools.doc.docx_strip_metadata.out.last_printed",
    "tools.doc.docx_strip_metadata.out.application",
    "tools.doc.docx_strip_metadata.out.company",
    "tools.doc.docx_strip_metadata.out.manager",
    "tools.doc.docx_strip_metadata.out.custom",
    // Ronda 18-B: recortar PDF.
    "tools.pdf.crop.progress",
    "tools.pdf.crop.out.pages",
    "tools.pdf.crop.out.before",
    "tools.pdf.crop.out.after",
    "tools.pdf.crop.out.output",
    // Ronda 18-B: reparar PDF.
    "tools.pdf.repair.progress",
    "tools.pdf.repair.out.repaired",
    "tools.pdf.repair.unit.pages",
    "tools.pdf.repair.unit.objects",
    "tools.pdf.repair.out.pages",
    "tools.pdf.repair.out.objects",
    "tools.pdf.repair.out.rebuilt",
    "tools.pdf.repair.out.yes",
    "tools.pdf.repair.out.no",
    "tools.pdf.repair.out.output",
    // Ronda 18-B: comparar PDF.
    "tools.pdf.compare.progress",
    "tools.pdf.compare.out.result",
    "tools.pdf.compare.out.no_diff",
    "tools.pdf.compare.unit.pages",
    "tools.pdf.compare.out.summary",
    "tools.pdf.compare.out.same",
    "tools.pdf.compare.out.changed",
    "tools.pdf.compare.out.only_a_pages",
    "tools.pdf.compare.out.only_b_pages",
    "tools.pdf.compare.out.added",
    "tools.pdf.compare.out.removed",
    "tools.pdf.compare.out.page",
    "tools.pdf.compare.out.no_changes",
    "tools.pdf.compare.out.only_a",
    "tools.pdf.compare.out.only_b",
    "tools.pdf.compare.out.output",
    // Ronda 18-B: PDF a Excel.
    "tools.pdf.pdf_to_excel.progress",
    "tools.pdf.pdf_to_excel.sheet",
    "tools.pdf.pdf_to_excel.out.tables",
    "tools.pdf.pdf_to_excel.out.rows",
    "tools.pdf.pdf_to_excel.out.output",
    // Ronda 18-B: PDF a PowerPoint.
    "tools.pdf.pdf_to_powerpoint.progress",
    "tools.pdf.pdf_to_powerpoint.slide",
    "tools.pdf.pdf_to_powerpoint.out.slides",
    "tools.pdf.pdf_to_powerpoint.out.skipped",
    "tools.pdf.pdf_to_powerpoint.out.output",
];

#[test]
#[ignore = "genera artefactos de muestra si DUX_SNAPSHOT_DIR está definida"]
fn snapshot_ronda_18_documentos() {
    let Some(dir) = std::env::var_os("DUX_SNAPSHOT_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("ejemplo-rico.pdf");
    rich_pdf(&source);
    let docx = dir.join("ejemplo-rico.docx");
    run(
        "pdf.pdf_to_word",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("output", path_text(&docx)),
    )
    .unwrap();
    run(
        "pdf.pdf_to_markdown",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    // Descomprime el DOCX para revisar el XML.
    let xml_dir = dir.join("ejemplo-rico-docx-xml");
    fs::create_dir_all(&xml_dir).unwrap();
    let bytes = fs::read(&docx).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().to_string();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        let target = xml_dir.join(name.replace('/', "__"));
        fs::write(target, content).unwrap();
    }
    // PDF con metadatos -> limpio.
    let dirty_pdf = dir.join("metadatos-sucio.pdf");
    fixture_pdf(&dirty_pdf, &["Contenido de ejemplo"]);
    let mut doc = Document::load(&dirty_pdf).unwrap();
    let info_id = doc.add_object(dictionary! {
        "Title" => crate::documents::pdfutil::pdf_text_object("Título de ejemplo"),
        "Author" => crate::documents::pdfutil::pdf_text_object("Ana"),
        "Producer" => crate::documents::pdfutil::pdf_text_object("DUX"),
    });
    doc.trailer.set("Info", Object::Reference(info_id));
    let xmp_id = doc.add_object(Object::Stream(Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        b"<x:xmpmeta>ejemplo</x:xmpmeta>".to_vec(),
    )));
    let catalog_id = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
    doc.get_object_mut(catalog_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Metadata", Object::Reference(xmp_id));
    crate::documents::save_document(&mut doc, &dirty_pdf).unwrap();
    let pdf_result = run(
        "pdf.strip_metadata",
        ToolInput::new().with("file", path_text(&dirty_pdf)),
    )
    .unwrap();
    fs::write(
        dir.join("pdf-strip-metadatos.txt"),
        pdf_result.text.unwrap_or_default(),
    )
    .unwrap();
    // DOCX con docProps -> limpio y docProps vacios.
    let dirty_docx_path = dir.join("docx-sucio.docx");
    dirty_docx(&dirty_docx_path);
    let docx_result = run(
        "doc.docx_strip_metadata",
        ToolInput::new().with("file", path_text(&dirty_docx_path)),
    )
    .unwrap();
    fs::write(
        dir.join("docx-strip-metadatos.txt"),
        docx_result.text.unwrap_or_default(),
    )
    .unwrap();
    let clean_bytes = fs::read(&docx_result.files[0]).unwrap();
    let mut clean_archive = ZipArchive::new(Cursor::new(clean_bytes.as_slice())).unwrap();
    for name in [
        "docProps/core.xml",
        "docProps/app.xml",
        "docProps/custom.xml",
    ] {
        let mut entry = clean_archive.by_name(name).unwrap();
        let mut content = String::new();
        entry.read_to_string(&mut content).unwrap();
        fs::write(
            dir.join(format!("docx-limpio-{}", name.replace('/', "-"))),
            content,
        )
        .unwrap();
    }
}

// ---------------------------------------------------------------------------
// Ronda 18-B: recortar, reparar, comparar, PDF a Excel y PDF a PowerPoint
// ---------------------------------------------------------------------------

/// Cifra un PDF con `pdf.protect` para comprobar que las herramientas nuevas lo rechazan.
fn encrypt_fixture(source: &Path, output: &Path, password: &str) {
    run(
        "pdf.protect",
        ToolInput::new()
            .with("file", path_text(source))
            .with("password", password)
            .with("output", path_text(output)),
    )
    .unwrap();
}

/// PDF con las líneas indicadas por página (12 pt, lejos de las bandas de encabezado/pie).
fn lines_pdf(path: &Path, pages: &[&[&str]]) {
    let mut builder = PdfBuilder::new();
    for lines in pages {
        let page = builder.add_a4_page();
        for (index, line) in lines.iter().enumerate() {
            page.draw_text(
                FontKind::Regular,
                12.0,
                56.0,
                160.0 + index as f32 * 28.0,
                (20, 20, 20),
                line,
            );
        }
    }
    let (count, _) = builder.save(path).unwrap();
    assert_eq!(count, pages.len());
}

fn crop_box(doc: &Document, page_number: u32) -> Option<[f64; 4]> {
    let page_id = doc.get_pages()[&page_number];
    let dict = doc.get_dictionary(page_id).ok()?;
    let array = dict.get(b"CropBox").ok()?.as_array().ok()?;
    assert!(array.len() >= 4);
    Some([
        array[0].as_float_f64().ok()?,
        array[1].as_float_f64().ok()?,
        array[2].as_float_f64().ok()?,
        array[3].as_float_f64().ok()?,
    ])
}

fn zip_names(bytes: &[u8]) -> Vec<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| archive.by_index(index).unwrap().name().unwrap().to_string())
        .collect()
}

fn zip_text(bytes: &[u8], name: &str) -> String {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut entry = archive
        .by_name(name)
        .unwrap_or_else(|error| panic!("falta {name} en el paquete: {error}"));
    let mut out = String::new();
    entry.read_to_string(&mut out).unwrap();
    out
}

fn assert_xml_well_formed(xml: &str, what: &str) {
    let mut reader = XmlReader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(XmlEvent::Eof) => break,
            Ok(_) => {}
            Err(error) => panic!("XML mal formado en {what}: {error}"),
        }
    }
}

#[derive(Debug, Default)]
struct ParsedCell {
    reference: String,
    kind: String,
    style: String,
    text: String,
    value: String,
}

#[derive(Debug, Default)]
struct ParsedSheet {
    rows: Vec<u32>,
    cells: Vec<ParsedCell>,
}

impl ParsedSheet {
    fn cell(&self, reference: &str) -> &ParsedCell {
        self.cells
            .iter()
            .find(|cell| cell.reference == reference)
            .unwrap_or_else(|| panic!("falta la celda {reference}: {:?}", self.cells))
    }
}

/// Lee `sheet1.xml` (filas, celdas inlineStr y valores numéricos) con quick-xml.
fn parse_sheet(xml: &str) -> ParsedSheet {
    let mut reader = XmlReader::from_str(xml);
    let mut sheet = ParsedSheet::default();
    let mut current: Option<ParsedCell> = None;
    let mut buffer = String::new();
    loop {
        match reader.read_event().expect("sheet XML válido") {
            XmlEvent::Eof => break,
            XmlEvent::Start(start) => match start.local_name().as_ref() {
                "row" => {
                    let mut row = 0u32;
                    for attribute in start.attributes().flatten() {
                        if attribute.key.local_name().as_ref() == "r" {
                            row = attribute.value.parse().unwrap_or(0);
                        }
                    }
                    sheet.rows.push(row);
                }
                "c" => {
                    let mut cell = ParsedCell::default();
                    for attribute in start.attributes().flatten() {
                        let value = attribute.value.to_string();
                        match attribute.key.local_name().as_ref() {
                            "r" => cell.reference = value,
                            "t" => cell.kind = value,
                            "s" => cell.style = value,
                            _ => {}
                        }
                    }
                    current = Some(cell);
                }
                _ => {}
            },
            XmlEvent::Empty(empty) => {
                if empty.local_name().as_ref() == "row" {
                    let mut row = 0u32;
                    for attribute in empty.attributes().flatten() {
                        if attribute.key.local_name().as_ref() == "r" {
                            row = attribute.value.parse().unwrap_or(0);
                        }
                    }
                    sheet.rows.push(row);
                }
            }
            XmlEvent::Text(text) => buffer.push_str(&text.xml_content(XmlVersion::Implicit1_0)),
            XmlEvent::GeneralRef(reference) => match &*reference {
                "amp" => buffer.push('&'),
                "lt" => buffer.push('<'),
                "gt" => buffer.push('>'),
                "quot" => buffer.push('"'),
                "apos" => buffer.push('\''),
                _ => {}
            },
            XmlEvent::End(end) => match end.local_name().as_ref() {
                "t" => {
                    if let Some(cell) = current.as_mut() {
                        cell.text = std::mem::take(&mut buffer);
                    }
                }
                "v" => {
                    if let Some(cell) = current.as_mut() {
                        cell.value = std::mem::take(&mut buffer);
                    }
                }
                "c" => {
                    if let Some(cell) = current.take() {
                        sheet.cells.push(cell);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    sheet
}

#[test]
fn recortar_pdf_aplica_cropbox_solo_a_las_paginas_elegidas() {
    let dir = temp_dir("pdf_crop");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Página uno", "Página dos", "Página tres"]);
    let output = dir.path().join("recortado.pdf");
    let result = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("top", "10")
            .with("bottom", "10")
            .with("left", "10")
            .with("right", "10")
            .with("pages", "1,3")
            .with("output", path_text(&output)),
    )
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let items = stats_items(&result);
    assert!(
        items
            .iter()
            .find(|item| item.hero)
            .is_some_and(|hero| hero.label == t("tools.pdf.crop.out.pages") && hero.value == "2")
    );
    let text = result.text.as_deref().unwrap();
    assert!(text.contains(&format!("{}: 2", t("tools.pdf.crop.out.pages"))));
    assert!(text.contains(&format!("{}: 210 × 297 mm", t("tools.pdf.crop.out.before"))));
    assert!(text.contains(&format!("{}: 190 × 277 mm", t("tools.pdf.crop.out.after"))));
    assert!(text.contains(&output.display().to_string()));

    // CropBox resultante en las páginas 1 y 3 (10 mm = 28,3465 pt).
    let mm = 10.0 * 72.0 / 25.4;
    let expected = [mm, mm, 595.28 - mm, 841.89 - mm];
    let doc = Document::load(&output).unwrap();
    assert_eq!(doc.get_pages().len(), 3);
    for page in [1u32, 3] {
        let got = crop_box(&doc, page).expect("CropBox en página recortada");
        for (value, wanted) in got.iter().zip(expected.iter()) {
            assert!(
                (value - wanted).abs() < 0.01,
                "página {page}: {got:?} frente a {expected:?}"
            );
        }
    }
    // La página 2 no seleccionada conserva su MediaBox y no gana CropBox.
    let untouched = doc.get_dictionary(doc.get_pages()[&2]).unwrap();
    assert!(untouched.get(b"CropBox").is_err());
    assert!(untouched.get(b"MediaBox").is_ok());
    assert!(doc.extract_text(&[1]).unwrap().contains("Página uno"));
    assert!(doc.extract_text(&[3]).unwrap().contains("Página tres"));

    // Sin salida explícita: <nombre>-recortado.pdf junto al original.
    let auto = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("left", "5"),
    )
    .unwrap();
    assert_eq!(auto.files, vec![dir.path().join("base-recortado.pdf")]);

    // Con PDFium: el PDF recortado carga y su texto se sigue extrayendo.
    if dux_core::sidecars::resolve("pdfium.dll").is_some() {
        let bytes = fs::read(&output).unwrap();
        let pages = super::layout::analyze(&bytes, &[1, 3], |_, _| Ok(())).unwrap();
        assert_eq!(super::layout::count_stats(&pages).pages, 2);
        let debug = format!("{:?}", pages[0].blocks);
        assert!(debug.contains("Página uno"), "{debug}");
        let rendered = super::pdfium::render_pages(&bytes, &[1], 72, |_, _| Ok(()));
        assert!(rendered.is_ok());
    }

    // PDF cifrado: error claro.
    let protected = dir.path().join("protegido.pdf");
    encrypt_fixture(&source, &protected, "clave");
    let error = run(
        "pdf.crop",
        ToolInput::new().with("file", path_text(&protected)),
    )
    .unwrap_err();
    assert!(error.to_string().contains("contraseña"), "{error}");
}

#[test]
fn recortar_pdf_respeta_cropbox_previo_y_valida_margenes() {
    let dir = temp_dir("pdf_crop_previo");
    let source = dir.path().join("previo.pdf");
    fixture_pdf(&source, &["Uno", "Dos"]);
    {
        let mut doc = Document::load(&source).unwrap();
        let page_id = doc.get_pages()[&1];
        doc.get_object_mut(page_id)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set(
                "CropBox",
                vec![
                    Object::Integer(50),
                    Object::Integer(60),
                    Object::Integer(500),
                    Object::Integer(700),
                ],
            );
        doc.save(&source).unwrap();
    }
    let output = dir.path().join("recortado.pdf");
    run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("top", "5")
            .with("bottom", "5")
            .with("left", "10")
            .with("right", "10")
            .with("pages", "1")
            .with("output", path_text(&output)),
    )
    .unwrap();
    let doc = Document::load(&output).unwrap();
    let got = crop_box(&doc, 1).expect("CropBox recortado");
    let left = 10.0 * 72.0 / 25.4;
    let top = 5.0 * 72.0 / 25.4;
    let expected = [50.0 + left, 60.0 + top, 500.0 - left, 700.0 - top];
    for (value, wanted) in got.iter().zip(expected) {
        assert!(
            (value - wanted).abs() < 0.01,
            "{got:?} frente a {expected:?}"
        );
    }
    assert!(crop_box(&doc, 2).is_none(), "la página 2 no se toca");

    // Márgenes excesivos: la página quedaría vacía.
    let error = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("top", "200")
            .with("bottom", "200"),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(_)));
    assert!(error.to_string().contains("vacía"), "{error}");
    // Negativos, texto no numérico y página fuera de rango.
    let error = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("left", "-1"),
    )
    .unwrap_err();
    assert!(error.to_string().contains("negativos"), "{error}");
    let error = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("left", "abc"),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(_)));
    let error = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "7"),
    )
    .unwrap_err();
    assert!(error.to_string().contains("no existe"), "{error}");
}

#[test]
fn reparar_pdf_sano_y_con_xref_danada() {
    let dir = temp_dir("pdf_repair");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Contenido uno", "Contenido dos"]);

    // PDF sano: se vuelve a guardar limpio sin reconstruir.
    let clean = dir.path().join("sano-reparado.pdf");
    let result = run(
        "pdf.repair",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("output", path_text(&clean)),
    )
    .unwrap();
    assert_eq!(result.files, vec![clean.clone()]);
    let items = stats_items(&result);
    assert_eq!(items.iter().filter(|item| item.hero).count(), 1);
    assert_eq!(
        items.iter().find(|item| item.hero).unwrap().value.as_str(),
        "2"
    );
    let pages_unit = t("tools.pdf.repair.unit.pages");
    assert_eq!(
        items.iter().find(|item| item.hero).unwrap().unit.as_deref(),
        Some(pages_unit.as_str())
    );
    let objects_label = t("tools.pdf.repair.out.objects");
    let objects_unit = t("tools.pdf.repair.unit.objects");
    let objects_item = items
        .iter()
        .find(|item| item.label == objects_label)
        .expect("objetos en el resultado");
    assert_eq!(objects_item.unit.as_deref(), Some(objects_unit.as_str()));
    let text = result.text.as_deref().unwrap();
    assert!(text.contains(&t("tools.pdf.repair.out.repaired")));
    assert!(text.contains(&format!(
        "{}: {}",
        t("tools.pdf.repair.out.rebuilt"),
        t("tools.pdf.repair.out.no")
    )));
    let doc = Document::load(&clean).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    assert!(!doc.objects.is_empty());
    assert!(doc.extract_text(&[1]).unwrap().contains("Contenido uno"));
    assert!(doc.extract_text(&[2]).unwrap().contains("Contenido dos"));

    // Sin salida explícita: <nombre>-reparado.pdf.
    let auto = run(
        "pdf.repair",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    assert_eq!(auto.files, vec![dir.path().join("base-reparado.pdf")]);

    // Xref dañada: truncar todo lo posterior al último endobj (sin xref, trailer ni %%EOF).
    let bytes = fs::read(&source).unwrap();
    let end = bytes
        .windows(6)
        .rposition(|window| window == b"endobj")
        .unwrap()
        + 6;
    let damaged = dir.path().join("danado.pdf");
    fs::write(&damaged, &bytes[..end]).unwrap();
    let repaired = dir.path().join("danado-reparado.pdf");
    let result = run(
        "pdf.repair",
        ToolInput::new()
            .with("file", path_text(&damaged))
            .with("output", path_text(&repaired)),
    )
    .unwrap();
    let text = result.text.as_deref().unwrap();
    assert!(
        text.contains(&format!(
            "{}: {}",
            t("tools.pdf.repair.out.rebuilt"),
            t("tools.pdf.repair.out.yes")
        )),
        "{text}"
    );
    let doc = Document::load(&repaired).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    assert!(doc.extract_text(&[1]).unwrap().contains("Contenido uno"));
    assert!(doc.extract_text(&[2]).unwrap().contains("Contenido dos"));
    if dux_core::sidecars::resolve("pdfium.dll").is_some() {
        let pages =
            super::layout::analyze(&fs::read(&repaired).unwrap(), &[1, 2], |_, _| Ok(())).unwrap();
        let debug = format!("{:?}", pages[0].blocks);
        assert!(debug.contains("Contenido uno"), "{debug}");
    }

    // startxref con desplazamiento inválido pero archivo completo: también se recupera.
    let mut wrong = bytes.clone();
    let pos = wrong
        .windows(9)
        .rposition(|window| window == b"startxref")
        .unwrap();
    let digits_start = wrong[pos + 9..]
        .iter()
        .position(|byte| byte.is_ascii_digit())
        .unwrap()
        + pos
        + 9;
    let digits_len = wrong[digits_start..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    for byte in &mut wrong[digits_start..digits_start + digits_len] {
        *byte = b'9';
    }
    let wrong_path = dir.path().join("startxref-malo.pdf");
    fs::write(&wrong_path, &wrong).unwrap();
    let repaired2 = dir.path().join("startxref-reparado.pdf");
    run(
        "pdf.repair",
        ToolInput::new()
            .with("file", path_text(&wrong_path))
            .with("output", path_text(&repaired2)),
    )
    .unwrap();
    let doc = Document::load(&repaired2).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    assert!(doc.extract_text(&[2]).unwrap().contains("Contenido dos"));

    // Basura: error humano.
    let garbage = dir.path().join("basura.pdf");
    fs::write(
        &garbage,
        b"esto no es un PDF, solo texto plano sin estructura",
    )
    .unwrap();
    let error = run(
        "pdf.repair",
        ToolInput::new().with("file", path_text(&garbage)),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Failed(_)));
    assert_eq!(error.to_string(), "No se pudo reparar el PDF.");

    // PDF cifrado: no se repara.
    let protected = dir.path().join("protegido.pdf");
    encrypt_fixture(&source, &protected, "clave");
    let error = run(
        "pdf.repair",
        ToolInput::new().with("file", path_text(&protected)),
    )
    .unwrap_err();
    assert!(error.to_string().contains("contraseña"), "{error}");
}

#[test]
fn comparar_pdf_iguales_cambios_y_paginas_distintas() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("pdf_compare");
    let a = dir.path().join("a.pdf");
    let b = dir.path().join("b.pdf");
    // Cada línea acaba en punto y es más corta que la última, así el analizador las separa.
    lines_pdf(
        &a,
        &[&[
            "Informe.",
            "Primera línea igual.",
            "Línea que cambia.",
            "Última línea de cierre amplia.",
        ]],
    );

    // Mismo PDF: sin diferencias, vista Stats.
    let same = run(
        "pdf.compare",
        ToolInput::new()
            .with("file_a", path_text(&a))
            .with("file_b", path_text(&a)),
    )
    .unwrap();
    assert!(matches!(same.view, Some(ResultView::Stats(_))));
    assert_eq!(
        same.text.as_deref().unwrap(),
        format!(
            "{} (1 {}).",
            t("tools.pdf.compare.out.no_diff"),
            t("tools.pdf.compare.unit.pages")
        )
    );
    assert_eq!(hero(&same).value, t("tools.pdf.compare.out.no_diff"));
    assert!(same.files.is_empty());

    // B: una línea cambiada y otra añadida.
    lines_pdf(
        &b,
        &[&[
            "Informe.",
            "Primera línea igual.",
            "Línea cambiada.",
            "Última línea de cierre amplia.",
            "Línea añadida que resulta ser la más larga de todas.",
        ]],
    );
    let report_path = dir.path().join("informe.txt");
    let result = run(
        "pdf.compare",
        ToolInput::new()
            .with("file_a", path_text(&a))
            .with("file_b", path_text(&b))
            .with("output", path_text(&report_path)),
    )
    .unwrap();
    let report = result.text.as_deref().unwrap();
    assert!(report.contains(&format!("{} 1", t("tools.pdf.compare.out.page"))));
    assert!(report.contains("- Línea que cambia."), "{report}");
    assert!(report.contains("+ Línea cambiada."), "{report}");
    assert!(
        report.contains("+ Línea añadida que resulta ser la más larga"),
        "{report}"
    );
    assert!(report.contains("= Primera línea igual."), "{report}");
    assert!(report.contains(&format!("{}: 1", t("tools.pdf.compare.out.changed"))));
    assert!(report.contains(&format!("{}: 0", t("tools.pdf.compare.out.same"))));
    assert!(report.contains(&format!("{}: 2", t("tools.pdf.compare.out.added"))));
    assert!(report.contains(&format!("{}: 1", t("tools.pdf.compare.out.removed"))));
    match result.view.as_ref() {
        Some(ResultView::Diff(view)) => {
            assert!(view.unified.contains("- Línea que cambia."));
            assert!(view.unified.contains("+ Línea añadida"));
        }
        other => panic!("se esperaba vista Diff, hay {other:?}"),
    }
    assert_eq!(result.files, vec![report_path.clone()]);
    let saved = fs::read_to_string(&report_path).unwrap();
    assert!(saved.contains("- Línea que cambia."));
    assert!(saved.contains(&format!(
        "{}: {}",
        t("tools.pdf.compare.out.output"),
        report_path.display()
    )));

    // Distinto número de páginas: A 2 páginas, B 3 páginas (solo en el nuevo).
    let a2 = dir.path().join("a2.pdf");
    let b3 = dir.path().join("b3.pdf");
    lines_pdf(&a2, &[&["Uno."], &["Dos."]]);
    lines_pdf(&b3, &[&["Uno."], &["Dos."], &["Tres."]]);
    let result = run(
        "pdf.compare",
        ToolInput::new()
            .with("file_a", path_text(&a2))
            .with("file_b", path_text(&b3)),
    )
    .unwrap();
    let report = result.text.as_deref().unwrap();
    assert!(report.contains(&format!("{} 3", t("tools.pdf.compare.out.page"))));
    assert!(report.contains(&t("tools.pdf.compare.out.only_b")));
    assert!(report.contains("+ Tres."), "{report}");
    assert!(report.contains(&format!("{}: 2", t("tools.pdf.compare.out.same"))));
    assert!(report.contains(&format!("{}: 0", t("tools.pdf.compare.out.changed"))));
    assert!(report.contains(&format!("{}: 1", t("tools.pdf.compare.out.only_b_pages"))));
    assert!(report.contains(&format!("{}: 0", t("tools.pdf.compare.out.only_a_pages"))));
    assert!(report.contains(&format!("{}: 1", t("tools.pdf.compare.out.added"))));
    assert!(report.contains(&format!("{}: 0", t("tools.pdf.compare.out.removed"))));
    assert!(result.files.is_empty());

    // Al revés: A 3 páginas, B 2 páginas (solo en el original).
    let result = run(
        "pdf.compare",
        ToolInput::new()
            .with("file_a", path_text(&b3))
            .with("file_b", path_text(&a2)),
    )
    .unwrap();
    let report = result.text.as_deref().unwrap();
    assert!(report.contains(&t("tools.pdf.compare.out.only_a")));
    assert!(report.contains("- Tres."), "{report}");
    assert!(report.contains(&format!("{}: 1", t("tools.pdf.compare.out.only_a_pages"))));
    assert!(report.contains(&format!("{}: 1", t("tools.pdf.compare.out.removed"))));
    assert!(report.contains(&format!("{}: 0", t("tools.pdf.compare.out.added"))));

    // Entrada vacía o PDF cifrado.
    let error = run(
        "pdf.compare",
        ToolInput::new().with("file_a", path_text(&a)),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(_)));
    let protected = dir.path().join("protegido.pdf");
    encrypt_fixture(&a, &protected, "clave");
    let error = run(
        "pdf.compare",
        ToolInput::new()
            .with("file_a", path_text(&a))
            .with("file_b", path_text(&protected)),
    )
    .unwrap_err();
    assert!(error.to_string().contains("contraseña"), "{error}");
}

#[test]
fn xlsx_celdas_numericas_texto_y_columnas() {
    assert_eq!(
        super::excel::numeric_value("1234.5"),
        Some("1234.5".to_string())
    );
    assert_eq!(
        super::excel::numeric_value("-3,50"),
        Some("-3.50".to_string())
    );
    assert_eq!(super::excel::numeric_value("+7"), Some("7".to_string()));
    assert_eq!(
        super::excel::numeric_value("  42  "),
        Some("42".to_string())
    );
    for invalid in [
        "", "abc", "2,50 €", "1.234,56", "1.2.3", "-", "5.", ".5", "1e3", "12 34",
    ] {
        assert_eq!(
            super::excel::numeric_value(invalid),
            None,
            "no debería ser numérico: {invalid:?}"
        );
    }
    assert_eq!(super::excel::column_name(0), "A");
    assert_eq!(super::excel::column_name(25), "Z");
    assert_eq!(super::excel::column_name(26), "AA");
    assert_eq!(super::excel::column_name(27), "AB");

    let rows = vec![
        super::excel::SheetRow {
            cells: vec![
                super::excel::Cell::Text("Nombre & <test>".to_string()),
                super::excel::Cell::Number("3.14".to_string()),
            ],
            header: true,
        },
        super::excel::SheetRow {
            cells: Vec::new(),
            header: false,
        },
        super::excel::SheetRow {
            cells: vec![
                super::excel::Cell::Text("Dato".to_string()),
                super::excel::Cell::Text(String::new()),
                super::excel::Cell::Number("-2.5".to_string()),
            ],
            header: false,
        },
    ];
    let bytes = super::excel::build_xlsx(&rows, "Datos").unwrap();
    let names = zip_names(&bytes);
    for required in [
        "[Content_Types].xml",
        "_rels/.rels",
        "xl/workbook.xml",
        "xl/_rels/workbook.xml.rels",
        "xl/styles.xml",
        "xl/worksheets/sheet1.xml",
    ] {
        assert!(
            names.iter().any(|name| name == required),
            "falta {required}"
        );
    }
    let sheet = zip_text(&bytes, "xl/worksheets/sheet1.xml");
    assert_xml_well_formed(&sheet, "sheet1.xml");
    let parsed = parse_sheet(&sheet);
    assert_eq!(parsed.rows, vec![1, 2, 3]);
    let a1 = parsed.cell("A1");
    assert_eq!(a1.kind, "inlineStr");
    assert_eq!(a1.style, "1", "la cabecera va en negrita");
    assert_eq!(a1.text, "Nombre & <test>");
    let b1 = parsed.cell("B1");
    assert_eq!(
        (b1.kind.as_str(), b1.value.as_str(), b1.style.as_str()),
        ("n", "3.14", "1")
    );
    assert_eq!(parsed.cell("A3").text, "Dato");
    assert_eq!(parsed.cell("A3").style, "");
    assert!(!parsed.cells.iter().any(|cell| cell.reference == "B3"));
    let c3 = parsed.cell("C3");
    assert_eq!((c3.kind.as_str(), c3.value.as_str()), ("n", "-2.5"));
}

#[test]
fn pdf_a_excel_convierte_tabla_y_numeros() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("pdf_excel");
    let source = dir.path().join("rico.pdf");
    rich_pdf(&source);
    let result = run(
        "pdf.pdf_to_excel",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "1"),
    )
    .unwrap();
    let expected = dir.path().join("rico.xlsx");
    assert_eq!(result.files, vec![expected.clone()]);
    let items = stats_items(&result);
    assert_eq!(items.len(), 2);
    assert_eq!(hero(&result).label, t("tools.pdf.pdf_to_excel.out.rows"));
    assert_eq!(hero(&result).value, "11");
    assert_eq!(items[1].label, t("tools.pdf.pdf_to_excel.out.tables"));
    assert_eq!(items[1].value, "1");
    let text = result.text.as_deref().unwrap();
    assert!(
        text.contains(&format!("{}: 1", t("tools.pdf.pdf_to_excel.out.tables"))),
        "{text}"
    );
    // Título, tres párrafos, cuatro elementos de lista, fila vacía y tres filas de tabla.
    assert!(
        text.contains(&format!("{}: 11", t("tools.pdf.pdf_to_excel.out.rows"))),
        "{text}"
    );
    assert!(text.contains(&expected.display().to_string()));

    let bytes = fs::read(&expected).unwrap();
    let names = zip_names(&bytes);
    for required in [
        "[Content_Types].xml",
        "_rels/.rels",
        "xl/workbook.xml",
        "xl/_rels/workbook.xml.rels",
        "xl/styles.xml",
        "xl/worksheets/sheet1.xml",
    ] {
        assert!(
            names.iter().any(|name| name == required),
            "falta {required}: {names:?}"
        );
    }
    for name in &names {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_xml_well_formed(&zip_text(&bytes, name), name);
        }
    }
    let workbook = zip_text(&bytes, "xl/workbook.xml");
    let sheet_name = t("tools.pdf.pdf_to_excel.sheet");
    assert!(
        workbook.contains(&format!("name=\"{sheet_name}\"")),
        "{workbook}"
    );
    let sheet = zip_text(&bytes, "xl/worksheets/sheet1.xml");
    let parsed = parse_sheet(&sheet);
    // Título, tres párrafos, cuatro elementos de lista, fila vacía y tres filas de tabla.
    let expected_rows: Vec<u32> = (1..=12).collect();
    assert_eq!(parsed.rows, expected_rows, "{sheet}");
    assert_eq!(parsed.cell("A1").text, "Informe de prueba");
    assert_eq!(parsed.cell("A4").text, "• Primer elemento");
    assert_eq!(parsed.cell("A7").text, "- Otro paso");
    assert_eq!(parsed.cell("A8").text, "Visita DUX ahora");
    assert!(
        !parsed
            .cells
            .iter()
            .any(|cell| cell.reference.ends_with('9'))
    );

    // Cabecera de tabla: texto inline y negrita (estilo 1).
    for (reference, text) in [("A10", "Producto"), ("B10", "Cantidad"), ("C10", "Precio")] {
        let cell = parsed.cell(reference);
        assert_eq!(cell.kind, "inlineStr");
        assert_eq!(cell.style, "1");
        assert_eq!(cell.text, text);
    }
    // Fila de datos: nombres como texto, cantidades y precios como números normalizados.
    let manzanas = parsed.cell("A11");
    assert_eq!(
        (manzanas.kind.as_str(), manzanas.text.as_str()),
        ("inlineStr", "Manzanas")
    );
    let cantidad = parsed.cell("B11");
    assert_eq!(
        (cantidad.kind.as_str(), cantidad.value.as_str()),
        ("n", "3")
    );
    let precio = parsed.cell("C11");
    assert_eq!((precio.kind.as_str(), precio.value.as_str()), ("n", "2.50"));
    assert_eq!(parsed.cell("A12").text, "Peras");
    assert_eq!(parsed.cell("B12").value, "10");
    assert_eq!(parsed.cell("C12").value, "4.00");
}

#[test]
fn pdf_a_excel_sin_tablas_vuelca_texto_y_separa_paginas() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("pdf_excel_texto");
    let source = dir.path().join("texto.pdf");
    lines_pdf(&source, &[&["Primera página."], &["Segunda página."]]);
    let result = run(
        "pdf.pdf_to_excel",
        ToolInput::new().with("file", path_text(&source)),
    )
    .unwrap();
    let output = dir.path().join("texto.xlsx");
    assert_eq!(result.files, vec![output.clone()]);
    let text = result.text.as_deref().unwrap();
    assert!(
        text.contains(&format!("{}: 0", t("tools.pdf.pdf_to_excel.out.tables"))),
        "{text}"
    );
    assert!(
        text.contains(&format!("{}: 2", t("tools.pdf.pdf_to_excel.out.rows"))),
        "{text}"
    );
    let bytes = fs::read(&output).unwrap();
    let sheet = zip_text(&bytes, "xl/worksheets/sheet1.xml");
    let parsed = parse_sheet(&sheet);
    assert_eq!(
        parsed.rows,
        vec![1, 2, 3],
        "fila vacía entre páginas: {sheet}"
    );
    assert_eq!(parsed.cell("A1").text, "Primera página.");
    assert_eq!(parsed.cell("A1").kind, "inlineStr");
    assert_eq!(parsed.cell("A3").text, "Segunda página.");
    assert!(!parsed.cells.iter().any(|cell| cell.reference == "A2"));

    // Rango de páginas inválido.
    let error = run(
        "pdf.pdf_to_excel",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "5"),
    )
    .unwrap_err();
    assert!(error.to_string().contains("no existe"), "{error}");
}

#[test]
fn pptx_estructura_valida_con_imagenes_sinteticas() {
    let rgb = image::RgbImage::from_fn(32, 20, |x, y| {
        image::Rgb([(x * 7) as u8, (y * 11) as u8, 180])
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&rgb)
        .unwrap();
    let slides = vec![
        super::powerpoint::SlideImage {
            jpeg: jpeg.clone(),
            width: 32,
            height: 20,
            number: 1,
        },
        super::powerpoint::SlideImage {
            jpeg,
            width: 32,
            height: 20,
            number: 2,
        },
    ];
    let bytes = super::powerpoint::build_pptx(&slides).unwrap();
    let names = zip_names(&bytes);
    for required in [
        "[Content_Types].xml",
        "_rels/.rels",
        "ppt/presentation.xml",
        "ppt/_rels/presentation.xml.rels",
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        "ppt/slideLayouts/slideLayout1.xml",
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        "ppt/theme/theme1.xml",
        "ppt/slides/slide1.xml",
        "ppt/slides/slide2.xml",
        "ppt/slides/_rels/slide1.xml.rels",
        "ppt/slides/_rels/slide2.xml.rels",
        "ppt/media/image1.jpg",
        "ppt/media/image2.jpg",
    ] {
        assert!(
            names.iter().any(|name| name == required),
            "falta {required}: {names:?}"
        );
    }
    for name in &names {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_xml_well_formed(&zip_text(&bytes, name), name);
        }
    }
    // 12 192 000 × 20 / 32 = 7 620 000 EMU de alto.
    let presentation = zip_text(&bytes, "ppt/presentation.xml");
    assert!(
        presentation.contains("<p:sldSz cx=\"12192000\" cy=\"7620000\"/>"),
        "{presentation}"
    );
    assert_eq!(presentation.matches("<p:sldId ").count(), 2);
    let presentation_rels = zip_text(&bytes, "ppt/_rels/presentation.xml.rels");
    assert!(presentation_rels.contains("Target=\"slides/slide1.xml\""));
    assert!(presentation_rels.contains("Target=\"slides/slide2.xml\""));
    assert!(presentation_rels.contains("Target=\"slideMasters/slideMaster1.xml\""));

    let slide1 = zip_text(&bytes, "ppt/slides/slide1.xml");
    assert!(slide1.contains("r:embed=\"rId2\""), "{slide1}");
    assert!(slide1.contains("<a:ext cx=\"12192000\" cy=\"7620000\"/>"));
    let slide1_rels = zip_text(&bytes, "ppt/slides/_rels/slide1.xml.rels");
    assert!(slide1_rels.contains("Id=\"rId2\""));
    assert!(slide1_rels.contains("Target=\"../media/image1.jpg\""));
    assert!(slide1_rels.contains("Target=\"../slideLayouts/slideLayout1.xml\""));
    let slide2_rels = zip_text(&bytes, "ppt/slides/_rels/slide2.xml.rels");
    assert!(slide2_rels.contains("Target=\"../media/image2.jpg\""));
    // La imagen incrustada es un JPEG válido.
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut entry = archive.by_name("ppt/media/image1.jpg").unwrap();
    let mut media = Vec::new();
    entry.read_to_end(&mut media).unwrap();
    let decoded = image::load_from_memory(&media).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (32, 20));
    // Sin diapositivas no hay presentación.
    assert!(super::powerpoint::build_pptx(&[]).is_err());
}

#[test]
fn pdf_a_powerpoint_renderiza_paginas_con_pdfium() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("pdf_pptx");
    let source = dir.path().join("base.pdf");
    fixture_pdf(
        &source,
        &["Diapositiva uno", "Diapositiva dos", "Diapositiva tres"],
    );
    let output = dir.path().join("salida.pptx");
    let result = run(
        "pdf.pdf_to_powerpoint",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "1,3")
            .with("quality", "70")
            .with("output", path_text(&output)),
    )
    .unwrap();
    assert_eq!(result.files, vec![output.clone()]);
    let items = stats_items(&result);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, t("tools.pdf.pdf_to_powerpoint.out.slides"));
    assert_eq!(items[0].value, "2");
    assert!(items[0].hero);
    let text = result.text.as_deref().unwrap();
    assert!(
        text.contains(&format!(
            "{}: 2",
            t("tools.pdf.pdf_to_powerpoint.out.slides")
        )),
        "{text}"
    );
    assert!(!text.contains(&t("tools.pdf.pdf_to_powerpoint.out.skipped")));

    let bytes = fs::read(&output).unwrap();
    let names = zip_names(&bytes);
    for required in [
        "ppt/presentation.xml",
        "ppt/slides/slide1.xml",
        "ppt/slides/slide2.xml",
        "ppt/slides/_rels/slide1.xml.rels",
        "ppt/slides/_rels/slide2.xml.rels",
        "ppt/media/image1.jpg",
        "ppt/media/image2.jpg",
    ] {
        assert!(
            names.iter().any(|name| name == required),
            "falta {required}: {names:?}"
        );
    }
    assert!(
        !names.iter().any(|name| name.contains("slide3")),
        "la página 2 no estaba seleccionada: {names:?}"
    );
    for name in &names {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_xml_well_formed(&zip_text(&bytes, name), name);
        }
    }
    let presentation = zip_text(&bytes, "ppt/presentation.xml");
    assert_eq!(presentation.matches("<p:sldId ").count(), 2);
    // El tamaño de diapositiva cuadra con la proporción renderizada de la página A4.
    let sld_sz = presentation
        .split("<p:sldSz ")
        .nth(1)
        .unwrap()
        .split("/>")
        .next()
        .unwrap();
    let cy_attr = sld_sz
        .split("cy=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert!(sld_sz.contains("cx=\"12192000\""), "{sld_sz}");
    let slide1 = zip_text(&bytes, "ppt/slides/slide1.xml");
    assert!(
        slide1.contains(&format!("<a:ext cx=\"12192000\" cy=\"{cy_attr}\"/>")),
        "{slide1}"
    );
    // A4 a 150 ppp = 1240 × 1754 px; el JPEG se decodifica con ese tamaño.
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut entry = archive.by_name("ppt/media/image1.jpg").unwrap();
    let mut media = Vec::new();
    entry.read_to_end(&mut media).unwrap();
    let decoded = image::load_from_memory(&media).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (1240, 1754));
    let expected_height = (12_192_000f64 * 1754.0 / 1240.0).round() as i64;
    assert_eq!(cy_attr, expected_height.to_string());

    // Sin salida explícita: <nombre>.pptx junto al original; solo la página 2.
    let auto = run(
        "pdf.pdf_to_powerpoint",
        ToolInput::new()
            .with("file", path_text(&source))
            .with("pages", "2"),
    )
    .unwrap();
    assert_eq!(auto.files, vec![dir.path().join("base.pptx")]);
    let auto_names = zip_names(&fs::read(&auto.files[0]).unwrap());
    assert!(
        auto_names
            .iter()
            .any(|name| name == "ppt/slides/slide1.xml")
    );
    assert!(
        !auto_names
            .iter()
            .any(|name| name == "ppt/slides/slide2.xml")
    );

    // Calidad fuera de rango, texto no numérico y PDF cifrado.
    for quality in ["0", "101", "abc"] {
        let error = run(
            "pdf.pdf_to_powerpoint",
            ToolInput::new()
                .with("file", path_text(&source))
                .with("quality", quality),
        )
        .unwrap_err();
        assert!(matches!(error, ToolError::Invalid(_)), "{quality}: {error}");
    }
    let protected = dir.path().join("protegido.pdf");
    encrypt_fixture(&source, &protected, "clave");
    let error = run(
        "pdf.pdf_to_powerpoint",
        ToolInput::new().with("file", path_text(&protected)),
    )
    .unwrap_err();
    assert!(error.to_string().contains("contraseña"), "{error}");
}

fn extract_zip_to_dir(bytes: &[u8], target: &Path) {
    fs::create_dir_all(target).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().replace('/', "__");
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        fs::write(target.join(name), content).unwrap();
    }
}

#[test]
#[ignore = "genera artefactos de muestra si DUX_SNAPSHOT_DIR está definida"]
fn snapshot_ronda_18b_herramientas_pdf() {
    let Some(dir) = std::env::var_os("DUX_SNAPSHOT_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    fs::create_dir_all(&dir).unwrap();
    let rich = dir.join("ejemplo.pdf");
    rich_pdf(&rich);

    // 1) Recortar PDF (márgenes en milímetros; comprobar CropBox resultante).
    let cropped = dir.join("recortado.pdf");
    let crop = run(
        "pdf.crop",
        ToolInput::new()
            .with("file", path_text(&rich))
            .with("top", "10")
            .with("bottom", "10")
            .with("left", "8")
            .with("right", "8")
            .with("pages", "1-2")
            .with("output", path_text(&cropped)),
    )
    .unwrap();
    fs::write(dir.join("recorte.txt"), crop.text.unwrap_or_default()).unwrap();
    let doc = Document::load(&cropped).unwrap();
    let mut boxes = String::new();
    for page in [1u32, 2] {
        let page_id = doc.get_pages()[&page];
        let dict = doc.get_dictionary(page_id).unwrap();
        let media = dict
            .get(b"MediaBox")
            .ok()
            .and_then(|value| value.as_array().ok().cloned())
            .unwrap_or_default();
        boxes.push_str(&format!(
            "Página {page}: MediaBox {media:?} · CropBox {:?}\n",
            crop_box(&doc, page)
        ));
    }
    fs::write(dir.join("recorte-cropbox.txt"), boxes).unwrap();

    // 2) Reparar PDF: truncar el archivo justo después del último endobj.
    let bytes = fs::read(&rich).unwrap();
    let end = bytes
        .windows(6)
        .rposition(|window| window == b"endobj")
        .unwrap()
        + 6;
    let damaged = dir.join("danado.pdf");
    fs::write(&damaged, &bytes[..end]).unwrap();
    let repaired = dir.join("reparado.pdf");
    let repair = run(
        "pdf.repair",
        ToolInput::new()
            .with("file", path_text(&damaged))
            .with("output", path_text(&repaired)),
    )
    .unwrap();
    fs::write(dir.join("reparacion.txt"), repair.text.unwrap_or_default()).unwrap();

    // 3) Comparar PDF: dos documentos con una línea cambiada, una añadida y una página.
    let compare_a = dir.join("comparar-a.pdf");
    let compare_b = dir.join("comparar-b.pdf");
    lines_pdf(
        &compare_a,
        &[
            &[
                "Informe.",
                "Primera línea igual.",
                "Línea que cambia.",
                "Última línea de cierre amplia.",
            ],
            &["Página dos."],
        ],
    );
    lines_pdf(
        &compare_b,
        &[
            &[
                "Informe.",
                "Primera línea igual.",
                "Línea cambiada.",
                "Última línea de cierre amplia.",
                "Línea añadida que resulta ser la más larga de todas.",
            ],
            &["Página dos."],
        ],
    );
    let compare = run(
        "pdf.compare",
        ToolInput::new()
            .with("file_a", path_text(&compare_a))
            .with("file_b", path_text(&compare_b))
            .with("output", path_text(&dir.join("comparacion.txt"))),
    )
    .unwrap();
    fs::write(
        dir.join("comparacion-resumen.txt"),
        compare.text.unwrap_or_default(),
    )
    .unwrap();

    // 4) PDF a Excel: paquete XLSX y partes descomprimidas para revisar el XML.
    let xlsx = dir.join("ejemplo.xlsx");
    let excel = run(
        "pdf.pdf_to_excel",
        ToolInput::new()
            .with("file", path_text(&rich))
            .with("output", path_text(&xlsx)),
    )
    .unwrap();
    fs::write(dir.join("excel.txt"), excel.text.unwrap_or_default()).unwrap();
    extract_zip_to_dir(&fs::read(&xlsx).unwrap(), &dir.join("ejemplo-xlsx-xml"));

    // 5) PDF a PowerPoint: paquete PPTX con las páginas renderizadas por PDFium.
    let pptx = dir.join("ejemplo.pptx");
    let slides = run(
        "pdf.pdf_to_powerpoint",
        ToolInput::new()
            .with("file", path_text(&rich))
            .with("pages", "1-2")
            .with("output", path_text(&pptx)),
    )
    .unwrap();
    fs::write(dir.join("powerpoint.txt"), slides.text.unwrap_or_default()).unwrap();
    extract_zip_to_dir(&fs::read(&pptx).unwrap(), &dir.join("ejemplo-pptx-xml"));
}
