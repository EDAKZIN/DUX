//! Conversión de PDF a Excel (XLSX OOXML propio): tablas detectadas por layout como filas
//! y columnas; el texto sin tabla se vuelca una fila por bloque en la columna A (los títulos
//! y párrafos tal cual, las listas con su marcador y las imágenes se omiten). Una única hoja
//! llamada según el idioma, con filas vacías entre tablas y páginas. Los valores numéricos
//! puros (`1234.5`, `-3,50`) se escriben como número; el resto, como texto inline.

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;

use super::docxutil::xml_escape;
use super::layout::{Block, PageLayout, Run};
use super::ooxml::{XML_DECL, package_zip};
use super::pdf_tools::{analyze_selected, load_pdf_bytes};
use super::pdfutil::parse_page_selection;
use super::{
    FILTER_PDF, FILTER_XLSX, descriptor, required_path, resolve_output, stats_view, write_bytes,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(PdfToExcel)]
}

/// Celda de la hoja: número ya normalizado o texto plano.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cell {
    Text(String),
    Number(String),
}

/// Fila de la hoja; sin celdas equivale a una fila vacía separadora.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SheetRow {
    pub cells: Vec<Cell>,
    pub header: bool,
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn runs_text(runs: &[Run]) -> String {
    let joined: String = runs.iter().map(|run| run.text.as_str()).collect();
    collapse_ws(&joined)
}

/// Normaliza un número puro de celda (`1234.5`, `-3,50`, `3`); si no lo es devuelve `None`.
pub(crate) fn numeric_value(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let (sign, rest) = match text.as_bytes()[0] {
        b'-' => ("-", &text[1..]),
        b'+' => ("", &text[1..]),
        _ => ("", text),
    };
    if rest.contains('.') && rest.contains(',') {
        return None;
    }
    let normalized = rest.replace(',', ".");
    let bytes = normalized.as_bytes();
    let mut digits = 0usize;
    let mut dots = 0usize;
    let mut dot_at = 0usize;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte.is_ascii_digit() {
            digits += 1;
        } else if byte == b'.' {
            dots += 1;
            dot_at = index;
        } else {
            return None;
        }
    }
    if digits == 0 || dots > 1 {
        return None;
    }
    if dots == 1 && (dot_at == 0 || dot_at + 1 == bytes.len()) {
        return None;
    }
    let value: f64 = normalized.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some(format!("{sign}{normalized}"))
}

fn cell_from_text(text: &str) -> Cell {
    match numeric_value(text) {
        Some(number) => Cell::Number(number),
        None => Cell::Text(text.trim().to_string()),
    }
}

fn push_blank(rows: &mut Vec<SheetRow>) {
    if !rows.is_empty() && !rows.last().is_some_and(|row| row.cells.is_empty()) {
        rows.push(SheetRow {
            cells: Vec::new(),
            header: false,
        });
    }
}

/// Convierte páginas analizadas en filas; devuelve (filas, tablas, filas con datos).
fn build_rows(pages: &[PageLayout]) -> (Vec<SheetRow>, usize, usize) {
    let mut rows: Vec<SheetRow> = Vec::new();
    let mut tables = 0usize;
    for (page_index, page) in pages.iter().enumerate() {
        if page_index > 0 {
            push_blank(&mut rows);
        }
        for block in &page.blocks {
            match block {
                Block::Table { rows: table } => {
                    if table.is_empty() {
                        continue;
                    }
                    tables += 1;
                    push_blank(&mut rows);
                    for (row_index, row) in table.iter().enumerate() {
                        rows.push(SheetRow {
                            cells: row
                                .iter()
                                .map(|runs| cell_from_text(&runs_text(runs)))
                                .collect(),
                            header: row_index == 0,
                        });
                    }
                    push_blank(&mut rows);
                }
                Block::Heading { runs, .. } | Block::Paragraph { runs } => {
                    let text = runs_text(runs);
                    if !text.is_empty() {
                        rows.push(SheetRow {
                            cells: vec![Cell::Text(text)],
                            header: false,
                        });
                    }
                }
                Block::ListItem {
                    ordered,
                    indent,
                    runs,
                } => {
                    let text = runs_text(runs);
                    if !text.is_empty() {
                        let pad = "  ".repeat((*indent).min(4) as usize);
                        let marker = if *ordered { "-" } else { "•" };
                        rows.push(SheetRow {
                            cells: vec![Cell::Text(format!("{pad}{marker} {text}"))],
                            header: false,
                        });
                    }
                }
                Block::Image { .. } | Block::PageBreak => {}
            }
        }
    }
    while rows.last().is_some_and(|row| row.cells.is_empty()) {
        rows.pop();
    }
    let data_rows = rows.iter().filter(|row| !row.cells.is_empty()).count();
    (rows, tables, data_rows)
}

/// Letra(s) de columna para un índice 0-based (`0` → `A`, `26` → `AA`).
pub(crate) fn column_name(mut index: usize) -> String {
    let mut name = String::new();
    loop {
        name.push((b'A' + (index % 26) as u8) as char);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    name.chars().rev().collect()
}

/// XML de `xl/worksheets/sheet1.xml` con celdas `inlineStr` y números `t="n"`.
pub(crate) fn render_sheet_xml(rows: &[SheetRow]) -> String {
    let mut out = String::new();
    out.push_str(XML_DECL);
    out.push_str(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
    );
    for (row_index, row) in rows.iter().enumerate() {
        let number = row_index + 1;
        if row.cells.is_empty() {
            out.push_str(&format!("<row r=\"{number}\"/>"));
            continue;
        }
        out.push_str(&format!("<row r=\"{number}\">"));
        for (column, cell) in row.cells.iter().enumerate() {
            let reference = format!("{}{number}", column_name(column));
            let style = if row.header { " s=\"1\"" } else { "" };
            match cell {
                Cell::Text(text) if text.is_empty() => {}
                Cell::Text(text) => {
                    out.push_str(&format!(
                        "<c r=\"{reference}\"{style} t=\"inlineStr\"><is><t>{}</t></is></c>",
                        xml_escape(text)
                    ));
                }
                Cell::Number(value) => {
                    out.push_str(&format!(
                        "<c r=\"{reference}\"{style} t=\"n\"><v>{value}</v></c>"
                    ));
                }
            }
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData></worksheet>");
    out
}

const STYLES_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"2\">\
<font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
<font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font>\
</fonts>\
<fills count=\"2\">\
<fill><patternFill patternType=\"none\"/></fill>\
<fill><patternFill patternType=\"gray125\"/></fill>\
</fills>\
<borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"2\">\
<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
<xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/>\
</cellXfs>\
<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
</styleSheet>";

/// Genera el paquete XLSX completo (una hoja) y devuelve sus bytes.
pub(crate) fn build_xlsx(rows: &[SheetRow], sheet_name: &str) -> Result<Vec<u8>, ToolError> {
    let sheet = render_sheet_xml(rows);
    let workbook = format!(
        "{XML_DECL}<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
        xml_escape(sheet_name)
    );
    let content_types = format!(
        "{XML_DECL}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
</Types>"
    );
    let root_rels = format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>"
    );
    let workbook_rels = format!(
        "{XML_DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
</Relationships>"
    );
    let entries = vec![
        (
            "[Content_Types].xml".to_string(),
            content_types.into_bytes(),
        ),
        ("_rels/.rels".to_string(), root_rels.into_bytes()),
        ("xl/workbook.xml".to_string(), workbook.into_bytes()),
        (
            "xl/_rels/workbook.xml.rels".to_string(),
            workbook_rels.into_bytes(),
        ),
        ("xl/styles.xml".to_string(), STYLES_XML.as_bytes().to_vec()),
        ("xl/worksheets/sheet1.xml".to_string(), sheet.into_bytes()),
    ];
    package_zip(entries, "XLSX")
}

struct PdfToExcel;

impl Tool for PdfToExcel {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.pdf_to_excel", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.pdf_to_excel.field.file",
                )
                .required(),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.pdf_to_excel.field.pages",
                )
                .placeholder("tools.pdf.pdf_to_excel.field.pages.placeholder")
                .hint("tools.pdf.pdf_to_excel.field.pages.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_XLSX),
                    "tools.pdf.pdf_to_excel.field.output",
                )
                .hint("tools.pdf.pdf_to_excel.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let (bytes, _doc, total) = load_pdf_bytes(&source)?;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let message = t("tools.pdf.pdf_to_excel.progress");
        let pages = analyze_selected(&bytes, &selected, &message, ctx)?;
        let (rows, tables, data_rows) = build_rows(&pages);
        let sheet_name = t("tools.pdf.pdf_to_excel.sheet");
        let package = build_xlsx(&rows, &sheet_name)?;
        let output = resolve_output(&source, input.text("output"), "xlsx", "-convertido")?;
        write_bytes(&output, &package)?;
        ctx.progress(1.0, &message);

        let tables_label = t("tools.pdf.pdf_to_excel.out.tables");
        let rows_label = t("tools.pdf.pdf_to_excel.out.rows");
        let output_label = t("tools.pdf.pdf_to_excel.out.output");
        let text = format!(
            "{tables_label}: {tables} · {rows_label}: {data_rows} · {output_label}: {}",
            output.display()
        );
        let view = stats_view(
            StatItem::new(rows_label, data_rows.to_string()).hero(),
            vec![StatItem::new(tables_label, tables.to_string())],
        );
        let files = vec![output.clone()];
        Ok(ToolOutput::mixed(Some(text), files, None).with_view(view))
    }
}
