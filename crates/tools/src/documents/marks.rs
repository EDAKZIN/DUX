//! Marcas: marca de agua, numeración de páginas y protección con contraseña.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;
use lopdf::encryption::crypt_filters::{Aes128CryptFilter, CryptFilter};
use lopdf::{EncryptionState, EncryptionVersion, Object, Permissions, StringFormat};

use super::pdfutil::{
    add_alpha_resource, add_font_resource, append_page_ops, fmt_number, page_size, parse_hex_color,
    parse_page_selection, pdf_literal, rgb_operators,
};
use super::{
    FILTER_PDF, descriptor, ensure_unencrypted, files_view, load_pdf, require_total, required_path,
    resolve_output, save_document, stats_view,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Watermark),
        Box::new(PageNumbers),
        Box::new(Protect),
    ]
}

/// Texto localizado de la opción seleccionada en una lista de opciones.
fn choice_label(choices: &[Choice], value: &str) -> String {
    choices
        .iter()
        .find(|choice| choice.value == value)
        .map(|choice| t(choice.label_key))
        .unwrap_or_else(|| value.to_string())
}

// ---------------------------------------------------------------------------
// Marca de agua
// ---------------------------------------------------------------------------

const WATERMARK_POSITIONS: &[Choice] = &[
    Choice {
        value: "center",
        label_key: "tools.pdf.watermark.opt.center",
    },
    Choice {
        value: "top_left",
        label_key: "tools.pdf.watermark.opt.top_left",
    },
    Choice {
        value: "top_right",
        label_key: "tools.pdf.watermark.opt.top_right",
    },
    Choice {
        value: "bottom_left",
        label_key: "tools.pdf.watermark.opt.bottom_left",
    },
    Choice {
        value: "bottom_right",
        label_key: "tools.pdf.watermark.opt.bottom_right",
    },
];

struct Watermark;

fn watermark_ops(
    text: &str,
    position: &str,
    size: f32,
    color: (u8, u8, u8),
    width: f32,
    height: f32,
) -> Result<Vec<u8>, ToolError> {
    // Ancho aproximado basado en la tabla Helvetica real.
    let measured = super::pdfutil::FontKind::Regular.text_width(text, size);
    let margin = 24.0;
    let (a, b, c, d, tx, ty) = match position {
        "center" => {
            let cos = std::f32::consts::FRAC_1_SQRT_2;
            let sin = cos;
            let ascent = size * 0.35;
            let tx = width / 2.0 - cos * measured / 2.0 + sin * ascent;
            let ty = height / 2.0 - sin * measured / 2.0 - cos * ascent;
            (cos, sin, -sin, cos, tx, ty)
        }
        "top_left" => (1.0, 0.0, 0.0, 1.0, margin, height - margin - size),
        "top_right" => (
            1.0,
            0.0,
            0.0,
            1.0,
            (width - margin - measured).max(margin),
            height - margin - size,
        ),
        "bottom_left" => (1.0, 0.0, 0.0, 1.0, margin, margin),
        "bottom_right" => (
            1.0,
            0.0,
            0.0,
            1.0,
            (width - margin - measured).max(margin),
            margin,
        ),
        other => {
            return Err(ToolError::invalid(format!(
                "posición de marca de agua no válida: '{other}'"
            )));
        }
    };
    let mut ops = Vec::new();
    ops.extend_from_slice(b"q /DuxGS gs ");
    ops.extend_from_slice(rgb_operators(color).as_bytes());
    ops.extend_from_slice(b" rg BT /DuxH ");
    ops.extend_from_slice(fmt_number(size).as_bytes());
    ops.extend_from_slice(b" Tf ");
    for value in [a, b, c, d, tx, ty] {
        ops.extend_from_slice(fmt_number(value).as_bytes());
        ops.push(b' ');
    }
    ops.extend_from_slice(b"Tm ");
    ops.extend_from_slice(&pdf_literal(text));
    ops.extend_from_slice(b" Tj ET Q\n");
    Ok(ops)
}

impl Tool for Watermark {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.watermark", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.watermark.field.file",
                )
                .required(),
                ToolField::new("text", FieldKind::Text, "tools.pdf.watermark.field.text")
                    .required()
                    .placeholder("tools.pdf.watermark.field.text.placeholder"),
                ToolField::new(
                    "position",
                    FieldKind::Choice(WATERMARK_POSITIONS),
                    "tools.pdf.watermark.field.position",
                )
                .default_value("center")
                .hint("tools.pdf.watermark.hint.position"),
                ToolField::new("size", FieldKind::Integer, "tools.pdf.watermark.field.size")
                    .default_value("48")
                    .hint("tools.pdf.watermark.field.size.hint"),
                ToolField::new(
                    "opacity",
                    FieldKind::Number,
                    "tools.pdf.watermark.field.opacity",
                )
                .default_value("30")
                .hint("tools.pdf.watermark.field.opacity.hint"),
                ToolField::new("color", FieldKind::Text, "tools.pdf.watermark.field.color")
                    .default_value("#808080")
                    .placeholder("tools.pdf.watermark.field.color.placeholder"),
                ToolField::new("pages", FieldKind::Text, "tools.pdf.watermark.field.pages")
                    .placeholder("tools.pdf.watermark.field.pages.placeholder")
                    .hint("tools.pdf.watermark.hint.pages"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.watermark.field.output",
                )
                .hint("tools.pdf.watermark.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let text = input.required_text("text")?;
        if text.chars().count() > 200 {
            return Err(ToolError::invalid(
                "el texto de la marca de agua no puede superar 200 caracteres",
            ));
        }
        let position = input.choice("position").unwrap_or("center");
        let size = parse_float_range(input, "size", 48.0, 8.0, 200.0)?;
        let opacity = parse_float_range(input, "opacity", 30.0, 0.0, 100.0)?;
        let color_raw = input.text("color").trim();
        let color = if color_raw.is_empty() {
            (128, 128, 128)
        } else {
            parse_hex_color(color_raw)?
        };
        // Valida la posición también cuando la página no llega a dibujarse.
        let _ = watermark_ops(text, position, size, color, 595.28, 841.89)?;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let page_map = doc.get_pages();
        let alpha = opacity / 100.0;
        let message = t("tools.pdf.watermark.progress");
        let count = selected.len();
        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            let page_id = page_map[&number];
            let (width, height) = page_size(&doc, page_id);
            add_font_resource(&mut doc, page_id, b"DuxH", "Helvetica")?;
            add_alpha_resource(&mut doc, page_id, b"DuxGS", alpha)?;
            let ops = watermark_ops(text, position, size, color, width, height)?;
            append_page_ops(&mut doc, page_id, ops)?;
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-marca")?;
        save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);
        let text_out = format!(
            "{}: {}\n{}: {}",
            t("tools.pdf.watermark.out.pages"),
            count,
            t("tools.pdf.watermark.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(t("tools.pdf.watermark.out.pages"), count.to_string())
                .detail(text)
                .hero(),
            vec![
                StatItem::new(
                    t("tools.pdf.watermark.field.position"),
                    choice_label(WATERMARK_POSITIONS, position),
                ),
                StatItem::new(t("tools.pdf.watermark.field.size"), fmt_number(size)),
                StatItem::new(t("tools.pdf.watermark.field.opacity"), fmt_number(opacity)),
                StatItem::new(
                    t("tools.pdf.watermark.field.color"),
                    format!("#{:02X}{:02X}{:02X}", color.0, color.1, color.2),
                ),
            ],
        );
        Ok(ToolOutput::mixed(Some(text_out), vec![output], None).with_view(view))
    }
}

fn parse_float_range(
    input: &ToolInput,
    key: &str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<f32, ToolError> {
    let raw = input.text(key).trim();
    if raw.is_empty() {
        return Ok(default);
    }
    let value = input.number(key)? as f32;
    if !(min..=max).contains(&value) {
        return Err(ToolError::invalid(format!(
            "el campo '{key}' debe estar entre {min} y {max}"
        )));
    }
    Ok(value)
}

// ---------------------------------------------------------------------------
// Numeración de páginas
// ---------------------------------------------------------------------------

const NUMBER_FORMATS: &[Choice] = &[
    Choice {
        value: "number",
        label_key: "tools.pdf.page_numbers.opt.number",
    },
    Choice {
        value: "number_total",
        label_key: "tools.pdf.page_numbers.opt.number_total",
    },
    Choice {
        value: "page_of",
        label_key: "tools.pdf.page_numbers.opt.page_of",
    },
];

const NUMBER_POSITIONS: &[Choice] = &[
    Choice {
        value: "bottom_center",
        label_key: "tools.pdf.page_numbers.opt.bottom_center",
    },
    Choice {
        value: "bottom_right",
        label_key: "tools.pdf.page_numbers.opt.bottom_right",
    },
    Choice {
        value: "bottom_left",
        label_key: "tools.pdf.page_numbers.opt.bottom_left",
    },
];

struct PageNumbers;

impl Tool for PageNumbers {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.page_numbers", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.page_numbers.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(NUMBER_FORMATS),
                    "tools.pdf.page_numbers.field.format",
                )
                .default_value("number"),
                ToolField::new(
                    "position",
                    FieldKind::Choice(NUMBER_POSITIONS),
                    "tools.pdf.page_numbers.field.position",
                )
                .default_value("bottom_center"),
                ToolField::new(
                    "size",
                    FieldKind::Integer,
                    "tools.pdf.page_numbers.field.size",
                )
                .default_value("10")
                .hint("tools.pdf.page_numbers.field.size.hint"),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.page_numbers.field.pages",
                )
                .placeholder("tools.pdf.page_numbers.field.pages.placeholder")
                .hint("tools.pdf.page_numbers.hint.pages"),
                ToolField::new(
                    "start",
                    FieldKind::Integer,
                    "tools.pdf.page_numbers.field.start",
                )
                .default_value("1")
                .hint("tools.pdf.page_numbers.field.start.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.page_numbers.field.output",
                )
                .hint("tools.pdf.page_numbers.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let format = input.choice("format").unwrap_or("number");
        let position = input.choice("position").unwrap_or("bottom_center");
        if !NUMBER_FORMATS.iter().any(|choice| choice.value == format) {
            return Err(ToolError::invalid(format!(
                "formato de numeración no válido: '{format}'"
            )));
        }
        if !NUMBER_POSITIONS
            .iter()
            .any(|choice| choice.value == position)
        {
            return Err(ToolError::invalid(format!(
                "posición de numeración no válida: '{position}'"
            )));
        }
        let size = parse_float_range(input, "size", 10.0, 6.0, 72.0)?;
        let start_raw = input.text("start").trim();
        let start: u32 = if start_raw.is_empty() {
            1
        } else {
            let value = input.integer("start")?;
            if !(1..=1_000_000).contains(&value) {
                return Err(ToolError::invalid(
                    "el número inicial debe ser un entero positivo (máximo 1000000)",
                ));
            }
            value as u32
        };
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let count = selected.len();
        let last_number = start + count.saturating_sub(1) as u32;
        let page_label = t("tools.pdf.page_numbers.label.page");
        let of_label = t("tools.pdf.page_numbers.label.of");
        let page_map = doc.get_pages();
        let message = t("tools.pdf.page_numbers.progress");
        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            let displayed = start + index as u32;
            let label = match format {
                "number" => displayed.to_string(),
                "number_total" => format!("{displayed}/{last_number}"),
                "page_of" => format!("{page_label} {displayed} {of_label} {last_number}"),
                _ => unreachable!("formato validado"),
            };
            let page_id = page_map[&number];
            let (width, _height) = page_size(&doc, page_id);
            let text_width = super::pdfutil::FontKind::Regular.text_width(&label, size);
            let margin = 28.0;
            let x = match position {
                "bottom_left" => margin,
                "bottom_right" => (width - margin - text_width).max(margin),
                _ => ((width - text_width) / 2.0).max(margin),
            };
            let baseline_pdf_y = 28.0;
            add_font_resource(&mut doc, page_id, b"DuxH", "Helvetica")?;
            let mut ops = Vec::new();
            super::pdfutil::push_text_ops(
                &mut ops,
                super::pdfutil::FontKind::Regular,
                size,
                x,
                baseline_pdf_y,
                (85, 85, 85),
                &label,
            );
            append_page_ops(&mut doc, page_id, ops)?;
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-numerado")?;
        save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);
        let text_out = format!(
            "{}: {}\n{}: {}",
            t("tools.pdf.page_numbers.out.pages"),
            count,
            t("tools.pdf.page_numbers.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(t("tools.pdf.page_numbers.out.pages"), count.to_string()).hero(),
            vec![
                StatItem::new(
                    t("tools.pdf.page_numbers.field.format"),
                    choice_label(NUMBER_FORMATS, format),
                ),
                StatItem::new(
                    t("tools.pdf.page_numbers.field.position"),
                    choice_label(NUMBER_POSITIONS, position),
                ),
                StatItem::new(t("tools.pdf.page_numbers.field.size"), fmt_number(size)),
                StatItem::new(t("tools.pdf.page_numbers.field.start"), start.to_string()),
            ],
        );
        Ok(ToolOutput::mixed(Some(text_out), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Proteger con contraseña (AES-128, revisión 4 de lopdf)
// ---------------------------------------------------------------------------

struct Protect;

fn seed_from_clock(extra: &str) -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9ABC_DEF0);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in extra.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    nanos ^ hash.rotate_left(17) ^ u64::from(std::process::id())
}

fn pseudo_random_bytes(seed: u64) -> [u8; 16] {
    let mut state = seed | 1;
    let mut out = [0u8; 16];
    for chunk in out.chunks_mut(8) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

impl Tool for Protect {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.protect", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.protect.field.file",
                )
                .required(),
                ToolField::new(
                    "password",
                    FieldKind::Text,
                    "tools.pdf.protect.field.password",
                )
                .required()
                .placeholder("tools.pdf.protect.field.password.placeholder")
                .hint("tools.pdf.protect.field.password.hint"),
                ToolField::new(
                    "owner_password",
                    FieldKind::Text,
                    "tools.pdf.protect.field.owner_password",
                )
                .hint("tools.pdf.protect.field.owner_password.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.protect.field.output",
                )
                .hint("tools.pdf.protect.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        require_total(&doc, &source)?;
        let password = input.text("password");
        if password.is_empty() {
            return Err(ToolError::invalid(
                "indica una contraseña para proteger el PDF",
            ));
        }
        if password.chars().count() > 128 {
            return Err(ToolError::invalid(
                "la contraseña no puede superar 128 caracteres",
            ));
        }
        let owner_raw = input.text("owner_password");
        let owner = if owner_raw.is_empty() {
            password
        } else {
            owner_raw
        };
        if owner.chars().count() > 128 {
            return Err(ToolError::invalid(
                "la contraseña de propietario no puede superar 128 caracteres",
            ));
        }
        let message = t("tools.pdf.protect.progress");
        ctx.progress(0.2, &message);
        let has_id = matches!(
            doc.trailer.get(b"ID"),
            Ok(Object::Array(items)) if items.len() == 2
        );
        if !has_id {
            let seed = seed_from_clock(password);
            let first = pseudo_random_bytes(seed);
            let second = pseudo_random_bytes(seed ^ 0x9E37_79B9_7F4A_7C15);
            doc.trailer.set(
                "ID",
                Object::Array(vec![
                    Object::String(first.to_vec(), StringFormat::Literal),
                    Object::String(second.to_vec(), StringFormat::Literal),
                ]),
            );
        }
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
        let version = EncryptionVersion::V4 {
            document: &doc,
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: owner,
            user_password: password,
            permissions: Permissions::default(),
        };
        let state = EncryptionState::try_from(version).map_err(|error| {
            ToolError::failed(format!("no se pudo preparar el cifrado: {error}"))
        })?;
        doc.encrypt(&state)
            .map_err(|error| ToolError::failed(format!("no se pudo cifrar el PDF: {error}")))?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-protegido")?;
        save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}\n{}: {}",
            t("tools.pdf.protect.out.encrypted"),
            t("tools.pdf.protect.out.output"),
            output.display()
        );
        let view = files_view(std::slice::from_ref(&output));
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}
