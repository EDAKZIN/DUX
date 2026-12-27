//! Herramientas para desarrolladores: JSON/YAML/CSV/XML, Base64, UUID, hashes, color, QR y código de barras.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::OnceLock;

use barcoders::sym::code128::Code128;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use csv::{ReaderBuilder, Terminator, WriterBuilder};
use dux_contracts::result::{
    CodeView, ColorView, KeyValueGroup, KeyValueRow, KeyValuesView, ResultView, TableView,
};
use dux_contracts::tool::{
    Category, Choice, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput,
    ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use qrcode::QrCode;
use qrcode::render::svg;
use quick_xml::events::{BytesEnd, BytesText, Event};
use quick_xml::{Reader, Writer};
use serde::Serialize;
use serde_json::Value;
use sha1::{Digest as _, Sha1};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

const CATEGORIES: &[Category] = &[Category::Dev];

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(JsonFormat),
        Box::new(JsonToYaml),
        Box::new(YamlToJson),
        Box::new(JsonToCsv),
        Box::new(CsvToJson),
        Box::new(XmlFormat),
        Box::new(Base64Encode),
        Box::new(Base64Decode),
        Box::new(UuidGenerate),
        Box::new(Sha1Tool),
        Box::new(Sha256Tool),
        Box::new(ColorConvert),
        Box::new(QrGenerate),
        Box::new(BarcodeGenerate),
    ]
}

fn required_non_empty<'a>(
    input: &'a ToolInput,
    key: &str,
    message: &str,
) -> Result<&'a str, ToolError> {
    if input.text(key).trim().is_empty() {
        return Err(ToolError::invalid(message));
    }
    Ok(input.text(key))
}

// ---------------------------------------------------------------------------
// JSON / YAML / CSV
// ---------------------------------------------------------------------------

/// Vista de código de solo lectura con el mismo texto que el resultado y cabecera opcional.
fn code_view(title: Option<String>, source: &str) -> ResultView {
    ResultView::Code(CodeView {
        title,
        source: source.to_string(),
    })
}

fn parse_json(raw: &str) -> Result<Value, ToolError> {
    serde_json::from_str(raw)
        .map_err(|error| ToolError::invalid(format!("JSON no válido: {error}")))
}

/// Serializa un JSON con la indentación indicada; 0 produce la forma compacta.
fn format_json(value: &Value, indent: usize) -> Result<String, ToolError> {
    if indent == 0 {
        return Ok(value.to_string());
    }
    let spaces = " ".repeat(indent);
    let formatter = serde_json::ser::PrettyFormatter::with_indent(spaces.as_bytes());
    let mut buffer = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut buffer, formatter);
    value
        .serialize(&mut serializer)
        .map_err(|error| ToolError::failed(format!("no se pudo formatear el JSON: {error}")))?;
    String::from_utf8(buffer).map_err(|error| ToolError::failed(error.to_string()))
}

struct JsonFormat;

impl Tool for JsonFormat {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.json.format",
            name_key: "tools.dev.json.format.title",
            description_key: "tools.dev.json.format.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "json",
                        FieldKind::Multiline,
                        "tools.dev.json.format.field.json",
                    )
                    .required()
                    .placeholder("tools.dev.json.format.field.json.placeholder"),
                    ToolField::new(
                        "indent",
                        FieldKind::Integer,
                        "tools.dev.json.format.field.indent",
                    )
                    .default_value("2")
                    .hint("tools.dev.json.format.field.indent.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "json", "el JSON está vacío")?;
        let indent = if input.text("indent").trim().is_empty() {
            2
        } else {
            input.integer("indent")?
        };
        if !(0..=8).contains(&indent) {
            return Err(ToolError::invalid("la indentación debe estar entre 0 y 8"));
        }
        let value = parse_json(raw)?;
        let formatted = format_json(&value, indent as usize)?;
        let title = Some(t("tools.dev.json.format.field.json"));
        Ok(ToolOutput::text(&formatted).with_view(code_view(title, &formatted)))
    }
}

struct JsonToYaml;

impl Tool for JsonToYaml {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.json.to_yaml",
            name_key: "tools.dev.json.to_yaml.title",
            description_key: "tools.dev.json.to_yaml.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "json",
                        FieldKind::Multiline,
                        "tools.dev.json.to_yaml.field.json",
                    )
                    .required()
                    .placeholder("tools.dev.json.to_yaml.field.json.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "json", "el JSON está vacío")?;
        let value = parse_json(raw)?;
        let mut options = serde_saphyr::SerializerOptions::default();
        // Estilo YAML 1.2 sin directiva, como la salida que daba `serde_yaml` (no cita `n`, `yes`, etc.).
        options.yaml_12 = true;
        options.no_lang_directive = true;
        let yaml = serde_saphyr::to_string_with_options(&value, options)
            .map_err(|error| ToolError::failed(format!("no se pudo convertir a YAML: {error}")))?;
        let yaml = yaml.trim_end();
        let title = Some(t("tools.dev.yaml.to_json.field.yaml"));
        Ok(ToolOutput::text(yaml).with_view(code_view(title, yaml)))
    }
}

struct YamlToJson;

impl Tool for YamlToJson {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.yaml.to_json",
            name_key: "tools.dev.yaml.to_json.title",
            description_key: "tools.dev.yaml.to_json.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "yaml",
                        FieldKind::Multiline,
                        "tools.dev.yaml.to_json.field.yaml",
                    )
                    .required()
                    .placeholder("tools.dev.yaml.to_json.field.yaml.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "yaml", "el YAML está vacío")?;
        let value: Value = serde_saphyr::from_str(raw)
            .map_err(|error| ToolError::invalid(format!("YAML no válido: {error}")))?;
        let json = serde_json::to_string_pretty(&value)
            .map_err(|error| ToolError::failed(format!("no se pudo convertir a JSON: {error}")))?;
        let title = Some(t("tools.dev.json.format.field.json"));
        Ok(ToolOutput::text(&json).with_view(code_view(title, &json)))
    }
}

/// Valida las comillas según RFC 4180: el crate `csv` tolera comillas sin cerrar al final.
fn validate_csv_quotes(input: &str) -> Result<(), ToolError> {
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;
    let mut field_start = true;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                } else {
                    in_quotes = false;
                }
            }
            continue;
        }
        match ch {
            '"' if field_start => {
                in_quotes = true;
                field_start = false;
            }
            '"' => return Err(ToolError::invalid("hay comillas mal colocadas en el CSV")),
            ',' | '\r' | '\n' => field_start = true,
            _ => field_start = false,
        }
    }
    if in_quotes {
        return Err(ToolError::invalid("hay comillas sin cerrar en el CSV"));
    }
    Ok(())
}

/// Parsea CSV con el crate `csv` (RFC 4180): comillas dobles, comas y saltos de línea entre comillas.
fn parse_csv(input: &str) -> Result<Vec<Vec<String>>, ToolError> {
    validate_csv_quotes(input)?;
    let mut reader = ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(input.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let record =
            record.map_err(|error| ToolError::invalid(format!("CSV no válido: {error}")))?;
        // Las líneas vacías no cuentan como fila, igual que con el parser anterior.
        if record.len() <= 1 && record.get(0).is_none_or(str::is_empty) {
            continue;
        }
        rows.push(record.iter().map(str::to_string).collect());
    }
    Ok(rows)
}

struct JsonToCsv;

impl Tool for JsonToCsv {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.json.to_csv",
            name_key: "tools.dev.json.to_csv.title",
            description_key: "tools.dev.json.to_csv.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "json",
                        FieldKind::Multiline,
                        "tools.dev.json.to_csv.field.json",
                    )
                    .required()
                    .placeholder("tools.dev.json.to_csv.field.json.placeholder")
                    .hint("tools.dev.json.to_csv.hint.json"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "json", "el JSON está vacío")?;
        let value = parse_json(raw)?;
        let rows = value
            .as_array()
            .ok_or_else(|| ToolError::invalid("el JSON debe ser un array de objetos"))?;
        if rows.is_empty() {
            return Err(ToolError::invalid("el array no contiene objetos"));
        }
        let mut headers = BTreeSet::new();
        for (index, row) in rows.iter().enumerate() {
            let object = row.as_object().ok_or_else(|| {
                ToolError::invalid(format!("el elemento {} no es un objeto", index + 1))
            })?;
            for (key, field) in object {
                if matches!(field, Value::Array(_) | Value::Object(_)) {
                    return Err(ToolError::invalid(format!(
                        "el valor de '{key}' en el elemento {} no es plano",
                        index + 1
                    )));
                }
                headers.insert(key.clone());
            }
        }
        if headers.is_empty() {
            return Err(ToolError::invalid("los objetos no tienen claves"));
        }
        let headers: Vec<String> = headers.into_iter().collect();
        let mut writer = WriterBuilder::new()
            .terminator(Terminator::Any(b'\n'))
            .from_writer(Vec::new());
        let csv_error =
            |error: csv::Error| ToolError::failed(format!("no se pudo generar el CSV: {error}"));
        writer.write_record(headers.iter()).map_err(csv_error)?;
        let mut table_rows = Vec::with_capacity(rows.len());
        for row in rows {
            let object = row.as_object().expect("ya validado como objeto");
            let cells: Vec<String> = headers
                .iter()
                .map(|header| match object.get(header) {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.to_string(),
                })
                .collect();
            writer.write_record(cells.iter()).map_err(csv_error)?;
            table_rows.push(cells);
        }
        let mut bytes = writer
            .into_inner()
            .map_err(|error| ToolError::failed(format!("no se pudo generar el CSV: {error}")))?;
        // Se quita el terminador final para mantener la salida sin salto de línea al cierre.
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        let csv = String::from_utf8(bytes)
            .map_err(|error| ToolError::failed(format!("no se pudo generar el CSV: {error}")))?;
        let view = ResultView::Table(TableView {
            columns: headers,
            rows: table_rows,
            mono_columns: Vec::new(),
        });
        Ok(ToolOutput::text(&csv).with_view(view))
    }
}

struct CsvToJson;

impl Tool for CsvToJson {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.csv.to_json",
            name_key: "tools.dev.csv.to_json.title",
            description_key: "tools.dev.csv.to_json.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "csv",
                        FieldKind::Multiline,
                        "tools.dev.csv.to_json.field.csv",
                    )
                    .required()
                    .placeholder("tools.dev.csv.to_json.field.csv.placeholder")
                    .hint("tools.dev.csv.to_json.hint.csv"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "csv", "el CSV está vacío")?;
        let rows = parse_csv(raw)?;
        let Some((headers, data)) = rows.split_first() else {
            return Err(ToolError::invalid("el CSV está vacío"));
        };
        if headers.iter().any(|header| header.trim().is_empty()) {
            return Err(ToolError::invalid(
                "la cabecera del CSV tiene columnas vacías",
            ));
        }
        let mut seen = BTreeSet::new();
        for header in headers {
            if !seen.insert(header.as_str()) {
                return Err(ToolError::invalid(format!(
                    "columna duplicada en la cabecera: {header}"
                )));
            }
        }
        let mut items = Vec::with_capacity(data.len());
        let mut table_rows = Vec::with_capacity(data.len());
        for (index, row) in data.iter().enumerate() {
            if row.len() > headers.len() {
                return Err(ToolError::invalid(format!(
                    "la fila {} tiene más columnas que la cabecera",
                    index + 2
                )));
            }
            let mut object = serde_json::Map::new();
            let mut cells = Vec::with_capacity(headers.len());
            for (column, header) in headers.iter().enumerate() {
                let value = row.get(column).cloned().unwrap_or_default();
                object.insert(header.clone(), Value::String(value.clone()));
                cells.push(value);
            }
            items.push(Value::Object(object));
            table_rows.push(cells);
        }
        let json = serde_json::to_string_pretty(&Value::Array(items))
            .map_err(|error| ToolError::failed(format!("no se pudo generar el JSON: {error}")))?;
        let view = ResultView::Table(TableView {
            columns: headers.clone(),
            rows: table_rows,
            mono_columns: Vec::new(),
        });
        Ok(ToolOutput::text(&json).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// XML
// ---------------------------------------------------------------------------

/// Marco de un elemento abierto durante el formateo XML.
struct XmlFrame {
    name: String,
    has_content: bool,
    ends_with_cdata: bool,
}

fn xml_name(name: &str) -> String {
    name.to_string()
}

/// Vuelca el texto pendiente de un elemento con la indentación de 2 espacios del formato.
fn flush_xml_text(
    writer: &mut Writer<Vec<u8>>,
    pending: &mut String,
    inline: bool,
    stack_len: usize,
    sibling: bool,
) -> Result<(), String> {
    let trimmed = pending.trim();
    if trimmed.is_empty() {
        pending.clear();
        return Ok(());
    }
    let parent_pad = "  ".repeat(stack_len.saturating_sub(1));
    let child_pad = "  ".repeat(stack_len);
    let multiline = trimmed.contains('\n');
    let mut out = String::new();
    if !inline || multiline || sibling {
        out.push('\n');
        out.push_str(&child_pad);
    }
    if multiline {
        let lines: Vec<&str> = trimmed
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        out.push_str(&lines.join(&format!("\n{child_pad}")));
    } else {
        out.push_str(trimmed);
    }
    if multiline || sibling || !inline {
        out.push('\n');
        out.push_str(if sibling { &child_pad } else { &parent_pad });
    }
    writer
        .write_event(Event::Text(BytesText::from_escaped(&out)))
        .map_err(|error| error.to_string())?;
    pending.clear();
    Ok(())
}

/// Valida y formatea XML con `quick_xml::Reader` + `Writer` (indentación de 2 espacios).
fn format_xml_events(input: &str) -> Result<String, String> {
    let mut reader = Reader::from_str(input);
    let mut writer = Writer::new_with_indent(Vec::new(), ' ', 2);
    let mut stack: Vec<XmlFrame> = Vec::new();
    let mut root_elements = 0usize;
    let mut pending = String::new();
    let mut pending_inline = false;

    loop {
        let event = reader.read_event().map_err(|error| error.to_string())?;
        match event {
            Event::Start(start) => {
                let name = xml_name(start.name().as_ref());
                if stack.is_empty() {
                    root_elements += 1;
                    if root_elements > 1 {
                        return Err("el XML tiene más de un elemento raíz".into());
                    }
                }
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                if let Some(parent) = stack.last_mut() {
                    parent.has_content = true;
                    parent.ends_with_cdata = false;
                }
                writer
                    .write_event(Event::Start(start))
                    .map_err(|error| error.to_string())?;
                stack.push(XmlFrame {
                    name,
                    has_content: false,
                    ends_with_cdata: false,
                });
            }
            Event::Empty(start) => {
                if stack.is_empty() {
                    root_elements += 1;
                    if root_elements > 1 {
                        return Err("el XML tiene más de un elemento raíz".into());
                    }
                }
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                writer
                    .write_event(Event::Empty(start))
                    .map_err(|error| error.to_string())?;
                if let Some(parent) = stack.last_mut() {
                    parent.has_content = true;
                    parent.ends_with_cdata = false;
                }
            }
            Event::End(end) => {
                let name = xml_name(end.name().as_ref());
                let Some(frame) = stack.last() else {
                    return Err(format!("etiqueta de cierre </{name}> sin apertura"));
                };
                if frame.name != name {
                    return Err(format!(
                        "se esperaba </{}> y se encontró </{name}>",
                        frame.name
                    ));
                }
                let had_text = !pending.trim().is_empty();
                flush_xml_text(
                    &mut writer,
                    &mut pending,
                    pending_inline,
                    stack.len(),
                    false,
                )?;
                let frame = stack.last().expect("elemento comprobado");
                if !frame.has_content && !had_text {
                    // Elemento sin contenido: `<a></a>` en una sola línea.
                    writer
                        .write_event(Event::Text(BytesText::new("")))
                        .map_err(|error| error.to_string())?;
                } else if frame.ends_with_cdata {
                    let pad = "  ".repeat(stack.len().saturating_sub(1));
                    writer
                        .write_event(Event::Text(BytesText::new(&format!("\n{pad}"))))
                        .map_err(|error| error.to_string())?;
                }
                writer
                    .write_event(Event::End(BytesEnd::new(name)))
                    .map_err(|error| error.to_string())?;
                stack.pop();
                if let Some(parent) = stack.last_mut() {
                    parent.has_content = true;
                    parent.ends_with_cdata = false;
                }
            }
            Event::Text(text) => {
                let raw = text.into_inner();
                if stack.is_empty() {
                    if !raw.trim().is_empty() {
                        return Err("hay texto fuera del elemento raíz".into());
                    }
                    continue;
                }
                if pending.is_empty() {
                    pending_inline = !stack.last().expect("pila no vacía").has_content;
                }
                if !raw.trim().is_empty() {
                    stack.last_mut().expect("pila no vacía").ends_with_cdata = false;
                }
                pending.push_str(&raw);
            }
            Event::GeneralRef(reference) => {
                if stack.is_empty() {
                    return Err("hay texto fuera del elemento raíz".into());
                }
                if pending.is_empty() {
                    pending_inline = !stack.last().expect("pila no vacía").has_content;
                }
                stack.last_mut().expect("pila no vacía").ends_with_cdata = false;
                pending.push('&');
                pending.push_str(&reference.into_inner());
                pending.push(';');
            }
            Event::CData(data) => {
                if stack.is_empty() {
                    return Err("hay CDATA fuera del elemento raíz".into());
                }
                let had_text = !pending.trim().is_empty();
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                if !had_text {
                    writer.write_indent().map_err(|error| error.to_string())?;
                }
                writer
                    .write_event(Event::CData(data))
                    .map_err(|error| error.to_string())?;
                let frame = stack.last_mut().expect("pila no vacía");
                frame.has_content = true;
                frame.ends_with_cdata = true;
            }
            Event::Comment(comment) => {
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                writer
                    .write_event(Event::Comment(comment))
                    .map_err(|error| error.to_string())?;
                if let Some(frame) = stack.last_mut() {
                    frame.has_content = true;
                    frame.ends_with_cdata = false;
                }
            }
            Event::Decl(decl) => {
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                writer
                    .write_event(Event::Decl(decl))
                    .map_err(|error| error.to_string())?;
            }
            Event::PI(pi) => {
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                writer
                    .write_event(Event::PI(pi))
                    .map_err(|error| error.to_string())?;
                if let Some(frame) = stack.last_mut() {
                    frame.has_content = true;
                    frame.ends_with_cdata = false;
                }
            }
            Event::DocType(doctype) => {
                flush_xml_text(&mut writer, &mut pending, pending_inline, stack.len(), true)?;
                writer
                    .write_event(Event::DocType(doctype))
                    .map_err(|error| error.to_string())?;
                if let Some(frame) = stack.last_mut() {
                    frame.has_content = true;
                    frame.ends_with_cdata = false;
                }
            }
            Event::Eof => break,
        }
    }
    if let Some(frame) = stack.last() {
        return Err(format!("falta cerrar </{}>", frame.name));
    }
    if root_elements == 0 {
        return Err("no hay ningún elemento raíz".into());
    }
    String::from_utf8(writer.into_inner()).map_err(|error| error.to_string())
}

fn format_xml(input: &str) -> Result<String, ToolError> {
    if input.trim().is_empty() {
        return Err(ToolError::invalid("el XML está vacío"));
    }
    let formatted = format_xml_events(input)
        .map_err(|message| ToolError::invalid(format!("XML no válido: {message}")))?;
    Ok(formatted)
}

struct XmlFormat;

impl Tool for XmlFormat {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.xml.format",
            name_key: "tools.dev.xml.format.title",
            description_key: "tools.dev.xml.format.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "xml",
                        FieldKind::Multiline,
                        "tools.dev.xml.format.field.xml",
                    )
                    .required()
                    .placeholder("tools.dev.xml.format.field.xml.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "xml", "el XML está vacío")?;
        let formatted = format_xml(raw)?;
        let title = Some(t("tools.dev.xml.format.field.xml"));
        Ok(ToolOutput::text(&formatted).with_view(code_view(title, &formatted)))
    }
}

// ---------------------------------------------------------------------------
// Base64 / UUID / hashes
// ---------------------------------------------------------------------------

struct Base64Encode;

impl Tool for Base64Encode {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.base64.encode",
            name_key: "tools.dev.base64.encode.title",
            description_key: "tools.dev.base64.encode.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.dev.base64.encode.field.text",
                    )
                    .required()
                    .placeholder("tools.dev.base64.encode.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = required_non_empty(input, "text", "el texto está vacío")?;
        let encoded = STANDARD.encode(text.as_bytes());
        let title = Some(t("tools.dev.base64.decode.field.text"));
        Ok(ToolOutput::text(&encoded).with_view(code_view(title, &encoded)))
    }
}

struct Base64Decode;

impl Tool for Base64Decode {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.base64.decode",
            name_key: "tools.dev.base64.decode.title",
            description_key: "tools.dev.base64.decode.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.dev.base64.decode.field.text",
                    )
                    .required()
                    .placeholder("tools.dev.base64.decode.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "text", "el texto está vacío")?;
        // Se ignoran espacios y saltos de línea habituales al copiar Base64.
        let compact: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect();
        if compact.is_empty() {
            return Err(ToolError::invalid("el texto está vacío"));
        }
        let bytes = STANDARD
            .decode(compact.as_bytes())
            .map_err(|error| ToolError::invalid(format!("Base64 no válido: {error}")))?;
        let text = String::from_utf8(bytes)
            .map_err(|_| ToolError::invalid("el resultado no es texto UTF-8 válido"))?;
        let title = Some(t("tools.dev.base64.encode.field.text"));
        Ok(ToolOutput::text(&text).with_view(code_view(title, &text)))
    }
}

struct UuidGenerate;

impl Tool for UuidGenerate {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.uuid.generate",
            name_key: "tools.dev.uuid.generate.title",
            description_key: "tools.dev.uuid.generate.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "count",
                        FieldKind::Integer,
                        "tools.dev.uuid.generate.field.count",
                    )
                    .default_value("1")
                    .hint("tools.dev.uuid.generate.hint.count"),
                    ToolField::new(
                        "uppercase",
                        FieldKind::Bool,
                        "tools.dev.uuid.generate.field.uppercase",
                    )
                    .default_value("false")
                    .hint("tools.dev.uuid.generate.hint.uppercase"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let count = if input.text("count").trim().is_empty() {
            1
        } else {
            input.integer("count")?
        };
        if !(1..=100).contains(&count) {
            return Err(ToolError::invalid("la cantidad debe estar entre 1 y 100"));
        }
        let uppercase = input.bool("uppercase");
        let mut lines = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let mut uuid = Uuid::new_v4().hyphenated().to_string();
            if uppercase {
                uuid = uuid.to_uppercase();
            }
            lines.push(uuid);
        }
        let output = lines.join("\n");
        let title = format!("{} · {count}", t("tools.dev.uuid.generate.title"));
        Ok(ToolOutput::text(&output).with_view(code_view(Some(title), &output)))
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Vista de un hash como fila clave/valor con el hexadecimal en monoespaciada.
fn hash_view(algorithm: &str, hash: &str) -> ResultView {
    ResultView::KeyValues(KeyValuesView {
        groups: vec![KeyValueGroup {
            title: String::new(),
            rows: vec![KeyValueRow::new(algorithm, hash).mono()],
        }],
    })
}

struct Sha1Tool;

impl Tool for Sha1Tool {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.sha1",
            name_key: "tools.dev.sha1.title",
            description_key: "tools.dev.sha1.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("text", FieldKind::Multiline, "tools.dev.sha1.field.text")
                        .required()
                        .placeholder("tools.dev.sha1.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = required_non_empty(input, "text", "el texto está vacío")?;
        let digest = Sha1::digest(text.as_bytes());
        let hash = hex_encode(&digest);
        Ok(ToolOutput::text(&hash).with_view(hash_view("SHA-1", &hash)))
    }
}

struct Sha256Tool;

impl Tool for Sha256Tool {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.sha256",
            name_key: "tools.dev.sha256.title",
            description_key: "tools.dev.sha256.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("text", FieldKind::Multiline, "tools.dev.sha256.field.text")
                        .required()
                        .placeholder("tools.dev.sha256.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = required_non_empty(input, "text", "el texto está vacío")?;
        let digest = Sha256::digest(text.as_bytes());
        let hash = hex_encode(&digest);
        Ok(ToolOutput::text(&hash).with_view(hash_view("SHA-256", &hash)))
    }
}

// ---------------------------------------------------------------------------
// Color: HEX / RGB / HSL
// ---------------------------------------------------------------------------

fn parse_color(raw: &str) -> Result<(u8, u8, u8), ToolError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(ToolError::invalid("indica un color"));
    }
    let lower = value.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let normalized = inner.replace(',', " ");
        let parts: Vec<&str> = normalized.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(ToolError::invalid(
                "rgb() necesita 3 componentes entre 0 y 255",
            ));
        }
        let mut channels = [0u8; 3];
        for (index, part) in parts.iter().enumerate() {
            channels[index] = part
                .parse::<u8>()
                .map_err(|_| ToolError::invalid("rgb() necesita 3 componentes entre 0 y 255"))?;
        }
        return Ok((channels[0], channels[1], channels[2]));
    }
    if let Some(inner) = lower
        .strip_prefix("hsl(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let normalized = inner.replace(',', " ");
        let parts: Vec<&str> = normalized.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(ToolError::invalid(
                "hsl() necesita 3 componentes: h, s% y l%",
            ));
        }
        let hue_text = parts[0].strip_suffix("deg").unwrap_or(parts[0]);
        let hue = hue_text
            .parse::<f64>()
            .ok()
            .filter(|hue| (0.0..=360.0).contains(hue))
            .ok_or_else(|| ToolError::invalid("el tono de hsl() debe estar entre 0 y 360"))?;
        let parse_percent = |part: &str, name: &str| -> Result<f64, ToolError> {
            let number = part
                .strip_suffix('%')
                .ok_or_else(|| ToolError::invalid(format!("{name} en hsl() debe llevar %")))?;
            number
                .parse::<f64>()
                .ok()
                .filter(|value| (0.0..=100.0).contains(value))
                .ok_or_else(|| {
                    ToolError::invalid(format!("{name} en hsl() debe estar entre 0% y 100%"))
                })
        };
        let saturation = parse_percent(parts[1], "la saturación")?;
        let lightness = parse_percent(parts[2], "la luminosidad")?;
        return Ok(hsl_to_rgb(hue, saturation, lightness));
    }
    let hex = lower.strip_prefix('#').unwrap_or(&lower);
    let expanded = match hex.len() {
        3 => hex.chars().flat_map(|ch| [ch, ch]).collect::<String>(),
        6 => hex.to_string(),
        _ => return Err(invalid_color()),
    };
    if !expanded.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(invalid_color());
    }
    let channel = |range: std::ops::Range<usize>| -> Result<u8, ToolError> {
        u8::from_str_radix(&expanded[range], 16).map_err(|_| invalid_color())
    };
    Ok((channel(0..2)?, channel(2..4)?, channel(4..6)?))
}

fn invalid_color() -> ToolError {
    ToolError::invalid("color no válido: usa #RRGGBB, rgb(r, g, b) o hsl(h, s%, l%)")
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let red = f64::from(r) / 255.0;
    let green = f64::from(g) / 255.0;
    let blue = f64::from(b) / 255.0;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta.abs() < f64::EPSILON {
        return (0.0, 0.0, lightness * 100.0);
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == red {
        60.0 * (((green - blue) / delta).rem_euclid(6.0))
    } else if max == green {
        60.0 * ((blue - red) / delta + 2.0)
    } else {
        60.0 * ((red - green) / delta + 4.0)
    };
    (hue.rem_euclid(360.0), saturation * 100.0, lightness * 100.0)
}

fn hsl_to_rgb(hue: f64, saturation: f64, lightness: f64) -> (u8, u8, u8) {
    let hue = hue.rem_euclid(360.0);
    let saturation = saturation.clamp(0.0, 100.0) / 100.0;
    let lightness = lightness.clamp(0.0, 100.0) / 100.0;
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = match sector.floor() as i32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let offset = lightness - chroma / 2.0;
    let to_byte = |value: f64| ((value + offset) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to_byte(red), to_byte(green), to_byte(blue))
}

fn rgb_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

struct ColorConvert;

impl Tool for ColorConvert {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.color.convert",
            name_key: "tools.dev.color.convert.title",
            description_key: "tools.dev.color.convert.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "color",
                        FieldKind::Text,
                        "tools.dev.color.convert.field.color",
                    )
                    .required()
                    .placeholder("tools.dev.color.convert.placeholder.color")
                    .hint("tools.dev.color.convert.hint.color"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = input.text("color");
        let (r, g, b) = parse_color(raw)?;
        let (hue, saturation, lightness) = rgb_to_hsl(r, g, b);
        let hex = rgb_to_hex(r, g, b);
        let rgb = format!("rgb({r}, {g}, {b})");
        let hsl = format!(
            "hsl({}, {}%, {}%)",
            hue.round() as i64 % 360,
            saturation.round() as i64,
            lightness.round() as i64,
        );
        let output = format!(
            "{}: {hex}\n{}: {rgb}\n{}: {hsl}",
            t("tools.dev.color.convert.out.hex"),
            t("tools.dev.color.convert.out.rgb"),
            t("tools.dev.color.convert.out.hsl"),
        );
        let view = ResultView::Color(ColorView {
            red: r,
            green: g,
            blue: b,
            hex,
            rgb,
            hsl: Some(hsl),
            extra: Vec::new(),
        });
        Ok(ToolOutput::text(&output).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// QR y código de barras (SVG)
// ---------------------------------------------------------------------------

const QR_LEVELS: &[Choice] = &[
    Choice {
        value: "l",
        label_key: "tools.dev.qr.generate.opt.l",
    },
    Choice {
        value: "m",
        label_key: "tools.dev.qr.generate.opt.m",
    },
    Choice {
        value: "q",
        label_key: "tools.dev.qr.generate.opt.q",
    },
    Choice {
        value: "h",
        label_key: "tools.dev.qr.generate.opt.h",
    },
];

struct QrGenerate;

impl Tool for QrGenerate {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.qr.generate",
            name_key: "tools.dev.qr.generate.title",
            description_key: "tools.dev.qr.generate.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.dev.qr.generate.field.text",
                    )
                    .required()
                    .placeholder("tools.dev.qr.generate.field.text.placeholder"),
                    ToolField::new(
                        "level",
                        FieldKind::Choice(QR_LEVELS),
                        "tools.dev.qr.generate.field.level",
                    )
                    .default_value("m")
                    .hint("tools.dev.qr.generate.field.level.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = input.text("text");
        if text.trim().is_empty() {
            return Err(ToolError::invalid("el texto está vacío"));
        }
        let level = input.choice("level").unwrap_or("m").to_ascii_lowercase();
        let ec_level = match level.as_str() {
            "l" => qrcode::EcLevel::L,
            "m" => qrcode::EcLevel::M,
            "q" => qrcode::EcLevel::Q,
            "h" => qrcode::EcLevel::H,
            other => {
                return Err(ToolError::invalid(format!(
                    "nivel de corrección no válido: {other}"
                )));
            }
        };
        let code =
            QrCode::with_error_correction_level(text.as_bytes(), ec_level).map_err(|error| {
                ToolError::invalid(format!("no se pudo generar el código QR: {error}"))
            })?;
        let rendered = code
            .render::<svg::Color>()
            .min_dimensions(256, 256)
            .quiet_zone(true)
            .build();
        // Un elemento SVG por línea para que la vista de código sea legible.
        let rendered = rendered.replace("><", ">\n<");
        Ok(ToolOutput::text(&rendered).with_view(code_view(None, &rendered)))
    }
}

/// Genera un Code128-B en SVG (juego B: ASCII imprimible de 32 a 126).
///
/// La codificación y el checksum salen de `barcoders`; el SVG se compone aquí para conservar
/// la zona de silencio, las barras agrupadas por anchura y el tamaño del formato anterior.
fn code128_svg(text: &str) -> Result<String, ToolError> {
    if text.is_empty() {
        return Err(ToolError::invalid("el texto está vacío"));
    }
    if !text.bytes().all(|byte| (32..=126).contains(&byte)) {
        return Err(ToolError::invalid(
            "el código de barras Code128 solo admite caracteres ASCII imprimibles (32 a 126)",
        ));
    }
    // El prefijo U+0181 indica a barcoders que use el juego B desde el inicio.
    let barcode = Code128::new(format!("\u{0181}{text}")).map_err(|error| {
        ToolError::invalid(format!("no se pudo codificar el código de barras: {error}"))
    })?;
    let bits = barcode.encode();

    let quiet = 10u32;
    let bar_height = 60u32;
    let mut x = quiet;
    let mut rects = String::new();
    let mut index = 0usize;
    while index < bits.len() {
        let bit = bits[index];
        let start = index;
        while index < bits.len() && bits[index] == bit {
            index += 1;
        }
        let width = (index - start) as u32;
        if bit == 1 {
            let _ = writeln!(
                rects,
                "<rect x=\"{x}\" y=\"0\" width=\"{width}\" height=\"{bar_height}\"/>"
            );
        }
        x += width;
    }
    let total_width = x + quiet;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total_width} {bar_height}\" \
         width=\"{scaled_width}\" height=\"{scaled_height}\">\n",
        scaled_width = total_width * 2,
        scaled_height = bar_height * 2,
    );
    svg.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n");
    svg.push_str("<g fill=\"#000000\">\n");
    svg.push_str(&rects);
    svg.push_str("</g>\n</svg>");
    Ok(svg)
}

struct BarcodeGenerate;

impl Tool for BarcodeGenerate {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "dev.barcode.generate",
            name_key: "tools.dev.barcode.generate.title",
            description_key: "tools.dev.barcode.generate.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.dev.barcode.generate.field.text",
                    )
                    .required()
                    .placeholder("tools.dev.barcode.generate.field.text.placeholder")
                    .hint("tools.dev.barcode.generate.field.text.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = input.text("text");
        let svg = code128_svg(text)?;
        Ok(ToolOutput::text(&svg).with_view(code_view(None, &svg)))
    }
}

#[cfg(test)]
#[path = "../tests/unit/dev_tests.rs"]
mod tests;
