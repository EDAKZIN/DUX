//! Utilidades DOCX: lectura de `word/document.xml` y generación mínima de DOCX.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use dux_contracts::tool::ToolError;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::layout::{Block, Run};

/// Fragmento con formato básico de un párrafo Word.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DocxRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// Tamaño en puntos si el DOCX lo especifica.
    pub size: Option<f32>,
}

/// Párrafo leído de un DOCX (sus fragmentos con formato).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DocxParagraph {
    pub runs: Vec<DocxRun>,
}

impl DocxParagraph {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            runs: vec![DocxRun {
                text: text.into(),
                ..DocxRun::default()
            }],
        }
    }

    pub fn plain_text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

/// Escapa texto para XML (contenido y atributos).
pub(crate) fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Caracteres de control no permitidos en XML 1.0.
            ch if (ch as u32) < 0x20 && !matches!(ch, '\t' | '\n' | '\r') => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Genera un DOCX mínimo válido con un párrafo por línea de texto.
/// Se conserva para conversores simples; PDF a DOCX usa `write_docx_blocks`.
#[allow(dead_code)]
pub(crate) fn write_docx(path: &std::path::Path, paragraphs: &[String]) -> Result<(), ToolError> {
    let mut body = String::new();
    for paragraph in paragraphs {
        let text: String = paragraph
            .chars()
            .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
            .collect();
        if text.trim().is_empty() {
            body.push_str("<w:p/>");
        } else {
            body.push_str("<w:p><w:r><w:t xml:space=\"preserve\">");
            body.push_str(&xml_escape(&text));
            body.push_str("</w:t></w:r></w:p>");
        }
    }
    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>"
    );
    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
        <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
        <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
        <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
        </Types>";
    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
        </Relationships>";
    let document_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>";
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let entries: [(&str, &str); 4] = [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", root_rels),
        ("word/document.xml", &document_xml),
        ("word/_rels/document.xml.rels", document_rels),
    ];
    for (name, content) in entries {
        writer
            .start_file(name, options)
            .map_err(|error| ToolError::failed(format!("no se pudo crear el DOCX: {error}")))?;
        writer
            .write_all(content.as_bytes())
            .map_err(|error| ToolError::failed(format!("no se pudo crear el DOCX: {error}")))?;
    }
    let cursor = writer
        .finish()
        .map_err(|error| ToolError::failed(format!("no se pudo cerrar el DOCX: {error}")))?;
    super::write_bytes(path, &cursor.into_inner())
}

fn attribute_value(attribute: &quick_xml::events::attributes::Attribute<'_>) -> Option<String> {
    if attribute.key.local_name().as_ref() == "val" {
        Some(attribute.value.to_string())
    } else {
        None
    }
}

fn flag_value(value: Option<String>) -> bool {
    !matches!(
        value.as_deref().map(str::trim),
        Some("0") | Some("false") | Some("off")
    )
}

fn handle_property(run: &mut DocxRun, tag: &str, value: Option<String>) {
    match tag {
        "b" => run.bold = flag_value(value),
        "i" => run.italic = flag_value(value),
        "sz" => {
            if let Some(value) = value.and_then(|raw| raw.trim().parse::<f32>().ok())
                && value > 0.0
            {
                run.size = Some(value / 2.0);
            }
        }
        _ => {}
    }
}

fn heading_size(style: &str) -> Option<(f32, bool)> {
    let lower = style.to_lowercase();
    let is_heading =
        lower.contains("heading") || lower.contains("titulo") || lower.contains("título");
    if !is_heading {
        return None;
    }
    let level: u32 = lower
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(1);
    let size = match level {
        1 => 24.0,
        2 => 19.0,
        3 => 15.0,
        4 => 13.0,
        5 => 12.0,
        _ => 11.0,
    };
    Some((size, true))
}

/// Extrae párrafos y tablas básicas de un DOCX.
pub(crate) fn read_docx_paragraphs(bytes: &[u8]) -> Result<Vec<DocxParagraph>, ToolError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| ToolError::invalid(format!("el archivo no es un DOCX válido: {error}")))?;
    let mut xml = String::new();
    {
        let mut entry = archive
            .by_name("word/document.xml")
            .map_err(|_| ToolError::invalid("el DOCX no contiene 'word/document.xml'"))?;
        entry.read_to_string(&mut xml).map_err(|error| {
            ToolError::invalid(format!("no se pudo leer el contenido del DOCX: {error}"))
        })?;
    }
    parse_document_xml(&xml)
}

fn parse_document_xml(xml: &str) -> Result<Vec<DocxParagraph>, ToolError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut paragraphs: Vec<DocxParagraph> = Vec::new();
    let mut in_paragraph = false;
    let mut in_run = false;
    let mut in_run_props = false;
    let mut in_paragraph_props = false;
    let mut in_text = false;
    let mut paragraph_style: Option<String> = None;
    let mut paragraph_runs: Vec<DocxRun> = Vec::new();
    let mut current_run = DocxRun::default();
    let mut cell_depth = 0usize;
    let mut cell_paragraphs: Vec<DocxParagraph> = Vec::new();
    let mut row_cells: Vec<String> = Vec::new();

    let finish_paragraph = |runs: &mut Vec<DocxRun>,
                            style: &mut Option<String>,
                            cell_depth: usize,
                            cell_paragraphs: &mut Vec<DocxParagraph>,
                            paragraphs: &mut Vec<DocxParagraph>| {
        let mut taken = std::mem::take(runs);
        let mut style = style.take();
        if let Some(name) = style.take()
            && let Some((size, bold)) = heading_size(&name)
        {
            for run in &mut taken {
                if run.size.is_none() {
                    run.size = Some(size);
                }
                run.bold = run.bold || bold;
            }
        }
        let paragraph = DocxParagraph { runs: taken };
        if paragraph.plain_text().trim().is_empty() {
            return;
        }
        if cell_depth > 0 {
            cell_paragraphs.push(paragraph);
        } else {
            paragraphs.push(paragraph);
        }
    };

    loop {
        let event = reader.read_event().map_err(|error| {
            ToolError::invalid(format!("el XML del DOCX no es válido: {error}"))
        })?;
        match event {
            Event::Start(start) => {
                let name = start.local_name();
                let tag = name.as_ref();
                match tag {
                    "p" => {
                        in_paragraph = true;
                        paragraph_runs.clear();
                        paragraph_style = None;
                    }
                    "pPr" => in_paragraph_props = true,
                    "pStyle" if in_paragraph_props => {
                        for attr in start.attributes().flatten() {
                            if let Some(value) = attribute_value(&attr) {
                                paragraph_style = Some(value);
                            }
                        }
                    }
                    "r" => {
                        in_run = true;
                        current_run = DocxRun::default();
                    }
                    "rPr" => in_run_props = true,
                    "b" | "i" | "sz" if in_run_props => {
                        let mut value = None;
                        for attr in start.attributes().flatten() {
                            if let Some(found) = attribute_value(&attr) {
                                value = Some(found);
                            }
                        }
                        handle_property(&mut current_run, tag, value);
                    }
                    "t" => in_text = in_run,
                    "tab" if in_run => current_run.text.push('\t'),
                    "br" | "cr" if in_run => current_run.text.push('\n'),
                    "tc" => {
                        cell_depth += 1;
                    }
                    _ => {}
                }
            }
            Event::Empty(empty) => {
                let name = empty.local_name();
                let tag = name.as_ref();
                match tag {
                    "b" | "i" | "sz" if in_run_props => {
                        let mut value = None;
                        for attr in empty.attributes().flatten() {
                            if let Some(found) = attribute_value(&attr) {
                                value = Some(found);
                            }
                        }
                        handle_property(&mut current_run, tag, value);
                    }
                    "tab" if in_run => current_run.text.push('\t'),
                    "br" | "cr" if in_run => current_run.text.push('\n'),
                    _ => {}
                }
            }
            Event::End(end) => {
                let name = end.local_name();
                let tag = name.as_ref();
                match tag {
                    "t" => in_text = false,
                    "r" => {
                        in_run = false;
                        if !current_run.text.is_empty() && in_paragraph {
                            paragraph_runs.push(std::mem::take(&mut current_run));
                        } else {
                            current_run = DocxRun::default();
                        }
                    }
                    "rPr" => in_run_props = false,
                    "pPr" => in_paragraph_props = false,
                    "p" => {
                        in_paragraph = false;
                        finish_paragraph(
                            &mut paragraph_runs,
                            &mut paragraph_style,
                            cell_depth,
                            &mut cell_paragraphs,
                            &mut paragraphs,
                        );
                    }
                    "tc" => {
                        cell_depth = cell_depth.saturating_sub(1);
                        if cell_depth == 0 {
                            let cell_text = cell_paragraphs
                                .drain(..)
                                .map(|paragraph| paragraph.plain_text())
                                .collect::<Vec<_>>()
                                .join(" ");
                            row_cells.push(cell_text);
                        }
                    }
                    "tr" => {
                        if cell_depth == 0 && !row_cells.is_empty() {
                            let text = row_cells.join("\t");
                            row_cells.clear();
                            if !text.trim().is_empty() {
                                paragraphs.push(DocxParagraph::plain(text));
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(text) => {
                if in_run && in_text {
                    current_run
                        .text
                        .push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(reference) => {
                if in_run && in_text {
                    let name: &str = &reference;
                    let decoded = match name {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => {
                            let code = name.strip_prefix('#').and_then(|value| {
                                if let Some(hex) =
                                    value.strip_prefix('x').or_else(|| value.strip_prefix('X'))
                                {
                                    u32::from_str_radix(hex, 16).ok()
                                } else {
                                    value.parse::<u32>().ok()
                                }
                            });
                            code.and_then(char::from_u32)
                        }
                    };
                    if let Some(ch) = decoded {
                        current_run.text.push(ch);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(paragraphs)
}

// ---------------------------------------------------------------------------
// DOCX editable con bloques (estilos, listas, tablas, imágenes y saltos)
// ---------------------------------------------------------------------------

const EMU_PER_POINT: f32 = 12_700.0;
const TWIPS_PER_POINT: f32 = 20.0;
/// Margen de página de 2 cm en twips.
const PAGE_MARGIN_TWIPS: i64 = 1134;

const ROOT_NAMESPACES: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"";

const STYLES_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/></w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"120\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"120\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"22\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"360\" w:after=\"120\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:color w:val=\"1F3864\"/><w:sz w:val=\"36\"/><w:szCs w:val=\"36\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"300\" w:after=\"100\"/><w:outlineLvl w:val=\"1\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:color w:val=\"2F5496\"/><w:sz w:val=\"30\"/><w:szCs w:val=\"30\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Heading3\"><w:name w:val=\"heading 3\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"80\"/><w:outlineLvl w:val=\"2\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:color w:val=\"1F3864\"/><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"ListBullet\"><w:name w:val=\"List Bullet\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"60\"/><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"ListNumber\"><w:name w:val=\"List Number\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:after=\"60\"/><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:style>\
<w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:uiPriority w:val=\"99\"/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:top w:w=\"0\" w:type=\"dxa\"/><w:left w:w=\"108\" w:type=\"dxa\"/><w:bottom w:w=\"0\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
<w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:basedOn w:val=\"TableNormal\"/><w:uiPriority w:val=\"39\"/><w:tblPr><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/></w:tblBorders></w:tblPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/></w:rPr></w:style>\
</w:styles>";

struct MediaFile {
    name: String,
    bytes: Vec<u8>,
}

struct DocxWriter {
    next_rel: usize,
    rels: Vec<String>,
    hyperlinks: HashMap<String, String>,
    media: Vec<MediaFile>,
    next_doc_pr: usize,
    usable_pt: f32,
    max_image_height_pt: f32,
}

impl DocxWriter {
    fn new(usable_pt: f32, max_image_height_pt: f32) -> Self {
        let mut writer = Self {
            next_rel: 3,
            rels: Vec::new(),
            hyperlinks: HashMap::new(),
            media: Vec::new(),
            next_doc_pr: 1,
            usable_pt,
            max_image_height_pt,
        };
        writer.rels.push(
            "<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>".to_string(),
        );
        writer.rels.push(
            "<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering\" Target=\"numbering.xml\"/>".to_string(),
        );
        writer
    }

    fn add_hyperlink(&mut self, url: &str) -> String {
        if let Some(id) = self.hyperlinks.get(url) {
            return id.clone();
        }
        let id = format!("rId{}", self.next_rel);
        self.next_rel += 1;
        self.rels.push(format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            xml_escape(url)
        ));
        self.hyperlinks.insert(url.to_string(), id.clone());
        id
    }

    fn add_image(&mut self, bytes: &[u8], ext: &str) -> String {
        let number = self.media.len() + 1;
        let name = format!("image{number}.{ext}");
        self.media.push(MediaFile {
            name: name.clone(),
            bytes: bytes.to_vec(),
        });
        let id = format!("rId{}", self.next_rel);
        self.next_rel += 1;
        self.rels.push(format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/{name}\"/>"
        ));
        id
    }
}

fn run_elements(run: &Run) -> String {
    let mut props = String::new();
    if run.bold {
        props.push_str("<w:b/><w:bCs/>");
    }
    if run.italic {
        props.push_str("<w:i/><w:iCs/>");
    }
    if run.url.is_some() {
        props.push_str("<w:color w:val=\"0563C1\"/><w:u w:val=\"single\"/>");
    }
    let props = if props.is_empty() {
        String::new()
    } else {
        format!("<w:rPr>{props}</w:rPr>")
    };
    let mut content = String::new();
    for (index, line) in run.text.split('\n').enumerate() {
        if index > 0 {
            content.push_str("<w:br/>");
        }
        if !line.is_empty() {
            content.push_str(&format!(
                "<w:t xml:space=\"preserve\">{}</w:t>",
                xml_escape(line)
            ));
        }
    }
    format!("<w:r>{props}{content}</w:r>")
}

fn runs_xml(writer: &mut DocxWriter, runs: &[Run]) -> String {
    let mut out = String::new();
    let mut index = 0usize;
    while index < runs.len() {
        let run = &runs[index];
        if let Some(url) = run.url.clone() {
            let mut inner = String::new();
            let mut end = index;
            while end < runs.len() && runs[end].url.as_deref() == Some(url.as_str()) {
                inner.push_str(&run_elements(&runs[end]));
                end += 1;
            }
            let rel = writer.add_hyperlink(&url);
            out.push_str(&format!(
                "<w:hyperlink r:id=\"{rel}\" w:history=\"1\">{inner}</w:hyperlink>"
            ));
            index = end;
        } else {
            out.push_str(&run_elements(run));
            index += 1;
        }
    }
    out
}

fn paragraph_xml(
    style: Option<&str>,
    list: Option<(u8, usize)>,
    writer: &mut DocxWriter,
    runs: &[Run],
) -> String {
    let mut props = String::new();
    if let Some(style) = style {
        props.push_str(&format!("<w:pStyle w:val=\"{style}\"/>"));
    }
    if let Some((indent, num_id)) = list {
        props.push_str(&format!(
            "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{num_id}\"/></w:numPr>",
            indent.min(4)
        ));
    }
    let props = if props.is_empty() {
        String::new()
    } else {
        format!("<w:pPr>{props}</w:pPr>")
    };
    format!("<w:p>{props}{}</w:p>", runs_xml(writer, runs))
}

const TABLE_BORDERS: &str = "<w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:left w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:right w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/><w:insideV w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"808080\"/></w:tblBorders>";

fn table_xml(writer: &mut DocxWriter, rows: &[Vec<Vec<Run>>], usable_twips: i64) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return String::new();
    }
    let column_twips = (usable_twips / columns as i64).max(360);
    let mut xml = format!(
        "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"{}\" w:type=\"dxa\"/>{TABLE_BORDERS}<w:tblLook w:val=\"04A0\" w:firstRow=\"1\" w:lastRow=\"0\" w:firstColumn=\"1\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr>",
        column_twips * columns as i64
    );
    xml.push_str("<w:tblGrid>");
    for _ in 0..columns {
        xml.push_str(&format!("<w:gridCol w:w=\"{column_twips}\"/>"));
    }
    xml.push_str("</w:tblGrid>");
    for row in rows {
        xml.push_str("<w:tr>");
        for column in 0..columns {
            let runs = row.get(column).map(Vec::as_slice).unwrap_or(&[]);
            xml.push_str(&format!(
                "<w:tc><w:tcPr><w:tcW w:w=\"{column_twips}\" w:type=\"dxa\"/></w:tcPr>"
            ));
            let content = runs_xml(writer, runs);
            if content.is_empty() {
                xml.push_str("<w:p/>");
            } else {
                xml.push_str(&format!("<w:p>{content}</w:p>"));
            }
            xml.push_str("</w:tc>");
        }
        xml.push_str("</w:tr>");
    }
    xml.push_str("</w:tbl>");
    xml
}

fn image_xml(writer: &mut DocxWriter, bytes: &[u8], ext: &str, width: u32, height: u32) -> String {
    let rel = writer.add_image(bytes, ext);
    let doc_pr = writer.next_doc_pr;
    writer.next_doc_pr += 1;
    // Tamaño natural a 96 ppp y ajuste al área útil de la página.
    let natural_width = (width.max(1) as f32) * 0.75;
    let natural_height = (height.max(1) as f32) * 0.75;
    let mut scale = 1.0f32;
    if natural_width > writer.usable_pt {
        scale = scale.min(writer.usable_pt / natural_width);
    }
    if natural_height > writer.max_image_height_pt {
        scale = scale.min(writer.max_image_height_pt / natural_height);
    }
    let cx = ((natural_width * scale) * EMU_PER_POINT).round().max(1.0) as i64;
    let cy = ((natural_height * scale) * EMU_PER_POINT).round().max(1.0) as i64;
    format!(
        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/><wp:docPr id=\"{doc_pr}\" name=\"Imagen {doc_pr}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{doc_pr}\" name=\"image{doc_pr}.{ext}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{rel}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
    )
}

fn numbering_xml(extra_decimal_nums: &[usize]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
    );
    let bullets = ["•", "○", "▪"];
    xml.push_str(
        "<w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>",
    );
    for level in 0..9 {
        let left = 720 + 360 * level;
        xml.push_str(&format!(
            "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{left}\" w:hanging=\"360\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Arial\" w:hAnsi=\"Arial\" w:hint=\"default\"/></w:rPr></w:lvl>",
            bullets[level % bullets.len()]
        ));
    }
    xml.push_str("</w:abstractNum>");
    xml.push_str(
        "<w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>",
    );
    for level in 0..9 {
        let left = 720 + 360 * level;
        xml.push_str(&format!(
            "<w:lvl w:ilvl=\"{level}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%{}.\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{left}\" w:hanging=\"360\"/></w:pPr></w:lvl>",
            level + 1
        ));
    }
    xml.push_str("</w:abstractNum>");
    xml.push_str(
        "<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num><w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num>",
    );
    for num_id in extra_decimal_nums {
        xml.push_str(&format!(
            "<w:num w:numId=\"{num_id}\"><w:abstractNumId w:val=\"1\"/></w:num>"
        ));
    }
    xml.push_str("</w:numbering>");
    xml
}

/// Genera un DOCX editable a partir de bloques: estilos Normal/Heading1-3, listas con
/// numeración, tablas con bordes, imágenes incrustadas, hipervínculos y saltos de página.
pub(crate) fn write_docx_blocks(
    path: &std::path::Path,
    blocks: &[Block],
    page_size: (f32, f32),
) -> Result<(), ToolError> {
    let (width_pt, height_pt) = page_size;
    let (width_pt, height_pt) =
        if width_pt > 1.0 && height_pt > 1.0 && width_pt < 20_000.0 && height_pt < 20_000.0 {
            (width_pt, height_pt)
        } else {
            (595.28, 841.89)
        };
    let landscape = width_pt > height_pt;
    let width_twips = (width_pt * TWIPS_PER_POINT).round() as i64;
    let height_twips = (height_pt * TWIPS_PER_POINT).round() as i64;
    let usable_twips = (width_twips - 2 * PAGE_MARGIN_TWIPS).max(1440);
    let usable_pt = usable_twips as f32 / TWIPS_PER_POINT;
    let max_image_height_pt =
        ((height_twips - 2 * PAGE_MARGIN_TWIPS) as f32 / TWIPS_PER_POINT).max(72.0);
    let mut writer = DocxWriter::new(usable_pt, max_image_height_pt);
    let mut body = String::new();
    let mut next_num_id = 3usize;
    let mut extra_decimal_nums: Vec<usize> = Vec::new();
    let mut ordered_num: Option<usize> = None;
    let mut previous_was_ordered = false;
    for block in blocks {
        let is_ordered_item = matches!(block, Block::ListItem { ordered: true, .. });
        if is_ordered_item && !previous_was_ordered {
            let num_id = next_num_id;
            next_num_id += 1;
            extra_decimal_nums.push(num_id);
            ordered_num = Some(num_id);
        } else if !is_ordered_item {
            ordered_num = None;
        }
        match block {
            Block::Heading { level, runs } => {
                let level = (*level).clamp(1, 3);
                body.push_str(&paragraph_xml(
                    Some(&format!("Heading{level}")),
                    None,
                    &mut writer,
                    runs,
                ));
            }
            Block::Paragraph { runs } => {
                body.push_str(&paragraph_xml(Some("Normal"), None, &mut writer, runs));
            }
            Block::ListItem {
                ordered,
                indent,
                runs,
            } => {
                let num_id = if *ordered {
                    ordered_num.unwrap_or(2)
                } else {
                    1
                };
                let style = if *ordered { "ListNumber" } else { "ListBullet" };
                body.push_str(&paragraph_xml(
                    Some(style),
                    Some((*indent, num_id)),
                    &mut writer,
                    runs,
                ));
            }
            Block::Table { rows } => {
                let table = table_xml(&mut writer, rows, usable_twips);
                if !table.is_empty() {
                    body.push_str(&table);
                    // Word necesita un párrafo tras la tabla.
                    body.push_str("<w:p/>");
                }
            }
            Block::Image {
                bytes,
                ext,
                width,
                height,
            } => {
                body.push_str(&image_xml(&mut writer, bytes, ext, *width, *height));
            }
            Block::PageBreak => {
                body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
            }
        }
        previous_was_ordered = is_ordered_item;
    }
    let orientation = if landscape {
        " w:orient=\"landscape\""
    } else {
        ""
    };
    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document {ROOT_NAMESPACES}><w:body>{body}\
<w:sectPr><w:pgSz w:w=\"{width_twips}\" w:h=\"{height_twips}\"{orientation}/>\
<w:pgMar w:top=\"{PAGE_MARGIN_TWIPS}\" w:right=\"{PAGE_MARGIN_TWIPS}\" w:bottom=\"{PAGE_MARGIN_TWIPS}\" w:left=\"{PAGE_MARGIN_TWIPS}\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\
</w:sectPr></w:body></w:document>"
    );
    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/>\
<Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>\
<Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
<Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>\
</Types>";
    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
    let document_rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
        writer.rels.join("")
    );
    let numbering = numbering_xml(&extra_decimal_nums);
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let text_options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let media_options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let add_text = |archive: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, content: &str| {
        archive
            .start_file(name, text_options)
            .map_err(|error| ToolError::failed(format!("no se pudo crear el DOCX: {error}")))?;
        archive
            .write_all(content.as_bytes())
            .map_err(|error| ToolError::failed(format!("no se pudo crear el DOCX: {error}")))?;
        Ok::<(), ToolError>(())
    };
    add_text(&mut archive, "[Content_Types].xml", content_types)?;
    add_text(&mut archive, "_rels/.rels", root_rels)?;
    add_text(&mut archive, "word/document.xml", &document_xml)?;
    add_text(&mut archive, "word/styles.xml", STYLES_XML)?;
    add_text(&mut archive, "word/numbering.xml", &numbering)?;
    add_text(&mut archive, "word/_rels/document.xml.rels", &document_rels)?;
    for media in &writer.media {
        archive
            .start_file(format!("word/media/{}", media.name), media_options)
            .map_err(|error| ToolError::failed(format!("no se pudo crear el DOCX: {error}")))?;
        archive
            .write_all(&media.bytes)
            .map_err(|error| ToolError::failed(format!("no se pudo crear el DOCX: {error}")))?;
    }
    let cursor = archive
        .finish()
        .map_err(|error| ToolError::failed(format!("no se pudo cerrar el DOCX: {error}")))?;
    super::write_bytes(path, &cursor.into_inner())
}

// ---------------------------------------------------------------------------
// Limpieza de metadatos DOCX
// ---------------------------------------------------------------------------

const EMPTY_CORE_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"/>";
const EMPTY_APP_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"/>";
const EMPTY_CUSTOM_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/custom-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"/>";

fn read_zip_text(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    Some(text)
}

/// Pares (nombre local en minúsculas, texto) de las hojas XML con contenido.
fn xml_leaf_texts(xml: &str) -> Vec<(String, String)> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<(String, String)> = Vec::new();
    let mut out: Vec<(String, String)> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                let name = start.local_name();
                let name = name.as_ref().to_ascii_lowercase();
                stack.push((name, String::new()));
            }
            Ok(Event::Text(text)) => {
                if let Some((_, buffer)) = stack.last_mut() {
                    buffer.push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Ok(Event::GeneralRef(reference)) => {
                if let Some((_, buffer)) = stack.last_mut() {
                    let name: &str = &reference;
                    let decoded = match name {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => name
                            .strip_prefix('#')
                            .and_then(|value| {
                                if let Some(hex) =
                                    value.strip_prefix('x').or_else(|| value.strip_prefix('X'))
                                {
                                    u32::from_str_radix(hex, 16).ok()
                                } else {
                                    value.parse::<u32>().ok()
                                }
                            })
                            .and_then(char::from_u32),
                    };
                    if let Some(ch) = decoded {
                        buffer.push(ch);
                    }
                }
            }
            Ok(Event::End(_)) => {
                if let Some((name, text)) = stack.pop() {
                    let trimmed = text.trim().to_string();
                    if !trimmed.is_empty() {
                        out.push((name, trimmed.clone()));
                    }
                    if let Some((_, parent)) = stack.last_mut() {
                        parent.push_str(&text);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Campos presentes en `docProps/*`, en orden canónico.
fn docx_metadata_fields(
    core: Option<&str>,
    app: Option<&str>,
    custom: Option<&str>,
) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    let add = |field: &'static str, found: &mut Vec<&'static str>| {
        if !found.contains(&field) {
            found.push(field);
        }
    };
    if let Some(xml) = core {
        for (name, _) in xml_leaf_texts(xml) {
            let field = match name.as_str() {
                "title" => Some("title"),
                "creator" => Some("author"),
                "lastmodifiedby" => Some("last_modified_by"),
                "subject" => Some("subject"),
                "keywords" => Some("keywords"),
                "description" => Some("description"),
                "category" => Some("category"),
                "created" => Some("created"),
                "modified" => Some("modified"),
                "lastprinted" => Some("last_printed"),
                _ => None,
            };
            if let Some(field) = field {
                add(field, &mut found);
            }
        }
    }
    if let Some(xml) = app {
        for (name, _) in xml_leaf_texts(xml) {
            let field = match name.as_str() {
                "application" => Some("application"),
                "company" => Some("company"),
                "manager" => Some("manager"),
                _ => None,
            };
            if let Some(field) = field {
                add(field, &mut found);
            }
        }
    }
    if let Some(xml) = custom
        && !xml_leaf_texts(xml).is_empty()
    {
        add("custom", &mut found);
    }
    let order = [
        "title",
        "author",
        "last_modified_by",
        "subject",
        "keywords",
        "description",
        "category",
        "created",
        "modified",
        "last_printed",
        "application",
        "company",
        "manager",
        "custom",
    ];
    let mut ordered = Vec::new();
    for field in order {
        if found.contains(&field) {
            ordered.push(field);
        }
    }
    ordered
}

/// Reescribe el DOCX vaciando `docProps/core.xml`, `app.xml` y `custom.xml` (si existe);
/// el resto de entradas se copian sin recomprimir. Devuelve los campos que había.
pub(crate) fn strip_docx_metadata(bytes: &[u8]) -> Result<(Vec<u8>, Vec<&'static str>), ToolError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| ToolError::invalid(format!("el archivo no es un DOCX válido: {error}")))?;
    let core = read_zip_text(&mut archive, "docProps/core.xml");
    let app = read_zip_text(&mut archive, "docProps/app.xml");
    let custom = read_zip_text(&mut archive, "docProps/custom.xml");
    if archive.by_name("word/document.xml").is_err() {
        return Err(ToolError::invalid(
            "el archivo no es un DOCX válido: falta 'word/document.xml'",
        ));
    }
    let fields = docx_metadata_fields(core.as_deref(), app.as_deref(), custom.as_deref());
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for index in 0..archive.len() {
        let file = archive
            .by_index_raw(index)
            .map_err(|error| ToolError::invalid(format!("no se pudo leer el DOCX: {error}")))?;
        let name = file
            .name()
            .map_err(|error| ToolError::invalid(format!("no se pudo leer el DOCX: {error}")))?
            .into_owned();
        let replacement = match name.as_str() {
            "docProps/core.xml" => Some(EMPTY_CORE_XML),
            "docProps/app.xml" => Some(EMPTY_APP_XML),
            "docProps/custom.xml" => Some(EMPTY_CUSTOM_XML),
            _ => None,
        };
        match replacement {
            Some(xml) => {
                writer.start_file(&name, options).map_err(|error| {
                    ToolError::failed(format!("no se pudo crear el DOCX: {error}"))
                })?;
                writer.write_all(xml.as_bytes()).map_err(|error| {
                    ToolError::failed(format!("no se pudo crear el DOCX: {error}"))
                })?;
            }
            None => {
                writer.raw_copy_file(file).map_err(|error| {
                    ToolError::failed(format!("no se pudo copiar '{name}' al DOCX: {error}"))
                })?;
            }
        }
    }
    let cursor = writer
        .finish()
        .map_err(|error| ToolError::failed(format!("no se pudo cerrar el DOCX: {error}")))?;
    Ok((cursor.into_inner(), fields))
}
