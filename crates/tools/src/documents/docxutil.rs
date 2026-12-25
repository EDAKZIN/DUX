//! Utilidades DOCX: lectura de `word/document.xml` y generación mínima de DOCX.

use std::io::{Cursor, Read, Write};

use dux_contracts::tool::ToolError;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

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
