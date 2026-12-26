//! Pruebas del analizador de layout: heurísticas puras con spans sintéticos,
//! renderizador Markdown y una integración real con PDFium sobre un PDF generado.

use std::path::Path;

use super::*;
use crate::temp_dir;

const A4_WIDTH: f32 = 595.28;
const A4_HEIGHT: f32 = 841.89;

fn span(text: &str, x: f32, baseline: f32, size: f32, bold: bool) -> Span {
    let width = text.chars().count() as f32 * size * 0.5;
    Span {
        text: text.to_string(),
        x,
        y: baseline,
        width,
        size,
        bold,
        italic: false,
        url: None,
    }
}

fn span_style(
    text: &str,
    x: f32,
    baseline: f32,
    size: f32,
    bold: bool,
    italic: bool,
    url: Option<&str>,
) -> Span {
    let mut value = span(text, x, baseline, size, bold);
    value.italic = italic;
    value.url = url.map(str::to_string);
    value
}

fn page(number: u32, spans: Vec<Span>) -> PageInput {
    PageInput {
        number,
        width: A4_WIDTH,
        height: A4_HEIGHT,
        spans,
        images: Vec::new(),
    }
}

fn text_of(runs: &[Run]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

fn blocks_text(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .map(|block| match block {
            Block::Heading { runs, .. } | Block::Paragraph { runs } => text_of(runs),
            Block::ListItem { runs, .. } => text_of(runs),
            Block::Table { rows } => rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| text_of(cell))
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Image { .. } => "[imagen]".to_string(),
            Block::PageBreak => "[salto]".to_string(),
        })
        .collect()
}

#[test]
fn titulos_por_tamano_y_parrafos_unidos() {
    let spans = vec![
        span("Título principal", 56.0, 80.0, 24.0, true),
        span(
            "Este es un párrafo de prueba que ocupa",
            56.0,
            130.0,
            12.0,
            false,
        ),
        span(
            "varias líneas seguidas para comprobar",
            56.0,
            147.4,
            12.0,
            false,
        ),
        span("que se unen en un solo bloque.", 56.0, 164.8, 12.0, false),
        span(
            "Segundo párrafo después de un hueco",
            56.0,
            199.6,
            12.0,
            false,
        ),
        span("con dos líneas.", 56.0, 217.0, 12.0, false),
        span("Esto termina una idea corta.", 56.0, 234.4, 12.0, false),
        span(
            "Y esta línea empieza otro párrafo.",
            56.0,
            251.8,
            12.0,
            false,
        ),
    ];
    let pages = analyze_pages(&[page(1, spans)]);
    let blocks = &pages[0].blocks;
    assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
    let texts = blocks_text(blocks);
    assert_eq!(texts[0], "Título principal");
    assert_eq!(
        texts[1],
        "Este es un párrafo de prueba que ocupa varias líneas seguidas para comprobar que se unen en un solo bloque."
    );
    assert_eq!(
        texts[2],
        "Segundo párrafo después de un hueco con dos líneas."
    );
    // Línea corta acabada en punto: nueva idea aunque el hueco sea normal.
    assert_eq!(texts[3], "Esto termina una idea corta.");
    assert_eq!(texts[4], "Y esta línea empieza otro párrafo.");
    assert_eq!(blocks.len(), 5);
}

#[test]
fn niveles_de_titulo_y_negrita_destacada() {
    let spans = vec![
        span("Título uno", 56.0, 80.0, 24.0, true),
        span("Sección dos", 56.0, 120.0, 16.0, true),
        span("Apartado tres", 56.0, 160.0, 14.0, true),
        span(
            "Texto de cuerpo normal que sirve de referencia.",
            56.0,
            220.0,
            12.0,
            false,
        ),
        span("Nota destacada", 56.0, 300.0, 12.0, true),
        span(
            "Otro texto normal que continúa el documento.",
            56.0,
            340.0,
            12.0,
            false,
        ),
    ];
    let pages = analyze_pages(&[page(1, spans)]);
    let blocks = &pages[0].blocks;
    let heading_levels: Vec<u8> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .collect();
    assert_eq!(heading_levels, vec![1, 2, 3, 3]);
    let texts = blocks_text(blocks);
    assert_eq!(texts[4], "Nota destacada");
    assert!(matches!(blocks[4], Block::Heading { level: 3, .. }));
    assert!(blocks.iter().all(|block| !matches!(
        block,
        Block::Heading { level, .. } if *level > 3
    )));
}

#[test]
fn listas_con_vinetas_numeros_sangria_y_continuacion() {
    let spans = vec![
        span(
            "Párrafo inicial para fijar el tamaño de cuerpo.",
            56.0,
            80.0,
            12.0,
            false,
        ),
        span("• Primer elemento de la lista", 56.0, 130.0, 12.0, false),
        span(
            "que continúa en la siguiente línea",
            60.0,
            147.4,
            12.0,
            false,
        ),
        span("• Segundo elemento de la lista", 56.0, 164.8, 12.0, false),
        span("1. Primer paso numerado", 56.0, 199.6, 12.0, false),
        span("2. Segundo paso numerado", 56.0, 217.0, 12.0, false),
        span("a) Alternativa con letra", 56.0, 234.4, 12.0, false),
        span("◦ Subelemento con sangría", 74.0, 251.8, 12.0, false),
    ];
    let pages = analyze_pages(&[page(1, spans)]);
    let blocks = &pages[0].blocks;
    assert!(matches!(blocks[0], Block::Paragraph { .. }));
    let lists: Vec<(bool, u8, String)> = blocks
        .iter()
        .filter_map(|block| match block {
            Block::ListItem {
                ordered,
                indent,
                runs,
            } => Some((*ordered, *indent, text_of(runs))),
            _ => None,
        })
        .collect();
    assert_eq!(
        lists,
        vec![
            (
                false,
                0,
                "Primer elemento de la lista que continúa en la siguiente línea".to_string()
            ),
            (false, 0, "Segundo elemento de la lista".to_string()),
            (true, 0, "Primer paso numerado".to_string()),
            (true, 0, "Segundo paso numerado".to_string()),
            (true, 0, "Alternativa con letra".to_string()),
            (false, 1, "Subelemento con sangría".to_string()),
        ]
    );
}

#[test]
fn une_palabras_partidas_con_guion() {
    let spans = vec![
        span("Este texto ofrece infor-", 56.0, 100.0, 12.0, false),
        span("mación clara y útil.", 56.0, 117.4, 12.0, false),
    ];
    let pages = analyze_pages(&[page(1, spans)]);
    let texts = blocks_text(&pages[0].blocks);
    assert_eq!(texts, vec!["Este texto ofrece información clara y útil."]);
}

#[test]
fn columnas_se_leen_de_izquierda_a_derecha() {
    let mut spans = Vec::new();
    let left = [
        "Columna izquierda primera línea",
        "sigue texto de la izquierda",
        "y termina aquí abajo.",
        "última línea izquierda.",
    ];
    let right = [
        "Columna derecha comienza aquí",
        "con su propio texto corrido",
        "que sigue en esta línea.",
        "y acaba al final.",
    ];
    for (index, line) in left.iter().enumerate() {
        spans.push(span(line, 56.0, 100.0 + index as f32 * 17.4, 12.0, false));
    }
    for (index, line) in right.iter().enumerate() {
        spans.push(span(line, 320.0, 100.0 + index as f32 * 17.4, 12.0, false));
    }
    let pages = analyze_pages(&[page(1, spans)]);
    let joined = blocks_text(&pages[0].blocks).join(" ");
    let left_start = joined
        .find("Columna izquierda primera línea")
        .expect("texto de la columna izquierda");
    let left_end = joined
        .find("última línea izquierda.")
        .expect("final de la columna izquierda");
    let right_start = joined
        .find("Columna derecha comienza aquí")
        .expect("texto de la columna derecha");
    let right_end = joined
        .find("y acaba al final.")
        .expect("final de la columna derecha");
    assert!(
        left_end < right_start,
        "orden de lectura incorrecto: {joined}"
    );
    assert!(left_start < left_end && right_start < right_end);
    assert!(
        !joined.contains("izquierda con su propio") && !joined.contains("derecha última línea"),
        "las columnas no deben mezclarse: {joined}"
    );
}

#[test]
fn tabla_por_columnas_alineadas() {
    let spans = vec![
        span("Tabla de productos y precios", 56.0, 90.0, 12.0, false),
        span("Producto", 56.0, 150.0, 12.0, true),
        span("Cantidad", 200.0, 150.0, 12.0, true),
        span("Precio", 340.0, 150.0, 12.0, true),
        span("Manzanas", 56.0, 170.0, 12.0, false),
        span("3", 200.0, 170.0, 12.0, false),
        span("2,50 €", 340.0, 170.0, 12.0, false),
        span("Peras", 56.0, 190.0, 12.0, false),
        span("10", 200.0, 190.0, 12.0, false),
        span("4,00 €", 340.0, 190.0, 12.0, false),
    ];
    let pages = analyze_pages(&[page(1, spans)]);
    let blocks = &pages[0].blocks;
    assert!(matches!(blocks[0], Block::Paragraph { .. }));
    let table = blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows } => Some(rows),
            _ => None,
        })
        .expect("tabla detectada");
    assert_eq!(table.len(), 3);
    assert_eq!(table[0].len(), 3);
    let cell = |row: usize, column: usize| text_of(&table[row][column]);
    assert_eq!(cell(0, 0), "Producto");
    assert_eq!(cell(0, 1), "Cantidad");
    assert_eq!(cell(0, 2), "Precio");
    assert_eq!(cell(1, 0), "Manzanas");
    assert_eq!(cell(1, 1), "3");
    assert_eq!(cell(1, 2), "2,50 €");
    assert_eq!(cell(2, 0), "Peras");
    assert_eq!(cell(2, 2), "4,00 €");
    assert!(
        table[0][0].first().is_some_and(|run| run.bold),
        "la cabecera conserva la negrita"
    );
}

#[test]
fn encabezados_y_pies_repetidos_se_omiten() {
    let build_page = |number: u32, body: &str| {
        page(
            number,
            vec![
                span("Informe DUX", 56.0, 40.0, 9.0, false),
                span(body, 56.0, 120.0, 12.0, false),
                span(&format!("Página {number} de 2"), 56.0, 820.0, 9.0, false),
            ],
        )
    };
    let pages = analyze_pages(&[
        build_page(1, "Contenido de la primera página."),
        build_page(2, "Contenido de la segunda página."),
    ]);
    for (index, page) in pages.iter().enumerate() {
        let texts = blocks_text(&page.blocks);
        let joined = texts.join(" ");
        assert!(
            !joined.contains("Informe DUX"),
            "encabezado filtrado: {joined}"
        );
        assert!(!joined.contains("Página "), "pie filtrado: {joined}");
        assert!(joined.contains(if index == 0 {
            "Contenido de la primera página."
        } else {
            "Contenido de la segunda página."
        }));
        assert_eq!(page.header.as_deref(), Some("Informe DUX"));
        assert_eq!(
            page.footer.as_deref(),
            Some(format!("Página {} de 2", index + 1).as_str())
        );
    }
}

#[test]
fn enlaces_se_fusionan_por_estilo_y_url() {
    let spans = vec![
        span_style(
            "Hola",
            56.0,
            100.0,
            12.0,
            false,
            false,
            Some("https://dux.local"),
        ),
        span_style(
            "mundo",
            86.0,
            100.0,
            12.0,
            false,
            false,
            Some("https://dux.local"),
        ),
        span_style("normal", 124.0, 100.0, 12.0, false, false, None),
    ];
    let pages = analyze_pages(&[page(1, spans)]);
    let Block::Paragraph { runs } = &pages[0].blocks[0] else {
        panic!("se esperaba un párrafo");
    };
    assert_eq!(runs[0].text, "Hola mundo");
    assert_eq!(runs[0].url.as_deref(), Some("https://dux.local"));
    let text = text_of(runs);
    assert_eq!(text, "Hola mundo normal");
}

#[test]
fn pagina_sin_texto_conserva_su_imagen() {
    let image = Block::Image {
        bytes: vec![1, 2, 3, 4],
        ext: "png",
        width: 12,
        height: 10,
    };
    let input = PageInput {
        number: 1,
        width: A4_WIDTH,
        height: A4_HEIGHT,
        spans: Vec::new(),
        images: vec![image.clone()],
    };
    let pages = analyze_pages(&[input]);
    assert!(!pages[0].has_text);
    assert_eq!(pages[0].blocks, vec![image]);
    let stats = count_stats(&pages);
    assert_eq!(stats.pages, 1);
    assert_eq!(stats.scanned, 1);
    assert_eq!(stats.images, 1);
}

#[test]
fn markdown_renderiza_bloques_y_escapa() {
    let blocks = vec![
        Block::Heading {
            level: 1,
            runs: vec![Run {
                text: "Título *raro*".to_string(),
                bold: false,
                italic: false,
                url: None,
            }],
        },
        Block::Paragraph {
            runs: vec![
                Run {
                    text: "Negrita".to_string(),
                    bold: true,
                    italic: false,
                    url: None,
                },
                Run {
                    text: " y ".to_string(),
                    bold: false,
                    italic: false,
                    url: None,
                },
                Run {
                    text: "cursiva".to_string(),
                    bold: false,
                    italic: true,
                    url: None,
                },
                Run {
                    text: " y ".to_string(),
                    bold: false,
                    italic: false,
                    url: None,
                },
                Run {
                    text: "DUX".to_string(),
                    bold: false,
                    italic: false,
                    url: Some("https://dux.local/a_b".to_string()),
                },
                Run {
                    text: " con [corchetes] y # y | y _ y \\".to_string(),
                    bold: false,
                    italic: false,
                    url: None,
                },
            ],
        },
        Block::ListItem {
            ordered: false,
            indent: 0,
            runs: vec![Run {
                text: "Uno".to_string(),
                bold: false,
                italic: false,
                url: None,
            }],
        },
        Block::ListItem {
            ordered: false,
            indent: 1,
            runs: vec![Run {
                text: "Dentro".to_string(),
                bold: false,
                italic: false,
                url: None,
            }],
        },
        Block::ListItem {
            ordered: true,
            indent: 0,
            runs: vec![Run {
                text: "Paso".to_string(),
                bold: false,
                italic: false,
                url: None,
            }],
        },
        Block::Table {
            rows: vec![
                vec![
                    vec![Run {
                        text: "Nombre".to_string(),
                        bold: true,
                        italic: false,
                        url: None,
                    }],
                    vec![Run {
                        text: "Valor".to_string(),
                        bold: true,
                        italic: false,
                        url: None,
                    }],
                ],
                vec![
                    vec![Run {
                        text: "A|B".to_string(),
                        bold: false,
                        italic: false,
                        url: None,
                    }],
                    vec![Run {
                        text: "2\nlínea".to_string(),
                        bold: false,
                        italic: false,
                        url: None,
                    }],
                ],
            ],
        },
        Block::Image {
            bytes: vec![9],
            ext: "png",
            width: 10,
            height: 10,
        },
        Block::PageBreak,
        Block::Image {
            bytes: vec![8],
            ext: "jpg",
            width: 10,
            height: 10,
        },
    ];
    let (markdown, images) = blocks_to_markdown(&blocks, "doc_files");
    let lines: Vec<&str> = markdown.split("\n\n").collect();
    assert_eq!(lines[0], "# Título \\*raro\\*");
    assert_eq!(
        lines[1],
        "**Negrita** y *cursiva* y [DUX](https://dux.local/a_b) con \\[corchetes\\] y \\# y \\| y \\_ y \\\\"
    );
    assert_eq!(lines[2], "- Uno");
    assert_eq!(lines[3], "  - Dentro");
    assert_eq!(lines[4], "1. Paso");
    assert_eq!(
        lines[5],
        "| **Nombre** | **Valor** |\n| --- | --- |\n| A\\|B | 2<br>línea |"
    );
    assert_eq!(lines[6], "![Imagen 1](doc_files/imagen-1.png)");
    assert_eq!(lines[7], "---");
    assert_eq!(lines[8], "![Imagen 2](doc_files/imagen-2.jpg)");
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].name, "imagen-1.png");
    assert_eq!(images[0].bytes, vec![9]);
    assert_eq!(images[1].name, "imagen-2.jpg");
    // Carpeta con espacios: destino entre ángulos.
    let (with_spaces, _) = blocks_to_markdown(
        &[Block::Image {
            bytes: vec![1],
            ext: "png",
            width: 4,
            height: 4,
        }],
        "mi carpeta_files",
    );
    assert_eq!(with_spaces, "![Imagen 1](<mi carpeta_files/imagen-1.png>)");
}

/// PDF A4 de dos páginas con título, párrafos, listas, tabla y columnas.
fn rich_pdf(path: &Path) {
    use crate::documents::pdfutil::{FontKind, PdfBuilder};

    let mut builder = PdfBuilder::new();
    {
        let page = builder.add_a4_page();
        let color = (20, 20, 20);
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
        let table_rows: [(&str, &str, &str); 3] = [
            ("Producto", "Cantidad", "Precio"),
            ("Manzanas", "3", "2,50"),
            ("Peras", "10", "4,00"),
        ];
        for (index, (first, second, third)) in table_rows.iter().enumerate() {
            let baseline = 360.0 + index as f32 * 20.0;
            page.draw_text(FontKind::Regular, 12.0, 56.0, baseline, color, first);
            page.draw_text(FontKind::Regular, 12.0, 200.0, baseline, color, second);
            page.draw_text(FontKind::Regular, 12.0, 340.0, baseline, color, third);
        }
    }
    {
        let page = builder.add_a4_page();
        let color = (20, 20, 20);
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
    builder.save(path).unwrap();
}

#[test]
fn pdfium_analiza_titulo_parrafo_lista_tabla_y_columnas() {
    if dux_core::sidecars::resolve("pdfium.dll").is_none() {
        return;
    }
    let dir = temp_dir("layout_pdf");
    let source = dir.path().join("rico.pdf");
    rich_pdf(&source);
    let bytes = std::fs::read(&source).unwrap();
    let mut calls = 0usize;
    let pages = analyze(&bytes, &[1, 2], |index, total| {
        assert_eq!(total, 2);
        assert_eq!(index, calls);
        calls += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(pages.len(), 2);
    let first = &pages[0];
    assert!(first.has_text);
    assert!(matches!(
        &first.blocks[0],
        Block::Heading { level: 1, runs } if text_of(runs) == "Informe de prueba"
    ));
    let paragraphs: Vec<String> = first
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph { runs } => Some(text_of(runs)),
            _ => None,
        })
        .collect();
    assert!(
        paragraphs.iter().any(|text| text
            == "Este párrafo de prueba tiene varias líneas que deben unirse en un solo bloque de texto."),
        "párrafos: {paragraphs:?}"
    );
    assert!(
        paragraphs
            .iter()
            .any(|text| text.contains("Segundo párrafo con listas"))
    );
    let lists: Vec<(bool, String)> = first
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::ListItem { ordered, runs, .. } => Some((*ordered, text_of(runs))),
            _ => None,
        })
        .collect();
    assert!(lists.contains(&(false, "Primer elemento".to_string())));
    assert!(lists.contains(&(false, "Segundo elemento".to_string())));
    assert!(lists.contains(&(true, "Paso numerado".to_string())));
    assert!(lists.contains(&(true, "Otro paso".to_string())));
    let table = first
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows } => Some(rows),
            _ => None,
        })
        .expect("tabla del PDF");
    assert_eq!(table.len(), 3);
    assert_eq!(text_of(&table[0][0]), "Producto");
    assert_eq!(text_of(&table[0][1]), "Cantidad");
    assert_eq!(text_of(&table[0][2]), "Precio");
    assert_eq!(text_of(&table[1][1]), "3");
    assert_eq!(text_of(&table[2][2]), "4,00");
    let second = &pages[1];
    assert!(matches!(
        &second.blocks[0],
        Block::Heading { level: 2, runs } if text_of(runs) == "Sección de columnas"
    ));
    let joined = blocks_text(&second.blocks).join(" ");
    assert!(joined.contains("Columna izquierda con texto"));
    assert!(joined.contains("Columna derecha con texto"));
    let left = joined.find("Columna izquierda con texto").unwrap();
    let right = joined.find("Columna derecha con texto").unwrap();
    assert!(left < right, "columnas fuera de orden: {joined}");

    let all = join_pages(&pages);
    let (markdown, _) = blocks_to_markdown(&all, "rico_files");
    for fragment in [
        "# Informe de prueba",
        "## Sección de columnas",
        "- Primer elemento",
        "1. Paso numerado",
        "| Producto | Cantidad | Precio |\n| --- | --- | --- |",
        "| Manzanas | 3 | 2,50 |",
        "| Peras | 10 | 4,00 |",
    ] {
        assert!(
            markdown.contains(fragment),
            "falta '{fragment}' en:\n{markdown}"
        );
    }
    assert_eq!(markdown.matches("\n\n---\n\n").count(), 1);
    let stats = count_stats(&pages);
    assert_eq!(stats.pages, 2);
    assert_eq!(stats.headings, 2);
    assert_eq!(stats.tables, 1);
    assert_eq!(stats.lists, 4);
}
