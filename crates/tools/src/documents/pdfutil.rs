//! Utilidades comunes de PDF: rangos de páginas, WinAnsi, medida de texto,
//! escritura de content streams, fuentes base-14 y construcción de PDF.

use std::collections::HashSet;
use std::sync::OnceLock;

use dux_contracts::tool::ToolError;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};

pub const A4_WIDTH: f32 = 595.28;
pub const A4_HEIGHT: f32 = 841.89;
pub const A4_MARGIN: f32 = 56.0;

/// Nombres de recursos de las fuentes base-14 usadas en los PDF generados.
pub const FONT_HELVETICA: &str = "F1";
pub const FONT_HELVETICA_BOLD: &str = "F2";
pub const FONT_HELVETICA_OBLIQUE: &str = "F3";
pub const FONT_HELVETICA_BOLD_OBLIQUE: &str = "F4";
pub const FONT_COURIER: &str = "F5";

/// Variante tipográfica de un fragmento de texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Regular,
    Bold,
    Italic,
    BoldItalic,
    Mono,
}

impl FontKind {
    pub fn pdf_name(self) -> &'static str {
        match self {
            FontKind::Regular => FONT_HELVETICA,
            FontKind::Bold => FONT_HELVETICA_BOLD,
            FontKind::Italic => FONT_HELVETICA_OBLIQUE,
            FontKind::BoldItalic => FONT_HELVETICA_BOLD_OBLIQUE,
            FontKind::Mono => FONT_COURIER,
        }
    }

    pub fn is_bold(self) -> bool {
        matches!(self, FontKind::Bold | FontKind::BoldItalic)
    }

    pub fn is_mono(self) -> bool {
        self == FontKind::Mono
    }

    /// Variante combinando negrita/cursiva.
    pub fn from_style(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (true, true) => FontKind::BoldItalic,
            (true, false) => FontKind::Bold,
            (false, true) => FontKind::Italic,
            (false, false) => FontKind::Regular,
        }
    }

    /// Ancho de un carácter en puntos para este tamaño.
    pub fn char_width(self, ch: char, size: f32) -> f32 {
        if self.is_mono() {
            return size * 0.6;
        }
        let units: u16 = if (' '..='~').contains(&ch) {
            let index = ch as usize - 32;
            width_table(self.is_bold())[index]
        } else {
            // Aproximación para Latin-1 y signos tipográficos.
            match ch {
                '€' | '…' | '—' => 1000,
                'ﬁ' | 'ﬂ' => 500,
                _ if self.is_bold() => 611,
                _ => 556,
            }
        };
        size * f32::from(units) / 1000.0
    }

    pub fn text_width(self, text: &str, size: f32) -> f32 {
        text.chars().map(|ch| self.char_width(ch, size)).sum()
    }
}

fn parse_widths(raw: &str) -> Vec<u16> {
    let widths: Vec<u16> = raw
        .split_whitespace()
        .map(|value| value.parse().expect("ancho AFM válido"))
        .collect();
    assert_eq!(widths.len(), 95, "tabla de anchos AFM incompleta");
    widths
}

fn width_table(bold: bool) -> &'static [u16] {
    static REGULAR: OnceLock<Vec<u16>> = OnceLock::new();
    static BOLD: OnceLock<Vec<u16>> = OnceLock::new();
    if bold {
        BOLD.get_or_init(|| {
            parse_widths(
                "278 333 474 556 556 889 722 238 333 333 389 584 278 333 278 278 \
                 556 556 556 556 556 556 556 556 556 556 333 333 584 584 584 611 \
                 975 722 722 722 722 667 611 778 722 278 556 722 611 833 722 778 \
                 667 778 722 667 611 722 667 944 667 667 611 333 278 333 584 556 \
                 333 556 611 556 611 556 333 611 611 278 278 556 278 889 611 611 \
                 611 611 389 556 333 611 556 778 556 556 500 389 280 389 584",
            )
        })
    } else {
        REGULAR.get_or_init(|| {
            parse_widths(
                "278 278 355 556 556 889 667 191 333 333 389 584 278 333 278 278 \
                 556 556 556 556 556 556 556 556 556 556 278 278 584 584 584 556 \
                 1015 667 667 722 722 667 611 778 722 278 500 667 556 833 722 778 \
                 667 778 722 667 611 722 667 944 667 667 611 278 278 278 469 556 \
                 333 556 556 500 556 556 278 556 556 222 222 500 222 833 556 556 \
                 556 556 333 500 278 556 500 722 500 500 500 334 260 334 584",
            )
        })
    }
}

/// Byte WinAnsi (CP1252) de un carácter; `?` si no está representable.
pub fn winansi_byte(ch: char) -> u8 {
    let code = ch as u32;
    match code {
        0x20..=0x7E => code as u8,
        0xA0..=0xFF => code as u8,
        0x20AC => 0x80,
        0x201A => 0x82,
        0x0192 => 0x83,
        0x201E => 0x84,
        0x2026 => 0x85,
        0x2020 => 0x86,
        0x2021 => 0x87,
        0x02C6 => 0x88,
        0x2030 => 0x89,
        0x0160 => 0x8A,
        0x2039 => 0x8B,
        0x0152 => 0x8C,
        0x017D => 0x8E,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201C => 0x93,
        0x201D => 0x94,
        0x2022 => 0x95,
        0x2013 => 0x96,
        0x2014 => 0x97,
        0x02DC => 0x98,
        0x2122 => 0x99,
        0x0161 => 0x9A,
        0x203A => 0x9B,
        0x0153 => 0x9C,
        0x017E => 0x9E,
        0x0178 => 0x9F,
        _ => b'?',
    }
}

/// Codifica texto a bytes WinAnsi; lo no representable se sustituye por `?`.
pub fn encode_winansi(text: &str) -> Vec<u8> {
    text.chars().map(winansi_byte).collect()
}

/// Escapa paréntesis y barra invertida dentro de una cadena literal PDF.
pub fn escape_pdf_string(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 8);
    for &byte in bytes {
        match byte {
            b'(' | b')' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            _ => out.push(byte),
        }
    }
    out
}

/// Cadena literal PDF completa, incluyendo paréntesis.
pub fn pdf_literal(string: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(b'(');
    out.extend_from_slice(&escape_pdf_string(&encode_winansi(string)));
    out.push(b')');
    out
}

/// Formatea un número para content streams sin ceros sobrantes.
pub fn fmt_number(value: f32) -> String {
    let rounded = if value.abs() < 0.005 { 0.0 } else { value };
    let text = format!("{rounded:.2}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Operadores `r g b rg` equivalentes a un color 0..255.
pub fn rgb_operators(color: (u8, u8, u8)) -> String {
    format!(
        "{:.3} {:.3} {:.3}",
        f32::from(color.0) / 255.0,
        f32::from(color.1) / 255.0,
        f32::from(color.2) / 255.0
    )
}

/// Añade a `ops` el dibujo de una línea de texto en coordenadas PDF.
pub fn push_text_ops(
    ops: &mut Vec<u8>,
    font: FontKind,
    size: f32,
    x: f32,
    y: f32,
    color: (u8, u8, u8),
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    ops.extend_from_slice(b"q ");
    ops.extend_from_slice(rgb_operators(color).as_bytes());
    ops.extend_from_slice(b" rg BT /");
    ops.extend_from_slice(font.pdf_name().as_bytes());
    ops.push(b' ');
    ops.extend_from_slice(fmt_number(size).as_bytes());
    ops.extend_from_slice(b" Tf 1 0 0 1 ");
    ops.extend_from_slice(fmt_number(x).as_bytes());
    ops.push(b' ');
    ops.extend_from_slice(fmt_number(y).as_bytes());
    ops.extend_from_slice(b" Tm ");
    ops.extend_from_slice(&pdf_literal(text));
    ops.extend_from_slice(b" Tj ET Q\n");
}

/// Parte un texto en líneas que caben en `max_width` puntos.
#[cfg_attr(not(test), allow(dead_code))]
pub fn wrap_text(text: &str, font: FontKind, size: f32, max_width: f32) -> Vec<String> {
    let max_width = max_width.max(size);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if font.text_width(&candidate, size) <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        let word_width = font.text_width(word, size);
        if word_width <= max_width {
            current = word.to_string();
            continue;
        }
        // Palabra demasiado larga: se corta por caracteres.
        let mut chunk = String::new();
        for ch in word.chars() {
            let mut probe = chunk.clone();
            probe.push(ch);
            if !chunk.is_empty() && font.text_width(&probe, size) > max_width {
                lines.push(std::mem::take(&mut chunk));
            }
            chunk.push(ch);
        }
        current = chunk;
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

/// Rango inclusivo de páginas 1-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRange {
    pub start: u32,
    pub end: u32,
}

/// Parsea "1-3,5,7-" en rangos inclusivos validados contra el total de páginas.
pub fn parse_page_ranges(spec: &str, total: u32) -> Result<Vec<PageRange>, ToolError> {
    if total == 0 {
        return Err(ToolError::invalid("el PDF no tiene páginas"));
    }
    let spec = spec.trim();
    if spec.is_empty() {
        return Err(ToolError::invalid("indica las páginas o rangos de páginas"));
    }
    let mut ranges = Vec::new();
    for token in spec.split([',', ';']) {
        let token = token.trim();
        if token.is_empty() {
            return Err(ToolError::invalid(format!(
                "lista de páginas no válida: '{spec}'"
            )));
        }
        let range = parse_range_token(token, total)?;
        ranges.push(range);
    }
    Ok(ranges)
}

fn parse_range_token(token: &str, total: u32) -> Result<PageRange, ToolError> {
    let invalid = || ToolError::invalid(format!("rango de páginas no válido: '{token}'"));
    let parts: Vec<&str> = token.split('-').collect();
    if parts.len() > 2 {
        return Err(invalid());
    }
    let parse_page = |raw: &str| -> Result<u32, ToolError> {
        let value: u32 = raw.trim().parse().map_err(|_| invalid())?;
        if value == 0 {
            return Err(ToolError::invalid("las páginas empiezan en 1"));
        }
        Ok(value)
    };
    let (start, end) = match parts.as_slice() {
        [single] => {
            let page = parse_page(single)?;
            (page, page)
        }
        [left, right] if left.trim().is_empty() && right.trim().is_empty() => (1, total),
        [left, right] if right.trim().is_empty() => (parse_page(left)?, total),
        [left, right] if left.trim().is_empty() => (1, parse_page(right)?),
        [left, right] => (parse_page(left)?, parse_page(right)?),
        _ => return Err(invalid()),
    };
    if start > end {
        return Err(ToolError::invalid(format!(
            "rango de páginas invertido: '{token}'"
        )));
    }
    if end > total {
        return Err(ToolError::invalid(format!(
            "la página {end} no existe; el PDF tiene {total} páginas"
        )));
    }
    Ok(PageRange { start, end })
}

/// Expande rangos a páginas 1-based, sin duplicados y conservando el orden.
pub fn expand_ranges(ranges: &[PageRange]) -> Vec<u32> {
    let mut pages = Vec::new();
    let mut seen = HashSet::new();
    for range in ranges {
        for page in range.start..=range.end {
            if seen.insert(page) {
                pages.push(page);
            }
        }
    }
    pages
}

/// Selección de páginas ("1-3,5"); vacío usa todas si `default_all`.
pub fn parse_page_selection(
    spec: &str,
    total: u32,
    default_all: bool,
) -> Result<Vec<u32>, ToolError> {
    if spec.trim().is_empty() {
        if default_all {
            if total == 0 {
                return Err(ToolError::invalid("el PDF no tiene páginas"));
            }
            return Ok((1..=total).collect());
        }
        return Err(ToolError::invalid("indica las páginas a usar"));
    }
    let ranges = parse_page_ranges(spec, total)?;
    Ok(expand_ranges(&ranges))
}

/// Orden nuevo de todas las páginas ("3,1,2"); debe ser una permutación.
pub fn parse_page_order(spec: &str, total: u32) -> Result<Vec<u32>, ToolError> {
    if total == 0 {
        return Err(ToolError::invalid("el PDF no tiene páginas"));
    }
    let spec = spec.trim();
    if spec.is_empty() {
        return Err(ToolError::invalid(
            "indica el orden nuevo de las páginas, por ejemplo 3,1,2",
        ));
    }
    let mut order: Vec<u32> = Vec::new();
    for token in spec.split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        if token.contains('-') {
            let ranges = parse_page_ranges(token, total)?;
            order.extend(expand_ranges(&ranges));
        } else {
            let page: u32 = token.parse().map_err(|_| {
                ToolError::invalid(format!("página no válida en el orden: '{token}'"))
            })?;
            if page == 0 {
                return Err(ToolError::invalid("las páginas empiezan en 1"));
            }
            if page > total {
                return Err(ToolError::invalid(format!(
                    "la página {page} no existe; el PDF tiene {total} páginas"
                )));
            }
            order.push(page);
        }
    }
    if order.len() != total as usize {
        return Err(ToolError::invalid(format!(
            "el orden debe incluir todas las páginas exactamente una vez ({total} en total)"
        )));
    }
    let mut seen = vec![false; total as usize + 1];
    for &page in &order {
        if seen[page as usize] {
            return Err(ToolError::invalid(format!(
                "la página {page} aparece repetida en el orden"
            )));
        }
        seen[page as usize] = true;
    }
    Ok(order)
}

/// Color HEX de 3 o 6 dígitos con prefijo opcional `#`.
pub fn parse_hex_color(raw: &str) -> Result<(u8, u8, u8), ToolError> {
    let value = raw.trim().trim_start_matches('#');
    let expanded = if value.len() == 3 {
        value.chars().flat_map(|ch| [ch, ch]).collect::<String>()
    } else {
        value.to_string()
    };
    if expanded.len() != 6 || !expanded.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(ToolError::invalid(
            "color no válido: usa el formato HEX #RRGGBB o #RGB",
        ));
    }
    let parse = |range: std::ops::Range<usize>| -> Result<u8, ToolError> {
        u8::from_str_radix(&expanded[range], 16)
            .map_err(|_| ToolError::invalid("color no válido: usa el formato HEX #RRGGBB o #RGB"))
    };
    Ok((parse(0..2)?, parse(2..4)?, parse(4..6)?))
}

/// Decodifica texto plano: UTF-8 (con o sin BOM) y, si falla, Latin-1.
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&byte| char::from(byte)).collect(),
    }
}

/// Convierte un texto en objeto cadena PDF (ASCII literal o UTF-16BE con BOM).
pub fn pdf_text_object(text: &str) -> Object {
    if text.chars().all(|ch| (ch as u32) < 0x80) {
        Object::String(text.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut bytes = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_be_bytes());
        }
        Object::String(bytes, StringFormat::Literal)
    }
}

/// Decodifica una cadena PDF (UTF-16BE con BOM, UTF-8 o Latin-1/PDFDoc).
pub fn decode_pdf_string(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF])
        && let Ok(text) = std::str::from_utf8(rest)
    {
        return text.to_string();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    bytes.iter().map(|&byte| char::from(byte)).collect()
}

// ---------------------------------------------------------------------------
// Páginas y recursos de un documento existente
// ---------------------------------------------------------------------------

/// Tamaño (ancho, alto) de la MediaBox de una página, heredando del árbol.
pub fn page_size(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    let mut current = Some(page_id);
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(value) = dict.get(b"MediaBox")
            && let Ok(items) = value.as_array()
            && items.len() >= 4
            && let (Ok(x1), Ok(y1), Ok(x2), Ok(y2)) = (
                items[0].as_float(),
                items[1].as_float(),
                items[2].as_float(),
                items[3].as_float(),
            )
        {
            let width = (x2 - x1).abs();
            let height = (y2 - y1).abs();
            if width > 1.0 && height > 1.0 {
                return (width, height);
            }
        }
        current = dict.get(b"Parent").ok().and_then(|p| p.as_reference().ok());
    }
    (A4_WIDTH, A4_HEIGHT)
}

/// Añade (o sustituye) una entrada en un subdiccionario de recursos de la página.
/// Copia los recursos heredados para conservar fuentes e imágenes existentes.
pub fn add_page_resource_object(
    doc: &mut Document,
    page_id: ObjectId,
    category: &[u8],
    name: &[u8],
    object: Object,
) -> Result<(), ToolError> {
    let mut resources = Dictionary::new();
    let mut current = Some(page_id);
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(value) = dict.get(b"Resources") {
            let found = match value {
                Object::Dictionary(resources) => Some(resources.clone()),
                Object::Reference(resource_id) => doc
                    .get_object(*resource_id)
                    .ok()
                    .and_then(|object| object.as_dict().ok())
                    .cloned(),
                _ => None,
            };
            if let Some(found) = found {
                resources = found;
                break;
            }
        }
        current = dict.get(b"Parent").ok().and_then(|p| p.as_reference().ok());
    }
    let mut category_dict = match resources.get(category) {
        Ok(Object::Dictionary(dict)) => dict.clone(),
        Ok(Object::Reference(id)) => doc
            .get_object(*id)
            .ok()
            .and_then(|object| object.as_dict().ok())
            .cloned()
            .unwrap_or_default(),
        _ => Dictionary::new(),
    };
    let object_id = doc.add_object(object);
    category_dict.set(name.to_vec(), Object::Reference(object_id));
    resources.set(category.to_vec(), Object::Dictionary(category_dict));
    let resources_id = doc.add_object(Object::Dictionary(resources));
    doc.get_object_mut(page_id)
        .and_then(|object| object.as_dict_mut())
        .map_err(|error| ToolError::failed(format!("no se pudo actualizar la página: {error}")))?
        .set(b"Resources".to_vec(), Object::Reference(resources_id));
    Ok(())
}

/// Registra una fuente base-14 WinAnsi en los recursos de la página.
pub fn add_font_resource(
    doc: &mut Document,
    page_id: ObjectId,
    name: &[u8],
    base_font: &str,
) -> Result<(), ToolError> {
    let font = dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => base_font,
        "Encoding" => "WinAnsiEncoding",
    };
    add_page_resource_object(doc, page_id, b"Font", name, Object::Dictionary(font))
}

/// Registra un ExtGState con opacidad de relleno y trazo.
pub fn add_alpha_resource(
    doc: &mut Document,
    page_id: ObjectId,
    name: &[u8],
    alpha: f32,
) -> Result<(), ToolError> {
    let value = f64::from(alpha.clamp(0.0, 1.0));
    let state = dictionary! {
        "Type" => "ExtGState",
        "ca" => Object::Real(value),
        "CA" => Object::Real(value),
    };
    add_page_resource_object(doc, page_id, b"ExtGState", name, Object::Dictionary(state))
}

/// Añade un content stream adicional al final de la página.
pub fn append_page_ops(
    doc: &mut Document,
    page_id: ObjectId,
    mut ops: Vec<u8>,
) -> Result<(), ToolError> {
    // Separa del content stream anterior por si no termina en salto.
    ops.splice(0..0, b"\n".iter().copied());
    doc.add_page_contents(page_id, ops).map_err(|error| {
        ToolError::failed(format!("no se pudo añadir contenido a la página: {error}"))
    })
}

// ---------------------------------------------------------------------------
// Página de texto y constructor de PDF
// ---------------------------------------------------------------------------

/// Página en construcción con coordenadas desde arriba (como en pantalla).
pub struct TextPage {
    pub width: f32,
    pub height: f32,
    pub ops: Vec<u8>,
}

impl TextPage {
    pub fn a4() -> Self {
        Self::new(A4_WIDTH, A4_HEIGHT)
    }

    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            ops: Vec::new(),
        }
    }

    /// Dibuja texto con la línea base a `baseline_top` puntos del borde superior.
    pub fn draw_text(
        &mut self,
        font: FontKind,
        size: f32,
        x: f32,
        baseline_top: f32,
        color: (u8, u8, u8),
        text: &str,
    ) {
        let y = self.height - baseline_top;
        push_text_ops(&mut self.ops, font, size, x, y, color, text);
    }

    /// Rectángulo relleno con coordenadas desde arriba.
    pub fn fill_rect(&mut self, x: f32, top: f32, width: f32, height: f32, color: (u8, u8, u8)) {
        let y = self.height - top - height;
        self.ops.extend_from_slice(b"q ");
        self.ops.extend_from_slice(rgb_operators(color).as_bytes());
        self.ops.extend_from_slice(b" rg ");
        self.ops.extend_from_slice(fmt_number(x).as_bytes());
        self.ops.push(b' ');
        self.ops.extend_from_slice(fmt_number(y).as_bytes());
        self.ops.push(b' ');
        self.ops.extend_from_slice(fmt_number(width).as_bytes());
        self.ops.push(b' ');
        self.ops.extend_from_slice(fmt_number(height).as_bytes());
        self.ops.extend_from_slice(b" re f Q\n");
    }
}

/// Acumulador de páginas que genera un PDF con fuentes base-14 WinAnsi.
#[derive(Default)]
pub struct PdfBuilder {
    pages: Vec<TextPage>,
}

impl PdfBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub fn push_page(&mut self, page: TextPage) {
        self.pages.push(page);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn add_a4_page(&mut self) -> &mut TextPage {
        self.pages.push(TextPage::a4());
        self.pages.last_mut().expect("página recién añadida")
    }

    /// Construye el documento con las cinco fuentes estándar declaradas.
    pub fn build(self) -> Result<Document, ToolError> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_object = |doc: &mut Document, base: &str| {
            doc.add_object(dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => base,
                "Encoding" => "WinAnsiEncoding",
            })
        };
        let helvetica = font_object(&mut doc, "Helvetica");
        let bold = font_object(&mut doc, "Helvetica-Bold");
        let oblique = font_object(&mut doc, "Helvetica-Oblique");
        let bold_oblique = font_object(&mut doc, "Helvetica-BoldOblique");
        let courier = font_object(&mut doc, "Courier");
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                FONT_HELVETICA => helvetica,
                FONT_HELVETICA_BOLD => bold,
                FONT_HELVETICA_OBLIQUE => oblique,
                FONT_HELVETICA_BOLD_OBLIQUE => bold_oblique,
                FONT_COURIER => courier,
            },
        });
        let mut page_ids = Vec::with_capacity(self.pages.len());
        for page in self.pages {
            let content_id = doc.add_object(Stream::new(Dictionary::new(), page.ops));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![
                    Object::Real(0.0),
                    Object::Real(0.0),
                    Object::Real(f64::from(page.width)),
                    Object::Real(f64::from(page.height)),
                ],
                "Resources" => resources_id,
                "Contents" => content_id,
            });
            page_ids.push(page_id);
        }
        let count = page_ids.len() as i64;
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids.into_iter().map(Object::Reference).collect::<Vec<_>>(),
            "Count" => count,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.compress();
        Ok(doc)
    }

    /// Construye y guarda el PDF; devuelve el número de páginas y de bytes.
    pub fn save(self, path: &std::path::Path) -> Result<(usize, usize), ToolError> {
        let count = self.pages.len();
        let mut doc = self.build()?;
        let size = super::save_document(&mut doc, path)?;
        Ok((count, size))
    }
}
