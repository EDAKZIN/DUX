//! Recorte de márgenes de un PDF mediante `/CropBox` por página.
//!
//! Los márgenes se indican en milímetros y se descuentan en el sistema de coordenadas de
//! la página (origen inferior izquierdo), sin permutar ejes por `/Rotate`: igual que en
//! iLovePDF, el área visible de cada página se reduce con los márgenes tal como se indican.

use std::collections::HashSet;

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use lopdf::{Document, Object, ObjectId};

use super::pdfutil::parse_page_selection;
use super::{
    FILTER_PDF, descriptor, ensure_unencrypted, load_pdf, require_total, required_path,
    resolve_output, save_document, stats_view,
};

const MM_TO_PT: f64 = 72.0 / 25.4;
/// Lado mínimo visible (puntos) para considerar válido el recorte.
const MIN_SIDE_PT: f64 = 20.0;
/// Tamaño por defecto si la página no declara `/MediaBox` (carta de EE. UU.).
const DEFAULT_BOX: [f64; 4] = [0.0, 0.0, 612.0, 792.0];

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(CropPdf)]
}

/// Rectángulo en coordenadas de página con origen inferior izquierdo.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl Rect {
    fn new(a: f64, b: f64, c: f64, d: f64) -> Self {
        Self {
            x1: a.min(c),
            y1: b.min(d),
            x2: a.max(c),
            y2: b.max(d),
        }
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let x1 = self.x1.max(other.x1);
        let y1 = self.y1.max(other.y1);
        let x2 = self.x2.min(other.x2);
        let y2 = self.y2.min(other.y2);
        (x2 > x1 && y2 > y1).then_some(Self { x1, y1, x2, y2 })
    }

    fn width(self) -> f64 {
        self.x2 - self.x1
    }

    fn height(self) -> f64 {
        self.y2 - self.y1
    }
}

fn object_number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(value) => Some(*value as f64),
        Object::Real(value) => Some(*value),
        _ => None,
    }
}

fn resolve<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    match object {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

/// Busca un rectángulo (`/MediaBox` o `/CropBox`) en la página o en sus ancestros.
fn inherited_rect(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<Rect> {
    let mut current = Some(page_id);
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(value) = dict.get(key)
            && let Some(array) = resolve(doc, value).and_then(|value| value.as_array().ok())
            && array.len() >= 4
            && let (Some(a), Some(b), Some(c), Some(d)) = (
                object_number(resolve(doc, &array[0])?),
                object_number(resolve(doc, &array[1])?),
                object_number(resolve(doc, &array[2])?),
                object_number(resolve(doc, &array[3])?),
            )
        {
            return Some(Rect::new(a, b, c, d));
        }
        current = dict
            .get(b"Parent")
            .ok()
            .and_then(|parent| parent.as_reference().ok());
    }
    None
}

/// Rectángulos efectivos de una página: (`MediaBox`, `CropBox` actual dentro del anterior).
fn page_boxes(doc: &Document, page_id: ObjectId) -> (Rect, Rect) {
    let [a, b, c, d] = DEFAULT_BOX;
    let media = inherited_rect(doc, page_id, b"MediaBox").unwrap_or(Rect::new(a, b, c, d));
    let current = inherited_rect(doc, page_id, b"CropBox")
        .and_then(|crop| crop.intersect(media))
        .unwrap_or(media);
    (media, current)
}

/// Margen en milímetros (vacío = 0); rechaza valores negativos.
fn margin_mm(input: &ToolInput, key: &'static str) -> Result<f64, ToolError> {
    let raw = input.text(key).trim();
    let value = if raw.is_empty() {
        0.0
    } else {
        input.number(key)?
    };
    if value < 0.0 {
        return Err(ToolError::invalid("los márgenes no pueden ser negativos"));
    }
    Ok(value)
}

fn format_mm(value: f64) -> String {
    let text = format!("{value:.1}");
    text.trim_end_matches(".0").to_string()
}

fn size_label(width_pt: f64, height_pt: f64) -> String {
    let width_mm = width_pt * 25.4 / 72.0;
    let height_mm = height_pt * 25.4 / 72.0;
    format!("{} × {} mm", format_mm(width_mm), format_mm(height_mm))
}

fn rounded(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

struct CropPdf;

impl Tool for CropPdf {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.crop", || {
            let margin = |key: &'static str, label_key: &'static str| {
                ToolField::new(key, FieldKind::Number, label_key).default_value("0")
            };
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.crop.field.file",
                )
                .required(),
                margin("top", "tools.pdf.crop.field.top"),
                margin("bottom", "tools.pdf.crop.field.bottom"),
                margin("left", "tools.pdf.crop.field.left"),
                margin("right", "tools.pdf.crop.field.right"),
                ToolField::new("pages", FieldKind::Text, "tools.pdf.crop.field.pages")
                    .placeholder("tools.pdf.crop.field.pages.placeholder")
                    .hint("tools.pdf.crop.field.pages.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.crop.field.output",
                )
                .hint("tools.pdf.crop.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let top = margin_mm(input, "top")? * MM_TO_PT;
        let bottom = margin_mm(input, "bottom")? * MM_TO_PT;
        let left = margin_mm(input, "left")? * MM_TO_PT;
        let right = margin_mm(input, "right")? * MM_TO_PT;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let message = t("tools.pdf.crop.progress");
        let page_map = doc.get_pages();
        let count = selected.len();
        let mut first_before: Option<(f64, f64)> = None;
        let mut first_after: Option<(f64, f64)> = None;

        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            let page_id = page_map
                .get(&number)
                .copied()
                .ok_or_else(|| ToolError::invalid(format!("la página {number} no existe")))?;
            let (_media, current) = page_boxes(&doc, page_id);
            if first_before.is_none() {
                first_before = Some((current.width(), current.height()));
            }
            let inner = Rect {
                x1: current.x1 + left,
                y1: current.y1 + bottom,
                x2: current.x2 - right,
                y2: current.y2 - top,
            };
            let Some(cropped) = current.intersect(inner) else {
                return Err(ToolError::invalid(format!(
                    "Los márgenes dejan vacía la página {number}."
                )));
            };
            if cropped.width() < MIN_SIDE_PT || cropped.height() < MIN_SIDE_PT {
                return Err(ToolError::invalid(format!(
                    "Los márgenes dejan vacía la página {number} (el área visible sería menor de {} pt).",
                    MIN_SIDE_PT as u32
                )));
            }
            if first_after.is_none() {
                first_after = Some((cropped.width(), cropped.height()));
            }
            let page = doc
                .get_object_mut(page_id)
                .and_then(|object| object.as_dict_mut())
                .map_err(|error| {
                    ToolError::failed(format!("no se pudo editar la página {number}: {error}"))
                })?;
            page.set(
                "CropBox",
                Object::Array(vec![
                    Object::Real(rounded(cropped.x1)),
                    Object::Real(rounded(cropped.y1)),
                    Object::Real(rounded(cropped.x2)),
                    Object::Real(rounded(cropped.y2)),
                ]),
            );
        }

        let output = resolve_output(&source, input.text("output"), "pdf", "-recortado")?;
        save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);

        let (before_w, before_h) = first_before.unwrap_or((0.0, 0.0));
        let (after_w, after_h) = first_after.unwrap_or((0.0, 0.0));
        let before_label = size_label(before_w, before_h);
        let after_label = size_label(after_w, after_h);
        let pages_label = t("tools.pdf.crop.out.pages");
        let before_key = t("tools.pdf.crop.out.before");
        let after_key = t("tools.pdf.crop.out.after");
        let output_label = t("tools.pdf.crop.out.output");
        let text = format!(
            "{pages_label}: {count} · {before_key}: {before_label} · {after_key}: {after_label} · {output_label}: {}",
            output.display()
        );
        let view = stats_view(
            StatItem::new(&pages_label, count.to_string()).hero(),
            vec![
                StatItem::new(&before_key, before_label),
                StatItem::new(&after_key, after_label),
            ],
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}
