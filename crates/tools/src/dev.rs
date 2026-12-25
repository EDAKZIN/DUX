//! Herramientas para desarrolladores: JSON/YAML/CSV/XML, Base64, UUID, hashes, color, QR y código de barras.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::OnceLock;

use barcoders::sym::code128::Code128;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use csv::{ReaderBuilder, Terminator, WriterBuilder};
use dux_contracts::tool::{
    Category, Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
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
        Ok(ToolOutput::text(&format_json(&value, indent as usize)?))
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
        Ok(ToolOutput::text(yaml.trim_end()))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "yaml", "el YAML está vacío")?;
        let value: Value = serde_saphyr::from_str(raw)
            .map_err(|error| ToolError::invalid(format!("YAML no válido: {error}")))?;
        let json = serde_json::to_string_pretty(&value)
            .map_err(|error| ToolError::failed(format!("no se pudo convertir a JSON: {error}")))?;
        Ok(ToolOutput::text(&json))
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
        Ok(ToolOutput::text(&csv))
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
        for (index, row) in data.iter().enumerate() {
            if row.len() > headers.len() {
                return Err(ToolError::invalid(format!(
                    "la fila {} tiene más columnas que la cabecera",
                    index + 2
                )));
            }
            let mut object = serde_json::Map::new();
            for (column, header) in headers.iter().enumerate() {
                let value = row.get(column).cloned().unwrap_or_default();
                object.insert(header.clone(), Value::String(value));
            }
            items.push(Value::Object(object));
        }
        let json = serde_json::to_string_pretty(&Value::Array(items))
            .map_err(|error| ToolError::failed(format!("no se pudo generar el JSON: {error}")))?;
        Ok(ToolOutput::text(&json))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = required_non_empty(input, "xml", "el XML está vacío")?;
        Ok(ToolOutput::text(&format_xml(raw)?))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = required_non_empty(input, "text", "el texto está vacío")?;
        Ok(ToolOutput::text(&STANDARD.encode(text.as_bytes())))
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
        Ok(ToolOutput::text(&text))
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
        Ok(ToolOutput::text(&lines.join("\n")))
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = required_non_empty(input, "text", "el texto está vacío")?;
        let digest = Sha1::digest(text.as_bytes());
        Ok(ToolOutput::text(&hex_encode(&digest)))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = required_non_empty(input, "text", "el texto está vacío")?;
        let digest = Sha256::digest(text.as_bytes());
        Ok(ToolOutput::text(&hex_encode(&digest)))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = input.text("color");
        let (r, g, b) = parse_color(raw)?;
        let (hue, saturation, lightness) = rgb_to_hsl(r, g, b);
        let output = format!(
            "{}: {}\n{}: rgb({r}, {g}, {b})\n{}: hsl({}, {}%, {}%)",
            t("tools.dev.color.convert.out.hex"),
            rgb_to_hex(r, g, b),
            t("tools.dev.color.convert.out.rgb"),
            t("tools.dev.color.convert.out.hsl"),
            hue.round() as i64 % 360,
            saturation.round() as i64,
            lightness.round() as i64,
        );
        Ok(ToolOutput::text(&output))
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
        Ok(ToolOutput::text(&rendered))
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
            let _ = write!(
                rects,
                "<rect x=\"{x}\" y=\"0\" width=\"{width}\" height=\"{bar_height}\"/>"
            );
        }
        x += width;
    }
    let total_width = x + quiet;
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total_width} {bar_height}\" \
         width=\"{scaled_width}\" height=\"{scaled_height}\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\
         <g fill=\"#000000\">{rects}</g></svg>",
        scaled_width = total_width * 2,
        scaled_height = bar_height * 2,
    ))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = input.text("text");
        Ok(ToolOutput::text(&code128_svg(text)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimpleContext;
    use dux_core::i18n::translate;

    fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        tool.run(&input, &ctx)
    }

    fn text_of(tool: &dyn Tool, input: ToolInput) -> String {
        run(tool, input).unwrap().text.unwrap()
    }

    fn es(key: &str) -> String {
        translate("es", key)
    }

    #[test]
    fn json_se_formatea_con_indentacion_o_compacto() {
        let tool = JsonFormat;
        let out = text_of(
            &tool,
            ToolInput::new().with("json", r#"{"b":1,"a":[true,null]}"#),
        );
        assert_eq!(
            out,
            "{\n  \"a\": [\n    true,\n    null\n  ],\n  \"b\": 1\n}"
        );
        let compact = text_of(
            &tool,
            ToolInput::new()
                .with("json", r#"{"a": 1}"#)
                .with("indent", "0"),
        );
        assert_eq!(compact, r#"{"a":1}"#);
        let four = text_of(
            &tool,
            ToolInput::new()
                .with("json", r#"{"a":1}"#)
                .with("indent", "4"),
        );
        assert_eq!(four, "{\n    \"a\": 1\n}");
        assert!(matches!(
            run(&tool, ToolInput::new().with("json", "{malo")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new().with("json", "{}").with("indent", "9")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("json", "  ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn json_y_yaml_en_ambos_sentidos() {
        let yaml = text_of(
            &JsonToYaml,
            ToolInput::new().with("json", r#"{"name":"DUX","n":2}"#),
        );
        assert_eq!(yaml, "n: 2\nname: DUX");
        let json = text_of(
            &YamlToJson,
            ToolInput::new().with("yaml", "name: DUX\nitems:\n  - uno\n  - 2\n"),
        );
        let parsed: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["name"], "DUX");
        assert_eq!(parsed["items"][1], 2);
        assert!(matches!(
            run(&JsonToYaml, ToolInput::new().with("json", "[1,")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&YamlToJson, ToolInput::new().with("yaml", "a: [1, 2")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&YamlToJson, ToolInput::new().with("yaml", "  ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn yaml_con_claves_reservadas_y_anidado() {
        let yaml = text_of(
            &JsonToYaml,
            ToolInput::new().with(
                "json",
                r#"{"n":2,"name":"DUX","yes":"true","items":["uno",2]}"#,
            ),
        );
        // El estilo YAML 1.2 no cita claves como `n`, igual que la salida anterior.
        assert!(yaml.lines().any(|line| line == "n: 2"), "{yaml}");
        let roundtrip: Value =
            serde_json::from_str(&text_of(&YamlToJson, ToolInput::new().with("yaml", &yaml)))
                .unwrap();
        assert_eq!(roundtrip["n"], 2);
        assert_eq!(roundtrip["yes"], "true");
        assert_eq!(roundtrip["items"][0], "uno");
        assert_eq!(roundtrip["items"][1], 2);
    }

    #[test]
    fn json_a_csv_con_union_de_claves_y_escape() {
        let tool = JsonToCsv;
        let out = text_of(
            &tool,
            ToolInput::new().with(
                "json",
                r#"[{"a":"x,y","b":1},{"c":true,"a":"di \"hola\""}]"#,
            ),
        );
        assert_eq!(out, "a,b,c\n\"x,y\",1,\n\"di \"\"hola\"\"\",,true");
        let out = text_of(
            &tool,
            ToolInput::new().with("json", r#"[{"a":"línea\nnueva"}]"#),
        );
        assert_eq!(out, "a\n\"línea\nnueva\"");
        assert!(matches!(
            run(&tool, ToolInput::new().with("json", r#"{"a":1}"#)),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("json", r#"[{"a":{"b":1}}]"#)),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("json", "[]")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn csv_a_json_con_comillas_y_errores() {
        let tool = CsvToJson;
        let out = text_of(
            &tool,
            ToolInput::new().with("csv", "name,age\r\nAna,30\r\n\"Díaz, Luis\",\"25\"\r\n"),
        );
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 2);
        assert_eq!(parsed[0]["name"], "Ana");
        assert_eq!(parsed[0]["age"], "30");
        assert_eq!(parsed[1]["name"], "Díaz, Luis");

        let quoted = text_of(
            &tool,
            ToolInput::new().with("csv", "a,b\n\"con \"\"comillas\"\"\ny salto\",2"),
        );
        let parsed: Value = serde_json::from_str(&quoted).unwrap();
        assert_eq!(parsed[0]["a"], "con \"comillas\"\ny salto");
        assert_eq!(parsed[0]["b"], "2");

        // Fila corta: las columnas que faltan quedan vacías.
        let short = text_of(&tool, ToolInput::new().with("csv", "a,b\nuno"));
        let parsed: Value = serde_json::from_str(&short).unwrap();
        assert_eq!(parsed[0]["b"], "");
        assert!(matches!(
            run(&tool, ToolInput::new().with("csv", "a,b\n1,2,3")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("csv", "a,a\n1,2")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("csv", "a,b\n\"sin cerrar,2")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn csv_casos_raros_comillas_saltos_y_vacios() {
        let tool = CsvToJson;
        // Cabecera con coma entre comillas, campos vacíos y CR como salto de línea.
        let out = text_of(
            &tool,
            ToolInput::new().with(
                "csv",
                "\"nombre, completo\",edad,nota\r\"Ana\",30,\"\"\r\"Luis\",,\"x\"\"y\"",
            ),
        );
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 2);
        assert_eq!(parsed[0]["nombre, completo"], "Ana");
        assert_eq!(parsed[0]["nota"], "");
        assert_eq!(parsed[1]["edad"], "");
        assert_eq!(parsed[1]["nota"], "x\"y");

        // Líneas en blanco intermedias y campo entrecomillado que termina en salto.
        let out = text_of(
            &tool,
            ToolInput::new().with("csv", "a,b\n\n1,\"dos\n\"\n\n"),
        );
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed.as_array().unwrap().len(), 1);
        assert_eq!(parsed[0]["b"], "dos\n");
        assert_eq!(parsed[0]["a"], "1");

        // Cabecera con columna vacía, comilla sin cerrar y solo cabecera.
        assert!(matches!(
            run(&tool, ToolInput::new().with("csv", "a,\n1,2")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("csv", "a,b\n1,\"2")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("csv", "a,b\n1,2\"3")),
            Err(ToolError::Invalid(_))
        ));
        assert_eq!(text_of(&tool, ToolInput::new().with("csv", "a,b\n")), "[]");
    }

    #[test]
    fn json_a_csv_tipos_nulos_y_roundtrip() {
        let out = text_of(
            &JsonToCsv,
            ToolInput::new().with(
                "json",
                r#"[{"b":1.5,"a":null,"c":false},{"a":"","c":"con,coma\ny salto"}]"#,
            ),
        );
        assert_eq!(out, "a,b,c\n,1.5,false\n,,\"con,coma\ny salto\"");
        let roundtrip: Value =
            serde_json::from_str(&text_of(&CsvToJson, ToolInput::new().with("csv", &out))).unwrap();
        assert_eq!(roundtrip[0]["a"], "");
        assert_eq!(roundtrip[0]["b"], "1.5");
        assert_eq!(roundtrip[0]["c"], "false");
        assert_eq!(roundtrip[1]["c"], "con,coma\ny salto");
    }

    #[test]
    fn xml_se_formatea_y_valida() {
        let tool = XmlFormat;
        let out = text_of(
            &tool,
            ToolInput::new().with(
                "xml",
                r#"<?xml version="1.0"?><root><item id="1">uno</item><item>dos</item><vacio/></root>"#,
            ),
        );
        assert_eq!(
            out,
            "<?xml version=\"1.0\"?>\n<root>\n  <item id=\"1\">uno</item>\n  <item>dos</item>\n  <vacio/>\n</root>"
        );
        let out = text_of(
            &tool,
            ToolInput::new().with("xml", "<a><b>  texto  </b><!-- nota --></a>"),
        );
        assert_eq!(out, "<a>\n  <b>texto</b>\n  <!-- nota -->\n</a>");
        assert!(matches!(
            run(&tool, ToolInput::new().with("xml", "<a><b></a>")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("xml", "<a><b></b>")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("xml", "<a></a><b></b>")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("xml", "   ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn xml_con_cdata_entidades_y_texto_multilinea() {
        let tool = XmlFormat;
        let out = text_of(
            &tool,
            ToolInput::new().with(
                "xml",
                "<root a='1'><!-- c --><x><![CDATA[a < b]]></x><y>uno &amp; dos</y><z> línea1\nlínea2 </z><w>hola <b>mundo</b></w></root>",
            ),
        );
        assert_eq!(
            out,
            "<root a='1'>\n  <!-- c -->\n  <x>\n    <![CDATA[a < b]]>\n  </x>\n  <y>uno &amp; dos</y>\n  <z>\n    línea1\n    línea2\n  </z>\n  <w>\n    hola\n    <b>mundo</b>\n  </w>\n</root>"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("xml", "<a>texto</a>")),
            "<a>texto</a>"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("xml", "<a></a>")),
            "<a></a>"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new().with(
                    "xml",
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?><r><n/></r>"
                )
            ),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<r>\n  <n/>\n</r>"
        );
        for invalid in [
            "<a>texto</a> fuera",
            "</a>",
            "<a><![CDATA[sin cerrar</a>",
            "<a><b></a></b>",
            "<a>texto",
            "<>",
        ] {
            assert!(
                matches!(
                    run(&tool, ToolInput::new().with("xml", invalid)),
                    Err(ToolError::Invalid(_))
                ),
                "debía fallar: {invalid}"
            );
        }
    }

    #[test]
    fn base64_codifica_y_decodifica() {
        let encoded = text_of(&Base64Encode, ToolInput::new().with("text", "Hola DUX"));
        assert_eq!(encoded, "SG9sYSBEVVg=");
        let unicode = text_of(&Base64Encode, ToolInput::new().with("text", "ñ"));
        assert_eq!(unicode, "w7E=");
        assert_eq!(
            text_of(&Base64Decode, ToolInput::new().with("text", "SG9sYSBEVVg=")),
            "Hola DUX"
        );
        assert_eq!(
            text_of(
                &Base64Decode,
                ToolInput::new().with("text", "SG9s\nYSBEVVg=")
            ),
            "Hola DUX"
        );
        assert!(matches!(
            run(&Base64Decode, ToolInput::new().with("text", "***")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Base64Decode, ToolInput::new().with("text", "/w==")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Base64Encode, ToolInput::new().with("text", "  ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn uuid_v4_cantidad_y_mayusculas() {
        let tool = UuidGenerate;
        let out = text_of(&tool, ToolInput::new().with("count", "5"));
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 5);
        let mut unique = BTreeSet::new();
        for line in &lines {
            assert_eq!(line.len(), 36);
            let parts: Vec<&str> = line.split('-').collect();
            assert_eq!(
                parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
                vec![8, 4, 4, 4, 12]
            );
            assert!(line.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-'));
            assert_eq!(parts[2].chars().next(), Some('4'));
            assert!(matches!(
                parts[3].chars().next(),
                Some('8' | '9' | 'a' | 'b')
            ));
            unique.insert(line.to_string());
        }
        assert_eq!(unique.len(), 5);

        let upper = text_of(&tool, ToolInput::new().with("uppercase", "true"));
        assert_eq!(upper, upper.to_uppercase());
        assert!(matches!(
            run(&tool, ToolInput::new().with("count", "0")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("count", "101")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("count", "dos")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn sha1_y_sha256_de_texto() {
        let sha1 = Sha1Tool;
        let sha256 = Sha256Tool;
        assert_eq!(
            text_of(&sha1, ToolInput::new().with("text", "abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            text_of(
                &sha1,
                ToolInput::new().with("text", "The quick brown fox jumps over the lazy dog")
            ),
            "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
        );
        assert_eq!(
            text_of(&sha256, ToolInput::new().with("text", "abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            text_of(
                &sha256,
                ToolInput::new().with("text", "The quick brown fox jumps over the lazy dog")
            ),
            "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
        );
        assert!(matches!(
            run(&sha1, ToolInput::new().with("text", "  ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn color_hex_rgb_y_hsl() {
        let tool = ColorConvert;
        let expected = format!(
            "{}: #3B82F6\n{}: rgb(59, 130, 246)\n{}: hsl(217, 91%, 60%)",
            es("tools.dev.color.convert.out.hex"),
            es("tools.dev.color.convert.out.rgb"),
            es("tools.dev.color.convert.out.hsl"),
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("color", "#3b82f6")),
            expected
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("color", " rgb(59, 130, 246) ")),
            expected
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("color", "#fff")),
            format!(
                "{}: #FFFFFF\n{}: rgb(255, 255, 255)\n{}: hsl(0, 0%, 100%)",
                es("tools.dev.color.convert.out.hex"),
                es("tools.dev.color.convert.out.rgb"),
                es("tools.dev.color.convert.out.hsl"),
            )
        );
        // HSL redondeado: el azul resultante puede variar un punto por redondeo.
        let from_hsl = text_of(&tool, ToolInput::new().with("color", "hsl(217, 91%, 60%)"));
        assert!(
            from_hsl.contains("rgb(60, 131, 246)") || from_hsl.contains("rgb(59, 130, 246)"),
            "{from_hsl}"
        );
        assert!(matches!(
            run(&tool, ToolInput::new().with("color", "#12345")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("color", "rgb(300,0,0)")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("color", "hsl(217, 91, 60)")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn qr_genera_svg_y_valida_entrada() {
        let tool = QrGenerate;
        let svg = text_of(&tool, ToolInput::new().with("text", "https://dux.local"));
        assert!(svg.contains("<svg"), "{svg:.80}");
        assert!(svg.contains("</svg>"));
        assert!(svg.contains("width=") && svg.contains("height="));
        let high = text_of(
            &tool,
            ToolInput::new()
                .with("text", "https://dux.local")
                .with("level", "h"),
        );
        assert_ne!(svg, high);
        assert!(matches!(
            run(&tool, ToolInput::new().with("text", "   ")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new().with("text", "hola").with("level", "z")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn codigo_de_barras_code128_en_svg() {
        let tool = BarcodeGenerate;
        let svg = text_of(&tool, ToolInput::new().with("text", "DUX-2026"));
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        // Inicio + 8 datos + control + parada = 11 símbolos: 10*3 barras + 4 de la parada.
        assert_eq!(svg.matches("<rect x=").count(), 34);
        // 123 módulos de código + 10 de margen a cada lado.
        assert!(svg.contains("viewBox=\"0 0 143 60\""), "{svg}");
        assert!(svg.contains("width=\"286\" height=\"120\""), "{svg}");
        let other = text_of(&tool, ToolInput::new().with("text", "DUX-2027"));
        assert_ne!(svg, other);
        assert!(matches!(
            run(&tool, ToolInput::new().with("text", "")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("text", "niño")),
            Err(ToolError::Invalid(_))
        ));
    }
}
