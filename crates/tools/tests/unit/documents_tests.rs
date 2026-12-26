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
    let items = files_items(&result);
    assert_eq!(items.len(), 1);
    assert_file_item(&items[0], "unido.pdf", "PDF");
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
    assert_eq!(pdf_word_items.len(), 2);
    assert!(pdf_word_items[0].hero);
    assert_eq!(
        pdf_word_items[0].label,
        t("tools.pdf.pdf_to_word.out.pages")
    );
    assert_eq!(pdf_word_items[0].value, "2");
    assert_eq!(
        pdf_word_items[1].label,
        t("tools.pdf.pdf_to_word.out.paragraphs")
    );
    let bytes = fs::read(&output).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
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
    assert_eq!(tools.len(), 19, "herramientas de PDF y documentos");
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
    assert_eq!(ids.len(), 19);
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
    "tools.pdf.pdf_to_word.out.paragraphs",
    "tools.pdf.pdf_to_word.out.output",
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
];
