//! Herramientas de páginas: unir, dividir, extraer, eliminar, reordenar y rotar.

use std::collections::HashSet;

use dux_contracts::result::StatItem;
use dux_contracts::tool::{
    Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;
use lopdf::{Document, Object, ObjectId, dictionary};

use super::pdfutil::{parse_page_order, parse_page_ranges, parse_page_selection};
use super::{
    FILTER_PDF, create_output_folder, descriptor, ensure_unencrypted, file_list, files_view,
    load_pdf, read_bytes, require_total, required_path, resolve_output, resolve_output_folder,
    same_existing_file, save_document, stats_view,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Merge),
        Box::new(Split),
        Box::new(ExtractPages),
        Box::new(RemovePages),
        Box::new(ReorderPages),
        Box::new(RotatePages),
    ]
}

// ---------------------------------------------------------------------------
// Utilidades de copia de páginas
// ---------------------------------------------------------------------------

/// Busca un atributo de página heredado del árbol `/Pages`.
fn inherited_attribute(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current = page_id;
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(current) {
            return None;
        }
        let dict = doc.get_dictionary(current).ok()?;
        if let Ok(value) = dict.get(key) {
            match value {
                Object::Null => {}
                Object::Reference(id) => match doc.get_object(*id) {
                    Ok(Object::Null) | Err(_) => {}
                    Ok(_) => return Some(value.clone()),
                },
                _ => return Some(value.clone()),
            }
        }
        match dict
            .get(b"Parent")
            .ok()
            .and_then(|parent| parent.as_reference().ok())
        {
            Some(parent) => current = parent,
            None => return None,
        }
    }
}

/// Copia a cada página los atributos que heredaría del árbol de páginas.
fn materialize_pages(doc: &mut Document) {
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    for page_id in page_ids {
        let mut inherited: Vec<(&'static [u8], Object)> = Vec::new();
        for key in [
            b"MediaBox".as_slice(),
            b"CropBox".as_slice(),
            b"Resources".as_slice(),
            b"Rotate".as_slice(),
        ] {
            if let Some(value) = inherited_attribute(doc, page_id, key) {
                inherited.push((key, value));
            }
        }
        if let Ok(page) = doc
            .get_object_mut(page_id)
            .and_then(|object| object.as_dict_mut())
        {
            for (key, value) in inherited {
                page.set(key, value);
            }
            if !page.has(b"MediaBox") {
                page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
            }
        }
    }
}

/// Construye un PDF nuevo con las páginas indicadas (1-based) en ese orden.
fn build_from_pages(source: &Document, page_numbers: &[u32]) -> Result<Document, ToolError> {
    if page_numbers.is_empty() {
        return Err(ToolError::invalid("no se seleccionó ninguna página"));
    }
    let mut src = source.clone();
    materialize_pages(&mut src);
    // IDs desplazados para no chocar con el árbol nuevo del destino.
    src.renumber_objects_with(10);
    let pages = src.get_pages();
    let mut selected = Vec::with_capacity(page_numbers.len());
    for &number in page_numbers {
        let id = pages
            .get(&number)
            .copied()
            .ok_or_else(|| ToolError::invalid(format!("la página {number} no existe en el PDF")))?;
        selected.push(id);
    }
    let mut doc = Document::with_version("1.5");
    doc.max_id = src.max_id;
    for (id, object) in src.objects {
        doc.objects.insert(id, object);
    }
    let pages_id = doc.new_object_id();
    for &page_id in &selected {
        if let Ok(page) = doc
            .get_object_mut(page_id)
            .and_then(|object| object.as_dict_mut())
        {
            page.set("Parent", Object::Reference(pages_id));
        }
    }
    let root = dictionary! {
        "Type" => "Pages",
        "Kids" => selected.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>(),
        "Count" => selected.len() as i64,
    };
    doc.objects.insert(pages_id, Object::Dictionary(root));
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.prune_objects();
    doc.renumber_objects();
    Ok(doc)
}

/// Une varios documentos en uno solo, en el orden dado.
fn merge_documents(sources: Vec<Document>) -> Result<Document, ToolError> {
    let mut doc = Document::with_version("1.5");
    let mut page_ids: Vec<ObjectId> = Vec::new();
    let mut next_id = 10u32;
    for mut source in sources {
        materialize_pages(&mut source);
        source.renumber_objects_with(next_id);
        next_id = source.max_id + 1;
        let source_pages: Vec<ObjectId> = source.get_pages().into_values().collect();
        doc.max_id = doc.max_id.max(source.max_id);
        for (id, object) in source.objects {
            doc.objects.insert(id, object);
        }
        page_ids.extend(source_pages);
    }
    if page_ids.is_empty() {
        return Err(ToolError::invalid("los PDF de entrada no tienen páginas"));
    }
    let pages_id = doc.new_object_id();
    for &page_id in &page_ids {
        if let Ok(page) = doc
            .get_object_mut(page_id)
            .and_then(|object| object.as_dict_mut())
        {
            page.set("Parent", Object::Reference(pages_id));
        }
    }
    let root = dictionary! {
        "Type" => "Pages",
        "Kids" => page_ids.iter().map(|id| Object::Reference(*id)).collect::<Vec<_>>(),
        "Count" => page_ids.len() as i64,
    };
    doc.objects.insert(pages_id, Object::Dictionary(root));
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.prune_objects();
    doc.renumber_objects();
    Ok(doc)
}

/// Valida que un archivo de salida no sea ninguna de las entradas.
fn ensure_output_is_new(
    output: &std::path::Path,
    inputs: &[std::path::PathBuf],
) -> Result<(), ToolError> {
    if inputs.iter().any(|input| same_existing_file(input, output)) {
        return Err(ToolError::invalid(
            "la salida no puede ser uno de los archivos de entrada",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Unir PDF
// ---------------------------------------------------------------------------

struct Merge;

impl Tool for Merge {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.merge", || {
            vec![
                ToolField::new(
                    "files",
                    FieldKind::Files(FILTER_PDF),
                    "tools.pdf.merge.field.files",
                )
                .required()
                .hint("tools.pdf.merge.field.files.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.merge.field.output",
                )
                .hint("tools.pdf.merge.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let paths = file_list(input, "files");
        if paths.len() < 2 {
            return Err(ToolError::invalid(
                "selecciona al menos dos archivos PDF para unir",
            ));
        }
        let output = resolve_output(&paths[0], input.text("output"), "pdf", "-unido")?;
        ensure_output_is_new(&output, &paths)?;
        let total = paths.len();
        let message = t("tools.pdf.merge.progress");
        let mut sources = Vec::with_capacity(total);
        for (index, path) in paths.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / total as f32, &message);
            read_bytes(path)?;
            let doc = load_pdf(path)?;
            if doc.is_encrypted() {
                return Err(ToolError::failed(format!(
                    "'{}' está protegido con contraseña; no se puede unir sin desbloquearlo",
                    path.display()
                )));
            }
            sources.push(doc);
        }
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let mut merged = merge_documents(sources)?;
        let pages = merged.get_pages().len();
        let bytes = save_document(&mut merged, &output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.pdf.merge.out.files"),
            total,
            t("tools.pdf.merge.out.pages"),
            pages,
            t("tools.pdf.merge.out.output"),
            output.display()
        );
        let _ = bytes;
        let output_name = output
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| output.display().to_string());
        let view = stats_view(
            StatItem::new(t("tools.pdf.merge.out.pages"), pages.to_string()).hero(),
            vec![
                StatItem::new(t("tools.pdf.merge.out.files"), total.to_string()),
                StatItem::new(t("tools.pdf.merge.out.output"), output_name),
            ],
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Dividir PDF
// ---------------------------------------------------------------------------

struct Split;

impl Tool for Split {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.split", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.split.field.file",
                )
                .required(),
                ToolField::new("ranges", FieldKind::Text, "tools.pdf.split.field.ranges")
                    .hint("tools.pdf.split.hint.ranges")
                    .placeholder("tools.pdf.split.field.ranges.placeholder"),
                ToolField::new("every", FieldKind::Integer, "tools.pdf.split.field.every")
                    .hint("tools.pdf.split.field.every.hint")
                    .placeholder("tools.pdf.split.field.every.placeholder"),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.pdf.split.field.output_folder",
                )
                .hint("tools.pdf.split.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let ranges_raw = input.text("ranges").trim();
        let every_raw = input.text("every").trim();
        if !ranges_raw.is_empty() && !every_raw.is_empty() {
            return Err(ToolError::invalid(
                "indica rangos de páginas o 'cada N páginas', no ambos",
            ));
        }
        if ranges_raw.is_empty() && every_raw.is_empty() {
            return Err(ToolError::invalid(
                "indica los rangos de páginas (ej. 1-3,5) o cada cuántas páginas dividir",
            ));
        }
        let mut parts: Vec<(String, Vec<u32>)> = Vec::new();
        if !ranges_raw.is_empty() {
            let ranges = parse_page_ranges(ranges_raw, total)?;
            for range in ranges {
                let label = if range.start == range.end {
                    range.start.to_string()
                } else {
                    format!("{}-{}", range.start, range.end)
                };
                let pages: Vec<u32> = (range.start..=range.end).collect();
                parts.push((label, pages));
            }
        } else {
            let every = input.integer("every")?;
            if every <= 0 || every > 1_000_000 {
                return Err(ToolError::invalid(
                    "'cada N páginas' debe ser un número entero mayor que 0",
                ));
            }
            let every = every as u32;
            let mut start = 1u32;
            while start <= total {
                let end = (start + every - 1).min(total);
                let label = if start == end {
                    start.to_string()
                } else {
                    format!("{start}-{end}")
                };
                parts.push((label, (start..=end).collect()));
                start = end + 1;
            }
        }
        let folder = resolve_output_folder(&source, input.text("output_folder"), "-partes");
        create_output_folder(&folder)?;
        let stem = source
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| "documento".to_string());
        let message = t("tools.pdf.split.progress");
        let total_parts = parts.len();
        let mut files = Vec::with_capacity(total_parts);
        let mut lines = Vec::with_capacity(total_parts);
        let result = (|| -> Result<(), ToolError> {
            for (index, (label, pages)) in parts.iter().enumerate() {
                if ctx.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                ctx.progress(index as f32 / total_parts.max(1) as f32, &message);
                let mut part = build_from_pages(&doc, pages)?;
                let name = format!("{stem}-parte-{:02}.pdf", index + 1);
                let path = folder.join(&name);
                save_document(&mut part, &path)?;
                files.push(path);
                lines.push(format!("{name}: {label}"));
            }
            Ok(())
        })();
        if let Err(error) = result {
            for path in &files {
                let _ = std::fs::remove_file(path);
            }
            return Err(error);
        }
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}\n{}",
            t("tools.pdf.split.out.parts"),
            files.len(),
            t("tools.pdf.split.out.folder"),
            folder.display(),
            lines.join("\n")
        );
        let view = files_view(&files);
        Ok(ToolOutput::mixed(Some(text), files, Some(folder)).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Extraer páginas
// ---------------------------------------------------------------------------

struct ExtractPages;

impl Tool for ExtractPages {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.extract_pages", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.extract_pages.field.file",
                )
                .required(),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.extract_pages.field.pages",
                )
                .required()
                .placeholder("tools.pdf.extract_pages.field.pages.placeholder")
                .hint("tools.pdf.extract_pages.hint.pages"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.extract_pages.field.output",
                )
                .hint("tools.pdf.extract_pages.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let pages = parse_page_selection(input.text("pages"), total, false)?;
        let output = resolve_output(&source, input.text("output"), "pdf", "-paginas")?;
        let message = t("tools.pdf.extract_pages.progress");
        ctx.progress(0.2, &message);
        let mut result = build_from_pages(&doc, &pages)?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        save_document(&mut result, &output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.pdf.extract_pages.out.pages"),
            pages.len(),
            t("tools.pdf.extract_pages.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(
                t("tools.pdf.extract_pages.out.pages"),
                pages.len().to_string(),
            )
            .hero(),
            Vec::new(),
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Eliminar páginas
// ---------------------------------------------------------------------------

struct RemovePages;

impl Tool for RemovePages {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.remove_pages", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.remove_pages.field.file",
                )
                .required(),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.remove_pages.field.pages",
                )
                .required()
                .placeholder("tools.pdf.remove_pages.field.pages.placeholder")
                .hint("tools.pdf.remove_pages.hint.pages"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.remove_pages.field.output",
                )
                .hint("tools.pdf.remove_pages.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let removed = parse_page_selection(input.text("pages"), total, false)?;
        if removed.len() >= total as usize {
            return Err(ToolError::invalid(
                "no se pueden eliminar todas las páginas del PDF",
            ));
        }
        let removed_set: HashSet<u32> = removed.iter().copied().collect();
        let kept: Vec<u32> = (1..=total)
            .filter(|page| !removed_set.contains(page))
            .collect();
        let output = resolve_output(&source, input.text("output"), "pdf", "-sin-paginas")?;
        let mut result = build_from_pages(&doc, &kept)?;
        save_document(&mut result, &output)?;
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.pdf.remove_pages.out.removed"),
            removed.len(),
            t("tools.pdf.remove_pages.out.pages"),
            kept.len(),
            t("tools.pdf.remove_pages.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(
                t("tools.pdf.remove_pages.out.pages"),
                kept.len().to_string(),
            )
            .hero(),
            vec![StatItem::new(
                t("tools.pdf.remove_pages.out.removed"),
                removed.len().to_string(),
            )],
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Reordenar páginas
// ---------------------------------------------------------------------------

struct ReorderPages;

impl Tool for ReorderPages {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.reorder_pages", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.reorder_pages.field.file",
                )
                .required(),
                ToolField::new(
                    "order",
                    FieldKind::Text,
                    "tools.pdf.reorder_pages.field.order",
                )
                .required()
                .placeholder("tools.pdf.reorder_pages.field.order.placeholder")
                .hint("tools.pdf.reorder_pages.hint.order"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.reorder_pages.field.output",
                )
                .hint("tools.pdf.reorder_pages.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let order = parse_page_order(input.text("order"), total)?;
        let output = resolve_output(&source, input.text("output"), "pdf", "-reordenado")?;
        let mut result = build_from_pages(&doc, &order)?;
        save_document(&mut result, &output)?;
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.pdf.reorder_pages.out.pages"),
            result.get_pages().len(),
            t("tools.pdf.reorder_pages.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(
                t("tools.pdf.reorder_pages.out.pages"),
                result.get_pages().len().to_string(),
            )
            .hero(),
            Vec::new(),
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Rotar páginas
// ---------------------------------------------------------------------------

const ROTATE_CHOICES: &[Choice] = &[
    Choice {
        value: "90",
        label_key: "tools.pdf.rotate_pages.opt.90",
    },
    Choice {
        value: "180",
        label_key: "tools.pdf.rotate_pages.opt.180",
    },
    Choice {
        value: "270",
        label_key: "tools.pdf.rotate_pages.opt.270",
    },
];

struct RotatePages;

impl Tool for RotatePages {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.rotate_pages", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.rotate_pages.field.file",
                )
                .required(),
                ToolField::new(
                    "angle",
                    FieldKind::Choice(ROTATE_CHOICES),
                    "tools.pdf.rotate_pages.field.angle",
                )
                .default_value("90"),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.rotate_pages.field.pages",
                )
                .placeholder("tools.pdf.rotate_pages.field.pages.placeholder")
                .hint("tools.pdf.rotate_pages.field.pages.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.rotate_pages.field.output",
                )
                .hint("tools.pdf.rotate_pages.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let angle: i64 = match input.choice("angle").unwrap_or("90") {
            "90" => 90,
            "180" => 180,
            "270" => 270,
            other => {
                return Err(ToolError::invalid(format!(
                    "ángulo de rotación no válido: '{other}'"
                )));
            }
        };
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let page_map = doc.get_pages();
        let message = t("tools.pdf.rotate_pages.progress");
        let count = selected.len();
        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            let page_id = page_map[&number];
            let page = doc
                .get_object_mut(page_id)
                .and_then(|object| object.as_dict_mut())
                .map_err(|error| {
                    ToolError::failed(format!("no se pudo leer la página {number}: {error}"))
                })?;
            let current = page
                .get(b"Rotate")
                .ok()
                .and_then(|value| value.as_i64().ok())
                .unwrap_or(0);
            let next = (current + angle).rem_euclid(360);
            page.set("Rotate", next);
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-rotado")?;
        save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.pdf.rotate_pages.out.pages"),
            selected.len(),
            t("tools.pdf.rotate_pages.out.angle"),
            angle,
            t("tools.pdf.rotate_pages.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(
                t("tools.pdf.rotate_pages.out.pages"),
                selected.len().to_string(),
            )
            .hero(),
            vec![StatItem::new(t("tools.pdf.rotate_pages.out.angle"), angle.to_string()).unit("°")],
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}
