//! Firma visible en PDF: nombre, cargo opcional y fecha en un bloque de la esquina inferior
//! derecha de las páginas elegidas (por defecto la última).
//!
//! Es una firma electrónica simple dibujada sobre el contenido (no un certificado digital):
//! fondo blanco translúcido con borde sutil para que se lea sobre fondos oscuros o con texto,
//! una línea de rúbrica y debajo el nombre, el cargo y la fecha. Reutiliza los recursos y
//! operadores de `pdfutil` para añadir contenido a las páginas existentes sin tocarlas.

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;

use super::pdfutil::{
    FontKind, add_alpha_resource, add_font_resource, append_page_ops, fmt_number, page_size,
    parse_page_selection, pdf_literal, rgb_operators,
};
use super::{
    FILTER_PDF, descriptor, ensure_unencrypted, load_pdf, require_total, required_path,
    resolve_output, save_document, stats_view,
};

/// Margen exterior del bloque respecto a los bordes de la página (puntos).
const SIGN_MARGIN: f32 = 40.0;
/// Relleno interior del fondo blanco.
const SIGN_PAD: f32 = 9.0;
/// Ancho mínimo de la línea de firma.
const SIGN_MIN_WIDTH: f32 = 150.0;
/// Grosor de la línea de firma.
const SIGN_LINE_WIDTH: f32 = 1.2;
/// Separación entre la línea y el nombre.
const SIGN_GAP: f32 = 6.0;
const SIGN_NAME_SIZE: f32 = 11.0;
const SIGN_SMALL_SIZE: f32 = 9.0;
const SIGN_NAME_HEIGHT: f32 = 14.0;
const SIGN_LINE_HEIGHT: f32 = 12.0;
const SIGN_BOTTOM_PAD: f32 = 2.0;
const NAME_MAX: usize = 40;
const ROLE_MAX: usize = 60;

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(Sign)]
}

/// Nombre para la firma: espacios normalizados y recortado a 40 caracteres.
fn sign_name(raw: &str) -> Result<String, ToolError> {
    let clean = collapse_ws(raw);
    if clean.is_empty() {
        return Err(ToolError::invalid("indica un nombre para la firma"));
    }
    Ok(truncate_chars(&clean, NAME_MAX))
}

fn collapse_ws(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Cargo o nota opcional: vacío no se dibuja; se recorta a 60 caracteres.
fn sign_role(raw: &str) -> Option<String> {
    let clean = collapse_ws(raw);
    if clean.is_empty() {
        None
    } else {
        Some(truncate_chars(&clean, ROLE_MAX))
    }
}

/// Páginas a firmar: vacío = última; "todas"/"all" = todas; si no, rangos "1,3-5".
fn parse_sign_pages(spec: &str, total: u32) -> Result<Vec<u32>, ToolError> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Ok(vec![total]);
    }
    if spec.eq_ignore_ascii_case("todas") || spec.eq_ignore_ascii_case("all") {
        return Ok((1..=total).collect());
    }
    parse_page_selection(spec, total, false)
}

/// Recorta el texto con puntos suspensivos si no cabe en `max_width` puntos.
fn fit_text(text: &str, font: FontKind, size: f32, max_width: f32) -> String {
    if font.text_width(text, size) <= max_width {
        return text.to_string();
    }
    let ellipsis = "…";
    let budget = (max_width - font.text_width(ellipsis, size)).max(0.0);
    let mut out = String::new();
    let mut width = 0.0;
    for ch in text.chars() {
        let advance = font.char_width(ch, size);
        if width + advance > budget {
            break;
        }
        out.push(ch);
        width += advance;
    }
    out.push_str(ellipsis);
    out
}

/// Texto con nombre de recurso propio (no colisiona con F1..F5 del documento).
fn push_named_text(
    ops: &mut Vec<u8>,
    resource: &str,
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
    ops.extend_from_slice(resource.as_bytes());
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

fn push_rect(ops: &mut Vec<u8>, x: f32, y: f32, width: f32, height: f32) {
    for value in [x, y, width, height] {
        ops.extend_from_slice(fmt_number(value).as_bytes());
        ops.push(b' ');
    }
    ops.extend_from_slice(b"re");
}

/// Operadores gráficos de la firma dentro de una página de `width` x `height` puntos.
///
/// El bloque se coloca en la esquina inferior derecha asegurando que quepa entero; si la
/// página es estrecha se reduce el contenido con puntos suspensivos.
fn signature_ops(
    name_line: &str,
    role: Option<&str>,
    date_line: Option<&str>,
    width: f32,
    height: f32,
) -> Vec<u8> {
    let margin = SIGN_MARGIN.min((width * 0.08).max(8.0));
    let avail = (width - 2.0 * margin - 2.0 * SIGN_PAD).max(40.0);
    let name_line = fit_text(name_line, FontKind::Bold, SIGN_NAME_SIZE, avail);
    let role_fit = role
        .map(|value| fit_text(value, FontKind::Regular, SIGN_SMALL_SIZE, avail))
        .filter(|value| !value.is_empty());
    let date_fit = date_line
        .map(|value| fit_text(value, FontKind::Regular, SIGN_SMALL_SIZE, avail))
        .filter(|value| !value.is_empty());
    let regular = |value: Option<&String>| -> f32 {
        value.map_or(0.0, |text| {
            FontKind::Regular.text_width(text, SIGN_SMALL_SIZE)
        })
    };
    let widest = FontKind::Bold
        .text_width(&name_line, SIGN_NAME_SIZE)
        .max(regular(role_fit.as_ref()))
        .max(regular(date_fit.as_ref()));
    let content_w = widest.max(SIGN_MIN_WIDTH.min(avail)).min(avail);
    let inner_h = SIGN_LINE_WIDTH
        + SIGN_GAP
        + SIGN_NAME_HEIGHT
        + if role_fit.is_some() {
            SIGN_LINE_HEIGHT
        } else {
            0.0
        }
        + if date_fit.is_some() {
            SIGN_LINE_HEIGHT
        } else {
            0.0
        }
        + SIGN_BOTTOM_PAD;
    let rect_w = content_w + 2.0 * SIGN_PAD;
    let rect_h = inner_h + 2.0 * SIGN_PAD;
    let rect_x = (width - margin - rect_w).max(4.0);
    let rect_y = if margin + rect_h <= height - margin {
        margin
    } else {
        (height - margin - rect_h).max(4.0)
    };
    let content_x = rect_x + SIGN_PAD;
    let inner_top = rect_y + rect_h - SIGN_PAD;
    let line_y = inner_top - SIGN_LINE_WIDTH / 2.0;
    let name_baseline = inner_top - SIGN_LINE_WIDTH - SIGN_GAP - SIGN_NAME_SIZE * 0.8;
    let mut next_baseline = name_baseline - SIGN_NAME_HEIGHT;
    let role_baseline = role_fit.as_ref().map(|_| {
        let baseline = next_baseline;
        next_baseline -= SIGN_LINE_HEIGHT;
        baseline
    });
    let date_baseline = date_fit.as_ref().map(|_| next_baseline);

    let mut ops = Vec::new();
    // Fondo blanco translúcido con borde gris sutil (relleno y trazo con el mismo alfa).
    ops.extend_from_slice(b"q /DuxSigGS gs 1 1 1 rg 0.78 0.81 0.85 RG 0.6 w ");
    push_rect(&mut ops, rect_x, rect_y, rect_w, rect_h);
    ops.extend_from_slice(b" B Q\n");
    // Línea de rúbrica.
    ops.extend_from_slice(b"q 0.15 0.2 0.28 RG ");
    ops.extend_from_slice(fmt_number(SIGN_LINE_WIDTH).as_bytes());
    ops.extend_from_slice(b" w ");
    for value in [content_x, line_y] {
        ops.extend_from_slice(fmt_number(value).as_bytes());
        ops.push(b' ');
    }
    ops.extend_from_slice(b"m ");
    for value in [content_x + content_w, line_y] {
        ops.extend_from_slice(fmt_number(value).as_bytes());
        ops.push(b' ');
    }
    ops.extend_from_slice(b"l S Q\n");
    // Nombre, cargo y fecha.
    push_named_text(
        &mut ops,
        "DuxSB",
        SIGN_NAME_SIZE,
        content_x,
        name_baseline,
        (17, 24, 39),
        &name_line,
    );
    if let (Some(role_text), Some(baseline)) = (role_fit.as_deref(), role_baseline) {
        push_named_text(
            &mut ops,
            "DuxSH",
            SIGN_SMALL_SIZE,
            content_x,
            baseline,
            (75, 85, 99),
            role_text,
        );
    }
    if let (Some(date_text), Some(baseline)) = (date_fit.as_deref(), date_baseline) {
        push_named_text(
            &mut ops,
            "DuxSH",
            SIGN_SMALL_SIZE,
            content_x,
            baseline,
            (75, 85, 99),
            date_text,
        );
    }
    ops
}

struct Sign;

impl Tool for Sign {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.sign", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.sign.field.file",
                )
                .required(),
                ToolField::new("name", FieldKind::Text, "tools.pdf.sign.field.name")
                    .required()
                    .placeholder("tools.pdf.sign.field.name.placeholder")
                    .hint("tools.pdf.sign.field.name.hint"),
                ToolField::new("role", FieldKind::Text, "tools.pdf.sign.field.role")
                    .placeholder("tools.pdf.sign.field.role.placeholder"),
                ToolField::new("pages", FieldKind::Text, "tools.pdf.sign.field.pages")
                    .placeholder("tools.pdf.sign.field.pages.placeholder")
                    .hint("tools.pdf.sign.field.pages.hint"),
                ToolField::new("date", FieldKind::Bool, "tools.pdf.sign.field.date")
                    .default_value("true"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.sign.field.output",
                )
                .hint("tools.pdf.sign.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let name = sign_name(input.text("name"))?;
        let role = sign_role(input.text("role"));
        let include_date = match input.get("date") {
            Some(raw) if !raw.trim().is_empty() => input.bool("date"),
            _ => true,
        };
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let selected = parse_sign_pages(input.text("pages"), total)?;
        let count = selected.len();
        let date_text = include_date.then(|| chrono::Local::now().format("%d/%m/%Y").to_string());
        let name_line = format!("{}: {}", t("tools.pdf.sign.label.signed"), name);
        let date_line = date_text
            .as_ref()
            .map(|date| format!("{}: {date}", t("tools.pdf.sign.label.date")));
        let message = t("tools.pdf.sign.progress");
        let page_map = doc.get_pages();
        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            let page_id = page_map[&number];
            let (width, height) = page_size(&doc, page_id);
            add_alpha_resource(&mut doc, page_id, b"DuxSigGS", 0.92)?;
            add_font_resource(&mut doc, page_id, b"DuxSH", "Helvetica")?;
            add_font_resource(&mut doc, page_id, b"DuxSB", "Helvetica-Bold")?;
            let ops = signature_ops(
                &name_line,
                role.as_deref(),
                date_line.as_deref(),
                width,
                height,
            );
            append_page_ops(&mut doc, page_id, ops)?;
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-firmado")?;
        save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);
        let pages_label = selected
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let text_out = format!(
            "{}: {} · {}: {} · {}: {}",
            t("tools.pdf.sign.out.signed"),
            name,
            t("tools.pdf.sign.out.pages"),
            pages_label,
            t("tools.pdf.sign.out.output"),
            output.display()
        );
        let extras = date_text
            .map(|date| vec![StatItem::new(t("tools.pdf.sign.label.date"), date)])
            .unwrap_or_default();
        let view = stats_view(
            StatItem::new(t("tools.pdf.sign.out.pages"), count.to_string())
                .detail(name)
                .hero(),
            extras,
        );
        Ok(ToolOutput::mixed(Some(text_out), vec![output], None).with_view(view))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/pdf_sign_tests.rs"]
mod tests;
