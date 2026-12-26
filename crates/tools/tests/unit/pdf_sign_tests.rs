use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use dux_contracts::result::{ResultView, StatItem, StatsView};
use dux_contracts::tool::{FieldKind, Tool, ToolError, ToolInput, ToolOutput};
use dux_core::i18n::t;
use lopdf::Document;

use super::*;
use crate::SimpleContext;
use crate::documents::pdfutil::{FontKind, PdfBuilder};
use crate::temp_dir;

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn run(input: ToolInput) -> Result<ToolOutput, ToolError> {
    let tool = Sign;
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run(&input, &ctx)
}

/// PDF A4 con una línea de texto por página.
fn fixture_pdf(path: &Path, pages: &[&str]) {
    let mut builder = PdfBuilder::new();
    for text in pages {
        let page = builder.add_a4_page();
        page.draw_text(FontKind::Regular, 12.0, 56.0, 80.0, (20, 20, 20), text);
    }
    builder.save(path).unwrap();
}

fn page_texts(path: &Path) -> Vec<String> {
    let doc = Document::load(path).unwrap();
    let total = doc.get_pages().len() as u32;
    (1..=total)
        .map(|number| doc.extract_text(&[number]).unwrap())
        .collect()
}

fn page_content_len(path: &Path, page_number: u32) -> usize {
    let doc = Document::load(path).unwrap();
    let pages = doc.get_pages();
    doc.get_page_content(pages[&page_number]).len()
}

fn stats_items(output: &ToolOutput) -> &[StatItem] {
    match output.view.as_ref() {
        Some(ResultView::Stats(StatsView { items })) => items,
        other => panic!("se esperaba vista Stats, hay {other:?}"),
    }
}

fn hero(output: &ToolOutput) -> &StatItem {
    let items = stats_items(output);
    assert_eq!(items.iter().filter(|item| item.hero).count(), 1);
    items.iter().find(|item| item.hero).unwrap()
}

fn today() -> String {
    chrono::Local::now().format("%d/%m/%Y").to_string()
}

fn signed_label() -> String {
    t("tools.pdf.sign.label.signed")
}

/// Claves usadas por la firma que no cuelgan del descriptor.
const RUNTIME_KEYS: &[&str] = &[
    "tools.pdf.sign.progress",
    "tools.pdf.sign.label.signed",
    "tools.pdf.sign.label.date",
    "tools.pdf.sign.out.signed",
    "tools.pdf.sign.out.pages",
    "tools.pdf.sign.out.output",
];

#[test]
fn firma_por_defecto_en_la_ultima_pagina() {
    let dir = temp_dir("firma");
    let source = dir.path().join("contrato.pdf");
    fixture_pdf(&source, &["Uno", "Dos", "Tres"]);
    let before: Vec<usize> = (1..=3).map(|n| page_content_len(&source, n)).collect();
    let date_before = today();
    let output = dir.path().join("firmado.pdf");
    let result = run(ToolInput::new()
        .with("file", path_text(&source))
        .with("name", "Ana García")
        .with("role", "Directora")
        .with("output", path_text(&output)))
    .unwrap();
    let date_after = today();

    assert_eq!(result.files, vec![output.clone()]);
    assert!(output.exists());
    let doc = Document::load(&output).unwrap();
    assert_eq!(doc.get_pages().len(), 3);

    // Solo la última página lleva la firma.
    let texts = page_texts(&output);
    let label = signed_label();
    assert!(!texts[0].contains(&label));
    assert!(!texts[1].contains(&label));
    let signed = &texts[2];
    assert!(signed.contains(&format!("{label}: Ana García")), "{signed}");
    assert!(signed.contains("Directora"), "{signed}");
    let date_label = t("tools.pdf.sign.label.date");
    let date_ok = signed.contains(&format!("{date_label}: {date_before}"))
        || signed.contains(&format!("{date_label}: {date_after}"));
    assert!(date_ok, "falta la fecha en: {signed}");

    // El contenido de la página firmada crece; las demás no cambian.
    assert!(
        page_content_len(&output, 3) > before[2],
        "la página firmada debe crecer"
    );
    assert_eq!(page_content_len(&output, 1), before[0]);
    assert_eq!(page_content_len(&output, 2), before[1]);

    // Recursos de la página firmada: fondo translúcido y fuentes propias de la firma.
    let page_id = doc.get_pages()[&3];
    let resources = doc
        .get_dictionary(page_id)
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .as_reference()
        .unwrap();
    let resources = doc.get_dictionary(resources).unwrap();
    let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
    assert!(fonts.has(b"DuxSH"));
    assert!(fonts.has(b"DuxSB"));
    let states = resources.get(b"ExtGState").unwrap().as_dict().unwrap();
    assert!(states.has(b"DuxSigGS"));
    let content = String::from_utf8_lossy(&doc.get_page_content(page_id)).into_owned();
    assert!(content.contains("/DuxSigGS gs"));
    assert!(content.contains("/DuxSB"));
    assert!(content.contains("/DuxSH"));
    let first_id = doc.get_pages()[&1];
    let first_resources = doc
        .get_dictionary(first_id)
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .as_reference()
        .unwrap();
    let first_resources = doc.get_dictionary(first_resources).unwrap();
    assert!(!first_resources.has(b"ExtGState"));
    assert!(!String::from_utf8_lossy(&doc.get_page_content(first_id)).contains("DuxSig"));

    // Vista y texto de salida.
    let view_hero = hero(&result);
    assert_eq!(view_hero.label, t("tools.pdf.sign.out.pages"));
    assert_eq!(view_hero.value, "1");
    assert_eq!(view_hero.detail.as_deref(), Some("Ana García"));
    let items = stats_items(&result);
    let date_item = items
        .iter()
        .find(|item| item.label == date_label)
        .expect("fecha en la vista");
    assert!(date_item.value == date_before || date_item.value == date_after);
    let text = result.text.unwrap();
    assert!(
        text.contains(&format!("{}: Ana García", t("tools.pdf.sign.out.signed"))),
        "{text}"
    );
    assert!(
        text.contains(&format!("{}: 3", t("tools.pdf.sign.out.pages"))),
        "{text}"
    );
    assert!(text.contains(&output.display().to_string()), "{text}");
}

#[test]
fn paginas_varias_todas_y_sin_fecha() {
    let dir = temp_dir("firma-paginas");
    let source = dir.path().join("doc.pdf");
    fixture_pdf(&source, &["Uno", "Dos", "Tres"]);

    let two = dir.path().join("dos.pdf");
    let result = run(ToolInput::new()
        .with("file", path_text(&source))
        .with("name", "Luis Pérez")
        .with("pages", "1,3")
        .with("date", "false")
        .with("output", path_text(&two)))
    .unwrap();
    let texts = page_texts(&two);
    let label = signed_label();
    assert!(texts[0].contains(&format!("{label}: Luis Pérez")));
    assert!(!texts[1].contains(&label));
    assert!(texts[2].contains(&format!("{label}: Luis Pérez")));
    let all = texts.join("\n");
    assert!(!all.contains(&t("tools.pdf.sign.label.date")), "{all}");
    assert_eq!(hero(&result).value, "2");
    assert_eq!(stats_items(&result).len(), 1, "sin fecha no hay extra");
    let text = result.text.unwrap();
    assert!(
        text.contains(&format!("{}: 1, 3", t("tools.pdf.sign.out.pages"))),
        "{text}"
    );

    for pages in ["todas", "TODAS", "all", "1-"] {
        let output = dir.path().join(format!("{}.pdf", pages.replace('-', "_")));
        let result = run(ToolInput::new()
            .with("file", path_text(&source))
            .with("name", "Ana")
            .with("pages", pages)
            .with("output", path_text(&output)))
        .unwrap();
        assert_eq!(hero(&result).value, "3", "páginas {pages}");
        assert!(
            page_texts(&output)
                .iter()
                .all(|text| text.contains(&format!("{label}: Ana")))
        );
    }

    let middle = dir.path().join("medio.pdf");
    let result = run(ToolInput::new()
        .with("file", path_text(&source))
        .with("name", "Ana")
        .with("pages", "2-3")
        .with("output", path_text(&middle)))
    .unwrap();
    assert_eq!(hero(&result).value, "2");
    let texts = page_texts(&middle);
    assert!(!texts[0].contains(&label));
    assert!(texts[1].contains(&format!("{label}: Ana")));
    assert!(texts[2].contains(&format!("{label}: Ana")));
}

#[test]
fn nombre_largo_se_recorta_salida_por_defecto_y_errores() {
    let dir = temp_dir("firma-validacion");
    let source = dir.path().join("base.pdf");
    fixture_pdf(&source, &["Uno", "Dos", "Tres"]);

    // Sin `output` se escribe <nombre>-firmado.pdf junto al original.
    let long_name = "María de los Ángeles Fernández Rodríguez de la Concepción";
    let result = run(ToolInput::new()
        .with("file", path_text(&source))
        .with("name", long_name))
    .unwrap();
    let expected_output = dir.path().join("base-firmado.pdf");
    assert_eq!(result.files, vec![expected_output.clone()]);
    let signed = page_texts(&expected_output)[2].clone();
    let kept: String = long_name.chars().take(40).collect();
    assert_eq!(kept.chars().count(), 40);
    assert!(
        signed.contains(&format!("{}: {kept}", signed_label())),
        "{signed}"
    );
    assert!(!signed.contains("Concepción"), "{signed}");

    // Nombre vacío o solo espacios.
    for name in ["", "   ", "\t\n"] {
        assert!(matches!(
            run(ToolInput::new()
                .with("file", path_text(&source))
                .with("name", name)),
            Err(ToolError::Invalid(_))
        ));
    }
    // Páginas fuera de rango o mal escritas.
    for pages in ["0", "4", "9", "3-1", "abc", "1-9", "2,,3"] {
        assert!(
            matches!(
                run(ToolInput::new()
                    .with("file", path_text(&source))
                    .with("name", "Ana")
                    .with("pages", pages)),
                Err(ToolError::Invalid(_))
            ),
            "páginas {pages:?} deberían fallar"
        );
    }
    // Archivo inexistente y PDF no válido.
    assert!(matches!(
        run(ToolInput::new()
            .with("file", path_text(&dir.path().join("no-existe.pdf")))
            .with("name", "Ana")),
        Err(ToolError::Invalid(_))
    ));
    let broken = dir.path().join("roto.pdf");
    fs::write(&broken, b"esto no es un PDF").unwrap();
    assert!(matches!(
        run(ToolInput::new()
            .with("file", path_text(&broken))
            .with("name", "Ana")),
        Err(ToolError::Invalid(_))
    ));
    // Salida igual a la entrada.
    assert!(matches!(
        run(ToolInput::new()
            .with("file", path_text(&source))
            .with("name", "Ana")
            .with("output", path_text(&source))),
        Err(ToolError::Invalid(_))
    ));

    // PDF cifrado: la firma no admite contraseña.
    let protected = dir.path().join("cifrado.pdf");
    let protect = crate::documents::tools()
        .into_iter()
        .find(|tool| tool.descriptor().id == "pdf.protect")
        .unwrap();
    protect
        .run(
            &ToolInput::new()
                .with("file", path_text(&source))
                .with("password", "clave")
                .with("output", path_text(&protected)),
            &SimpleContext::new(std::env::temp_dir()),
        )
        .unwrap();
    let error = run(ToolInput::new()
        .with("file", path_text(&protected))
        .with("name", "Ana"))
    .unwrap_err();
    assert!(
        matches!(&error, ToolError::Failed(message) if message.contains("protegido")),
        "{error:?}"
    );
}

#[test]
fn helpers_de_paginas_texto_y_ajuste() {
    assert_eq!(parse_sign_pages("", 5).unwrap(), vec![5]);
    assert_eq!(parse_sign_pages("   ", 5).unwrap(), vec![5]);
    assert_eq!(parse_sign_pages("todas", 3).unwrap(), vec![1, 2, 3]);
    assert_eq!(parse_sign_pages("ALL", 2).unwrap(), vec![1, 2]);
    assert_eq!(parse_sign_pages("1,3-4", 5).unwrap(), vec![1, 3, 4]);
    assert!(parse_sign_pages("0", 3).is_err());
    assert!(parse_sign_pages("4", 3).is_err());
    assert!(parse_sign_pages("3-1", 3).is_err());

    assert_eq!(
        sign_name("  Ana \n María   López ").unwrap(),
        "Ana María López"
    );
    assert!(sign_name(" \t ").is_err());
    assert_eq!(sign_name(&"x".repeat(50)).unwrap().chars().count(), 40);
    assert_eq!(sign_role("  "), None);
    assert_eq!(sign_role(" Directora "), Some("Directora".to_string()));
    assert_eq!(sign_role(&"y".repeat(80)).unwrap().chars().count(), 60);

    assert_eq!(fit_text("Corto", FontKind::Regular, 9.0, 200.0), "Corto");
    let long = "palabra ".repeat(30);
    let fitted = fit_text(&long, FontKind::Bold, 11.0, 120.0);
    assert!(fitted.ends_with('…'), "{fitted}");
    assert!(FontKind::Bold.text_width(&fitted, 11.0) <= 120.0 + 0.01);
}

#[test]
fn operadores_de_firma_con_fondo_linea_y_textos() {
    let ops = signature_ops(
        "Firmado: Ana Garcia",
        Some("Directora"),
        Some("Fecha: 26/12/2026"),
        595.28,
        841.89,
    );
    let text = String::from_utf8(ops).unwrap();
    assert!(text.contains("q /DuxSigGS gs 1 1 1 rg 0.78 0.81 0.85 RG 0.6 w "));
    assert!(text.contains(" re B Q"));
    assert!(text.contains(" l S Q"));
    let bg = text.find(" re B Q").unwrap();
    let line = text.find(" l S Q").unwrap();
    let name = text.find("/DuxSB 11 Tf").unwrap();
    let role = text.find("/DuxSH 9 Tf").unwrap();
    assert!(bg < line && line < name && name < role, "orden de dibujo");
    assert!(text.contains("(Firmado: Ana Garcia) Tj"));
    assert!(text.contains("(Directora) Tj"));
    assert!(text.contains("(Fecha: 26/12/2026) Tj"));
    assert!(text.contains("q 0.15 0.2 0.28 RG 1.2 w"));

    // Sin cargo ni fecha solo hay un texto pequeño de nombre (fuente negrita).
    let bare =
        String::from_utf8(signature_ops("Firmado: Ana", None, None, 595.28, 841.89)).unwrap();
    assert!(!bare.contains("/DuxSH"));
    assert!(bare.contains("/DuxSB 11 Tf"));

    // El fondo siempre queda dentro de la página, incluso en páginas pequeñas.
    for (width, height) in [(595.28f32, 841.89f32), (200.0, 120.0), (120.0, 90.0)] {
        let ops = String::from_utf8_lossy(&signature_ops(
            "Firmado: Un Nombre Muy Largo Que No Cabe",
            Some("Un cargo bastante largo también"),
            Some("Fecha: 26/12/2026"),
            width,
            height,
        ))
        .into_owned();
        let rect = ops.split(" re B Q").next().unwrap();
        let numbers: Vec<f32> = rect
            .rsplit(" 0.6 w ")
            .next()
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse::<f32>().unwrap())
            .collect();
        assert_eq!(numbers.len(), 4, "{rect}");
        let (x, y, w, h) = (numbers[0], numbers[1], numbers[2], numbers[3]);
        assert!(x >= 0.0 && y >= 0.0, "{numbers:?}");
        assert!(x + w <= width + 0.01, "{numbers:?} en {width}x{height}");
        assert!(y + h <= height + 0.01, "{numbers:?} en {width}x{height}");
        assert!(w > 0.0 && h > 0.0);
    }
}

#[test]
#[ignore = "genera artefactos de muestra si DUX_SNAPSHOT_DIR está definida"]
fn snapshot_renderizado_de_la_firma() {
    let Some(snap) = std::env::var_os("DUX_SNAPSHOT_DIR").map(std::path::PathBuf::from) else {
        println!("define DUX_SNAPSHOT_DIR para guardar el PDF firmado y su render");
        return;
    };
    let folder = snap.join("pdf-sign");
    fs::create_dir_all(&folder).unwrap();
    let dir = temp_dir("firma-snapshot");
    let source = dir.path().join("contrato.pdf");
    let mut builder = PdfBuilder::new();
    let page = builder.add_a4_page();
    page.draw_text(
        FontKind::Bold,
        18.0,
        56.0,
        72.0,
        (20, 20, 20),
        "Contrato de ejemplo",
    );
    for line in 0..14 {
        page.draw_text(
            FontKind::Regular,
            11.0,
            56.0,
            112.0 + line as f32 * 18.0,
            (55, 65, 81),
            "Texto de ejemplo del documento para comprobar la firma visible.",
        );
    }
    let page = builder.add_a4_page();
    page.draw_text(
        FontKind::Regular,
        11.0,
        56.0,
        120.0,
        (20, 20, 20),
        "Firmado por la otra parte:",
    );
    builder.save(&source).unwrap();
    let signed = folder.join("contrato-firmado.pdf");
    run(ToolInput::new()
        .with("file", path_text(&source))
        .with("name", "Ana García")
        .with("role", "Directora general")
        .with("pages", "todas")
        .with("output", path_text(&signed)))
    .unwrap();
    // Render de las páginas firmadas con PDFium (también valida que el PDF abre bien).
    let render_dir = dir.path().join("render");
    let rendered = crate::documents::tools()
        .into_iter()
        .find(|tool| tool.descriptor().id == "pdf.pdf_to_images")
        .unwrap()
        .run(
            &ToolInput::new()
                .with("file", path_text(&signed))
                .with("format", "png")
                .with("dpi", "150")
                .with("output_folder", path_text(&render_dir)),
            &SimpleContext::new(std::env::temp_dir()),
        )
        .unwrap();
    for (index, file) in rendered.files.iter().enumerate() {
        let target = folder.join(format!("pagina-{}.png", index + 1));
        fs::copy(file, &target).unwrap();
        println!("captura firma: {}", target.display());
    }
    println!("pdf firmado: {}", signed.display());
}

#[test]
fn claves_de_la_firma_documentadas() {
    let descriptor = Sign.descriptor();
    let available = crate::locale_keys();
    let mut used: BTreeSet<String> = BTreeSet::new();
    used.insert(descriptor.name_key.to_string());
    used.insert(descriptor.description_key.to_string());
    for field in descriptor.fields {
        used.insert(field.label_key.to_string());
        if let Some(hint) = field.hint_key {
            used.insert(hint.to_string());
        }
        if let Some(placeholder) = field.placeholder_key {
            used.insert(placeholder.to_string());
        }
        if let FieldKind::Choice(choices) = field.kind {
            for choice in choices {
                used.insert(choice.label_key.to_string());
            }
        }
    }
    used.extend(RUNTIME_KEYS.iter().map(|key| (*key).to_string()));
    let missing: Vec<&String> = used.difference(&available).collect();
    assert!(missing.is_empty(), "claves sin documentar: {missing:?}");
}
