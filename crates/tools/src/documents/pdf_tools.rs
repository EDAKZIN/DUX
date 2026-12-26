//! Herramientas PDF sobre documentos: comprimir, PDF a Word, PDF a imágenes,
//! extracción de texto y metadatos.

use std::fs;
use std::path::{Path, PathBuf};

use dux_contracts::result::{
    CodeView, KeyValueGroup, KeyValueRow, KeyValuesView, ResultView, StatItem,
};
use dux_contracts::tool::{
    Choice, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::format::human_bytes;
use dux_core::i18n::t;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use lopdf::{Document, Object, ObjectId, SaveOptions};

use super::docxutil;
use super::layout;
use super::pdfium;
use super::pdfutil::{
    A4_HEIGHT, A4_WIDTH, decode_pdf_string, parse_page_selection, pdf_text_object,
};
use super::{
    FILTER_DOCX, FILTER_MD, FILTER_PDF, create_output_folder, descriptor, ensure_unencrypted,
    files_view, load_pdf, read_bytes, require_total, required_path, resolve_output,
    resolve_output_folder, save_document, stats_view, write_bytes,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(Compress),
        Box::new(PdfToWord),
        Box::new(PdfToMarkdown),
        Box::new(PdfToImages),
        Box::new(ExtractText),
        Box::new(Metadata),
        Box::new(StripMetadata),
    ]
}

// ---------------------------------------------------------------------------
// Comprimir PDF
// ---------------------------------------------------------------------------

struct Compress;

impl Tool for Compress {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.compress", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.compress.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.compress.field.output",
                )
                .hint("tools.pdf.compress.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let original = read_bytes(&source)?;
        let mut doc = Document::load_mem(&original).map_err(|error| {
            ToolError::invalid(format!(
                "'{}' no es un PDF válido: {error}",
                source.display()
            ))
        })?;
        ensure_unencrypted(&doc, &source)?;
        require_total(&doc, &source)?;
        let message = t("tools.pdf.compress.progress");
        ctx.progress(0.2, &message);
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        // Descomprime solo streams Flate para volver a comprimirlos con nivel 9.
        for object in doc.objects.values_mut() {
            if let Object::Stream(stream) = object {
                let only_flate = match stream.dict.get(b"Filter") {
                    Ok(Object::Name(name)) => name.as_slice() == b"FlateDecode",
                    Ok(Object::Array(items)) => {
                        items.len() == 1
                            && matches!(
                                items.first(),
                                Some(Object::Name(name)) if name.as_slice() == b"FlateDecode"
                            )
                    }
                    _ => false,
                };
                if only_flate {
                    let _ = stream.decompress();
                }
            }
        }
        doc.compress();
        doc.prune_objects();
        doc.delete_zero_length_streams();
        doc.prune_objects();
        doc.renumber_objects();
        let options = SaveOptions::builder()
            .use_object_streams(true)
            .use_xref_streams(true)
            .compression_level(9)
            .build();
        let mut optimized = Vec::new();
        doc.save_with_options(&mut optimized, options)
            .map_err(|error| {
                ToolError::failed(format!("no se pudo preparar el PDF optimizado: {error}"))
            })?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-comprimido")?;
        let before = original.len();
        // Si el resultado no mejora, conservar el original (el archivo final nunca crece).
        let (bytes, after) = if optimized.len() <= before {
            let len = optimized.len();
            (optimized, len)
        } else {
            (original, before)
        };
        write_bytes(&output, &bytes)?;
        ctx.progress(1.0, &message);
        let saved = before.saturating_sub(after);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}\n{}: {}",
            t("tools.pdf.compress.out.before"),
            human_bytes(before as u64),
            t("tools.pdf.compress.out.after"),
            human_bytes(after as u64),
            t("tools.pdf.compress.out.saved"),
            human_bytes(saved as u64),
            t("tools.pdf.compress.out.output"),
            output.display()
        );
        let view = if before > 0 {
            let percent = saved as f64 * 100.0 / before as f64;
            let percent_text = if (percent - percent.round()).abs() < 0.05 {
                format!("{:.0}", percent.round())
            } else {
                format!("{percent:.1}")
            };
            stats_view(
                StatItem::new(t("tools.pdf.compress.out.saved"), percent_text)
                    .unit("%")
                    .detail(human_bytes(saved as u64))
                    .hero(),
                vec![
                    StatItem::new(
                        t("tools.pdf.compress.out.before"),
                        human_bytes(before as u64),
                    ),
                    StatItem::new(t("tools.pdf.compress.out.after"), human_bytes(after as u64)),
                ],
            )
        } else {
            files_view(std::slice::from_ref(&output))
        };
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Convertir PDF a Word (DOCX editable con el analizador de layout)
// ---------------------------------------------------------------------------

/// Carga y valida un PDF de entrada (lectura, no cifrado y con páginas).
pub(crate) fn load_pdf_bytes(source: &Path) -> Result<(Vec<u8>, Document, u32), ToolError> {
    let bytes = read_bytes(source)?;
    let doc = Document::load_mem(&bytes).map_err(|error| {
        ToolError::invalid(format!(
            "'{}' no es un PDF válido: {error}",
            source.display()
        ))
    })?;
    ensure_unencrypted(&doc, source)?;
    let total = require_total(&doc, source)?;
    Ok((bytes, doc, total))
}

/// Analiza las páginas seleccionadas notificando el avance con el mensaje dado.
pub(crate) fn analyze_selected(
    bytes: &[u8],
    selected: &[u32],
    message: &str,
    ctx: &dyn ToolRunContext,
) -> Result<Vec<layout::PageLayout>, ToolError> {
    layout::analyze(bytes, selected, |index, total| {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        ctx.progress(index as f32 / total.max(1) as f32, message);
        Ok(())
    })
}

fn word_page_size(pages: &[layout::PageLayout]) -> (f32, f32) {
    pages
        .first()
        .map(|page| (page.width, page.height))
        .unwrap_or((A4_WIDTH, A4_HEIGHT))
}

fn summary_line(parts: &[(&str, String)]) -> String {
    parts
        .iter()
        .map(|(label, value)| format!("{label}: {value}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

struct PdfToWord;

impl Tool for PdfToWord {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.pdf_to_word", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.pdf_to_word.field.file",
                )
                .required(),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.pdf_to_word.field.pages",
                )
                .placeholder("tools.pdf.pdf_to_word.field.pages.placeholder")
                .hint("tools.pdf.pdf_to_word.field.pages.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_DOCX),
                    "tools.pdf.pdf_to_word.field.output",
                )
                .hint("tools.pdf.pdf_to_word.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let (bytes, _doc, total) = load_pdf_bytes(&source)?;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let message = t("tools.pdf.pdf_to_word.progress");
        let pages = analyze_selected(&bytes, &selected, &message, ctx)?;
        let blocks = layout::join_pages(&pages);
        let output = resolve_output(&source, input.text("output"), "docx", "-convertido")?;
        docxutil::write_docx_blocks(&output, &blocks, word_page_size(&pages))?;
        ctx.progress(1.0, &message);
        let stats = layout::count_stats(&pages);
        let pages_label = t("tools.pdf.pdf_to_word.out.pages");
        let headings_label = t("tools.pdf.pdf_to_word.out.headings");
        let tables_label = t("tools.pdf.pdf_to_word.out.tables");
        let images_label = t("tools.pdf.pdf_to_word.out.images");
        let output_label = t("tools.pdf.pdf_to_word.out.output");
        let mut text = summary_line(&[
            (&pages_label, stats.pages.to_string()),
            (&headings_label, stats.headings.to_string()),
            (&tables_label, stats.tables.to_string()),
            (&images_label, stats.images.to_string()),
            (&output_label, output.display().to_string()),
        ]);
        let mut extras = vec![
            StatItem::new(&headings_label, stats.headings.to_string()),
            StatItem::new(&tables_label, stats.tables.to_string()),
            StatItem::new(&images_label, stats.images.to_string()),
        ];
        if stats.scanned > 0 {
            let scanned_label = t("tools.pdf.pdf_to_word.out.scanned");
            text.push('\n');
            text.push_str(&format!("{scanned_label}: {}", stats.scanned));
            extras.push(StatItem::new(scanned_label, stats.scanned.to_string()));
        }
        let view = stats_view(
            StatItem::new(pages_label, stats.pages.to_string()).hero(),
            extras,
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Convertir PDF a Markdown
// ---------------------------------------------------------------------------

struct PdfToMarkdown;

impl Tool for PdfToMarkdown {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.pdf_to_markdown", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.pdf_to_markdown.field.file",
                )
                .required(),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.pdf_to_markdown.field.pages",
                )
                .placeholder("tools.pdf.pdf_to_markdown.field.pages.placeholder")
                .hint("tools.pdf.pdf_to_markdown.field.pages.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_MD),
                    "tools.pdf.pdf_to_markdown.field.output",
                )
                .hint("tools.pdf.pdf_to_markdown.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let (bytes, _doc, total) = load_pdf_bytes(&source)?;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let message = t("tools.pdf.pdf_to_markdown.progress");
        let pages = analyze_selected(&bytes, &selected, &message, ctx)?;
        let blocks = layout::join_pages(&pages);
        let output = resolve_output(&source, input.text("output"), "md", "-convertido")?;
        let stem = output
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.is_empty())
            .unwrap_or_else(|| "documento".to_string());
        let folder_name = format!("{stem}_files");
        let (markdown, images) = layout::blocks_to_markdown(&blocks, &folder_name);
        write_bytes(&output, format!("{}\n", markdown.trim_end()).as_bytes())?;
        let mut files: Vec<PathBuf> = vec![output.clone()];
        let mut image_folder: Option<PathBuf> = None;
        if !images.is_empty() {
            let parent = output
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let folder = parent.join(&folder_name);
            create_output_folder(&folder)?;
            for image in &images {
                let path = folder.join(&image.name);
                write_bytes(&path, &image.bytes)?;
                files.push(path);
            }
            image_folder = Some(folder);
        }
        ctx.progress(1.0, &message);
        let stats = layout::count_stats(&pages);
        let pages_label = t("tools.pdf.pdf_to_markdown.out.pages");
        let headings_label = t("tools.pdf.pdf_to_markdown.out.headings");
        let lists_label = t("tools.pdf.pdf_to_markdown.out.lists");
        let tables_label = t("tools.pdf.pdf_to_markdown.out.tables");
        let output_label = t("tools.pdf.pdf_to_markdown.out.output");
        let text = summary_line(&[
            (&pages_label, stats.pages.to_string()),
            (&headings_label, stats.headings.to_string()),
            (&lists_label, stats.lists.to_string()),
            (&tables_label, stats.tables.to_string()),
            (&output_label, output.display().to_string()),
        ]);
        let view = files_view(&files);
        Ok(ToolOutput::mixed(Some(text), files, image_folder).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Convertir PDF a imágenes (PDFium)
// ---------------------------------------------------------------------------

const IMAGE_FORMATS: &[Choice] = &[
    Choice {
        value: "png",
        label_key: "tools.pdf.pdf_to_images.opt.png",
    },
    Choice {
        value: "jpg",
        label_key: "tools.pdf.pdf_to_images.opt.jpg",
    },
];

const IMAGE_DPIS: &[Choice] = &[
    Choice {
        value: "72",
        label_key: "tools.pdf.pdf_to_images.opt.72",
    },
    Choice {
        value: "150",
        label_key: "tools.pdf.pdf_to_images.opt.150",
    },
    Choice {
        value: "300",
        label_key: "tools.pdf.pdf_to_images.opt.300",
    },
];

struct PdfToImages;

impl Tool for PdfToImages {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.pdf_to_images", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.pdf_to_images.field.file",
                )
                .required(),
                ToolField::new(
                    "format",
                    FieldKind::Choice(IMAGE_FORMATS),
                    "tools.pdf.pdf_to_images.field.format",
                )
                .default_value("png"),
                ToolField::new(
                    "dpi",
                    FieldKind::Choice(IMAGE_DPIS),
                    "tools.pdf.pdf_to_images.field.dpi",
                )
                .default_value("150"),
                ToolField::new(
                    "quality",
                    FieldKind::Number,
                    "tools.pdf.pdf_to_images.field.quality",
                )
                .default_value("85")
                .hint("tools.pdf.pdf_to_images.field.quality.hint"),
                ToolField::new(
                    "pages",
                    FieldKind::Text,
                    "tools.pdf.pdf_to_images.field.pages",
                )
                .placeholder("tools.pdf.pdf_to_images.field.pages.placeholder")
                .hint("tools.pdf.pdf_to_images.field.pages.hint"),
                ToolField::new(
                    "output_folder",
                    FieldKind::Folder,
                    "tools.pdf.pdf_to_images.field.output_folder",
                )
                .hint("tools.pdf.pdf_to_images.field.output_folder.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let bytes = read_bytes(&source)?;
        let doc = Document::load_mem(&bytes).map_err(|error| {
            ToolError::invalid(format!(
                "'{}' no es un PDF válido: {error}",
                source.display()
            ))
        })?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let format = match input.choice("format").unwrap_or("png") {
            "png" => "png",
            "jpg" => "jpg",
            other => {
                return Err(ToolError::invalid(format!(
                    "formato de imagen no válido: '{other}' (usa png o jpg)"
                )));
            }
        };
        let dpi: u32 = match input.choice("dpi").unwrap_or("150") {
            "72" => 72,
            "150" => 150,
            "300" => 300,
            other => {
                return Err(ToolError::invalid(format!(
                    "DPI no válido: '{other}' (usa 72, 150 o 300)"
                )));
            }
        };
        let quality_raw = input.text("quality").trim();
        let quality: u8 = if quality_raw.is_empty() {
            85
        } else {
            let value = input.number("quality")?;
            if !(1.0..=100.0).contains(&value) {
                return Err(ToolError::invalid(
                    "la calidad JPG debe estar entre 1 y 100",
                ));
            }
            value.round() as u8
        };
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let folder = resolve_output_folder(&source, input.text("output_folder"), "-paginas");
        create_output_folder(&folder)?;
        let message = t("tools.pdf.pdf_to_images.progress");
        let rendered = pdfium::render_pages(&bytes, &selected, dpi, |index, count| {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            Ok(())
        })?;
        let mut files = Vec::with_capacity(rendered.len());
        let result = (|| -> Result<(), ToolError> {
            for (number, image) in rendered {
                if ctx.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                let mut out = Vec::new();
                if format == "png" {
                    let encoder = PngEncoder::new(&mut out);
                    encoder
                        .write_image(
                            image.as_raw(),
                            image.width(),
                            image.height(),
                            ExtendedColorType::Rgb8,
                        )
                        .map_err(|error| {
                            ToolError::failed(format!(
                                "no se pudo codificar la página {number} como PNG: {error}"
                            ))
                        })?;
                } else {
                    let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
                    encoder.encode_image(&image).map_err(|error| {
                        ToolError::failed(format!(
                            "no se pudo codificar la página {number} como JPG: {error}"
                        ))
                    })?;
                }
                let name = format!("pagina-{number:03}.{format}");
                let path = folder.join(name);
                write_bytes(&path, &out)?;
                files.push(path);
            }
            Ok(())
        })();
        if let Err(error) = result {
            for path in &files {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.pdf.pdf_to_images.out.pages"),
            files.len(),
            t("tools.pdf.pdf_to_images.out.dpi"),
            dpi,
            t("tools.pdf.pdf_to_images.out.folder"),
            folder.display()
        );
        let view = files_view(&files);
        Ok(ToolOutput::mixed(Some(text), files, Some(folder)).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Extraer texto de PDF
// ---------------------------------------------------------------------------

struct ExtractText;

impl Tool for ExtractText {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!(
            "pdf.extract_text",
            || {
                vec![
                    ToolField::new(
                        "file",
                        FieldKind::File(FILTER_PDF),
                        "tools.pdf.extract_text.field.file",
                    )
                    .required(),
                    ToolField::new(
                        "pages",
                        FieldKind::Text,
                        "tools.pdf.extract_text.field.pages",
                    )
                    .placeholder("tools.pdf.extract_text.field.pages.placeholder")
                    .hint("tools.pdf.extract_text.field.pages.hint"),
                    ToolField::new(
                        "page_breaks",
                        FieldKind::Bool,
                        "tools.pdf.extract_text.field.page_breaks",
                    )
                    .default_value("true")
                    .hint("tools.pdf.extract_text.field.page_breaks.hint"),
                ]
            },
            RunMode::Instant
        )
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        let total = require_total(&doc, &source)?;
        let selected = parse_page_selection(input.text("pages"), total, true)?;
        let with_breaks = match input.get("page_breaks") {
            Some(raw) if !raw.trim().is_empty() => input.bool("page_breaks"),
            _ => true,
        };
        let message = t("tools.pdf.extract_text.progress");
        let label = t("tools.pdf.extract_text.out.page");
        let count = selected.len();
        let mut extracted: Vec<(u32, String)> = Vec::with_capacity(count);
        for (index, &number) in selected.iter().enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            ctx.progress(index as f32 / count.max(1) as f32, &message);
            let page_text = doc.extract_text(&[number]).map_err(|error| {
                ToolError::failed(format!(
                    "no se pudo extraer el texto de la página {number}: {error}"
                ))
            })?;
            extracted.push((number, page_text));
        }
        ctx.progress(1.0, &message);
        if extracted
            .iter()
            .all(|(_, page_text)| page_text.trim().is_empty())
        {
            return Ok(ToolOutput::text(&t("tools.pdf.extract_text.out.empty")));
        }
        let mut out = String::new();
        for (number, page_text) in extracted {
            if with_breaks {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!("--- {label} {number} ---\n"));
                out.push_str(page_text.trim_end_matches(['\r', '\n']));
                out.push('\n');
            } else {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&page_text);
            }
        }
        let out = out.trim_end().to_string();
        let view = ResultView::Code(CodeView {
            title: None,
            source: out.clone(),
        });
        Ok(ToolOutput::text(&out).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Editar metadatos PDF
// ---------------------------------------------------------------------------

struct Metadata;

fn info_dictionary(doc: &Document) -> Option<&lopdf::Dictionary> {
    match doc.trailer.get(b"Info") {
        Ok(Object::Dictionary(dict)) => Some(dict),
        Ok(Object::Reference(id)) => doc
            .get_object(*id)
            .ok()
            .and_then(|object| object.as_dict().ok()),
        _ => None,
    }
}

fn read_info_field(doc: &Document, key: &[u8]) -> String {
    info_dictionary(doc)
        .and_then(|dict| dict.get(key).ok())
        .and_then(|value| match value {
            Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
            Object::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
            _ => None,
        })
        .unwrap_or_default()
}

const METADATA_FIELDS: [(&str, &str, &str); 5] = [
    ("title", "Title", "tools.pdf.metadata.out.title"),
    ("author", "Author", "tools.pdf.metadata.out.author"),
    ("subject", "Subject", "tools.pdf.metadata.out.subject"),
    ("keywords", "Keywords", "tools.pdf.metadata.out.keywords"),
    ("creator", "Creator", "tools.pdf.metadata.out.creator"),
];

impl Tool for Metadata {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.metadata", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.metadata.field.file",
                )
                .required(),
                ToolField::new("title", FieldKind::Text, "tools.pdf.metadata.field.title")
                    .placeholder("tools.pdf.metadata.field.title.placeholder")
                    .hint("tools.pdf.metadata.field.title.hint"),
                ToolField::new("author", FieldKind::Text, "tools.pdf.metadata.field.author")
                    .placeholder("tools.pdf.metadata.field.author.placeholder")
                    .hint("tools.pdf.metadata.field.author.hint"),
                ToolField::new(
                    "subject",
                    FieldKind::Text,
                    "tools.pdf.metadata.field.subject",
                )
                .placeholder("tools.pdf.metadata.field.subject.placeholder"),
                ToolField::new(
                    "keywords",
                    FieldKind::Text,
                    "tools.pdf.metadata.field.keywords",
                )
                .placeholder("tools.pdf.metadata.field.keywords.placeholder"),
                ToolField::new(
                    "creator",
                    FieldKind::Text,
                    "tools.pdf.metadata.field.creator",
                )
                .placeholder("tools.pdf.metadata.field.creator.placeholder"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.metadata.field.output",
                )
                .hint("tools.pdf.metadata.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let mut doc = load_pdf(&source)?;
        ensure_unencrypted(&doc, &source)?;
        require_total(&doc, &source)?;
        let existing_id = match doc.trailer.get(b"Info") {
            Ok(Object::Reference(id))
                if doc
                    .get_object(*id)
                    .map(|object| object.as_dict().is_ok())
                    .unwrap_or(false) =>
            {
                Some(*id)
            }
            _ => None,
        };
        let info_id = match existing_id {
            Some(id) => id,
            None => {
                let mut initial = lopdf::Dictionary::new();
                if let Ok(Object::Dictionary(inline)) = doc.trailer.get(b"Info") {
                    initial = inline.clone();
                }
                let id = doc.add_object(initial);
                doc.trailer.set("Info", Object::Reference(id));
                id
            }
        };
        let mut updated = 0usize;
        for (field, pdf_key, _) in METADATA_FIELDS {
            let value = input.text(field).trim().to_string();
            if value.is_empty() {
                continue;
            }
            let info = doc
                .get_object_mut(info_id)
                .and_then(|object| object.as_dict_mut())
                .map_err(|error| ToolError::failed(format!("no se pudo editar Info: {error}")))?;
            info.set(pdf_key, pdf_text_object(&value));
            updated += 1;
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-metadatos")?;
        save_document(&mut doc, &output)?;
        let empty = t("tools.pdf.metadata.out.empty");
        let mut lines = Vec::new();
        let mut rows = Vec::with_capacity(METADATA_FIELDS.len() + 1);
        let updated_label = t("tools.pdf.metadata.out.updated");
        lines.push(format!("{updated_label}: {updated}"));
        rows.push(KeyValueRow::new(updated_label, updated.to_string()).mono());
        for (_, pdf_key, label_key) in METADATA_FIELDS {
            let value = read_info_field(&doc, pdf_key.as_bytes());
            let label = t(label_key);
            let shown = if value.trim().is_empty() {
                empty.clone()
            } else {
                value
            };
            lines.push(format!("{label}: {shown}"));
            rows.push(KeyValueRow::new(label, shown));
        }
        lines.push(format!(
            "{}: {}",
            t("tools.pdf.metadata.out.output"),
            output.display()
        ));
        let text = lines.join("\n");
        let view = ResultView::KeyValues(KeyValuesView {
            groups: vec![KeyValueGroup {
                title: t("tools.pdf.metadata.view.document"),
                rows,
            }],
        });
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Quitar metadatos PDF
// ---------------------------------------------------------------------------

const STRIP_INFO_FIELDS: [(&[u8], &str); 8] = [
    (b"Title", "tools.pdf.strip_metadata.out.title"),
    (b"Author", "tools.pdf.strip_metadata.out.author"),
    (b"Subject", "tools.pdf.strip_metadata.out.subject"),
    (b"Keywords", "tools.pdf.strip_metadata.out.keywords"),
    (b"Creator", "tools.pdf.strip_metadata.out.creator"),
    (b"Producer", "tools.pdf.strip_metadata.out.producer"),
    (
        b"CreationDate",
        "tools.pdf.strip_metadata.out.creation_date",
    ),
    (b"ModDate", "tools.pdf.strip_metadata.out.mod_date"),
];

fn info_value_present(doc: &Document, info: &lopdf::Dictionary, key: &[u8]) -> bool {
    let Ok(value) = info.get(key) else {
        return false;
    };
    let value = match value {
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(object) => object,
            Err(_) => return false,
        },
        other => other,
    };
    match value {
        Object::String(bytes, _) => !decode_pdf_string(bytes).trim().is_empty(),
        Object::Name(name) => !name.is_empty(),
        Object::Null => false,
        _ => true,
    }
}

fn catalog_value_present(catalog: &lopdf::Dictionary, key: &[u8]) -> bool {
    matches!(catalog.get(key), Ok(value) if !matches!(value, Object::Null))
}

struct StripMetadata;

impl Tool for StripMetadata {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.strip_metadata", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.strip_metadata.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.pdf.strip_metadata.field.output",
                )
                .hint("tools.pdf.strip_metadata.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo PDF")?;
        let original = read_bytes(&source)?;
        let mut doc = Document::load_mem(&original).map_err(|error| {
            ToolError::invalid(format!(
                "'{}' no es un PDF válido: {error}",
                source.display()
            ))
        })?;
        ensure_unencrypted(&doc, &source)?;
        require_total(&doc, &source)?;
        let message = t("tools.pdf.strip_metadata.progress");
        ctx.progress(0.2, &message);
        let before = original.len();
        let mut labels: Vec<String> = Vec::new();
        let mut removed_ids: Vec<ObjectId> = Vec::new();
        let mut info_empty = false;
        // /Info del tráiler: campos legibles y borrado del objeto.
        let info = match doc.trailer.get(b"Info") {
            Ok(Object::Reference(id)) => doc
                .get_object(*id)
                .ok()
                .and_then(|object| object.as_dict().ok())
                .cloned()
                .map(|dict| (Some(*id), dict)),
            Ok(Object::Dictionary(dict)) => Some((None, dict.clone())),
            _ => None,
        };
        if let Some((id, dict)) = info {
            for (key, label_key) in STRIP_INFO_FIELDS {
                if info_value_present(&doc, &dict, key) {
                    labels.push(t(label_key));
                }
            }
            if let Some(id) = id {
                removed_ids.push(id);
            }
            if labels.is_empty() {
                info_empty = true;
            }
            doc.trailer.remove(b"Info");
        }
        // XMP (/Metadata) y datos de aplicación (/PieceInfo) del catálogo.
        if let Ok(catalog) = doc.catalog() {
            if catalog_value_present(catalog, b"Metadata") {
                labels.push(t("tools.pdf.strip_metadata.out.xmp"));
                if let Ok(Object::Reference(id)) = catalog.get(b"Metadata") {
                    removed_ids.push(*id);
                }
            }
            if catalog_value_present(catalog, b"PieceInfo") {
                labels.push(t("tools.pdf.strip_metadata.out.piece_info"));
            }
        }
        if let Ok(catalog) = doc.catalog_mut() {
            catalog.remove(b"Metadata");
            catalog.remove(b"PieceInfo");
        }
        // Borra los objetos huérfanos que acaban de quedar sin referencia.
        for id in removed_ids {
            if doc.objects.contains_key(&id) {
                doc.delete_object(id);
            }
        }
        let output = resolve_output(&source, input.text("output"), "pdf", "-sin-metadatos")?;
        let after = save_document(&mut doc, &output)?;
        ctx.progress(1.0, &message);
        let mut removed_count = labels.len();
        if info_empty {
            removed_count += 1;
        }
        let removed_text = if labels.is_empty() {
            t("tools.pdf.strip_metadata.out.none")
        } else {
            labels.join(", ")
        };
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}",
            t("tools.pdf.strip_metadata.out.removed"),
            removed_text,
            t("tools.pdf.strip_metadata.out.count"),
            removed_count,
            t("tools.pdf.strip_metadata.out.before"),
            human_bytes(before as u64),
            t("tools.pdf.strip_metadata.out.after"),
            human_bytes(after as u64),
            t("tools.pdf.strip_metadata.out.output"),
            output.display()
        );
        let view = stats_view(
            StatItem::new(
                t("tools.pdf.strip_metadata.out.count"),
                removed_count.to_string(),
            )
            .detail(removed_text)
            .hero(),
            vec![
                StatItem::new(
                    t("tools.pdf.strip_metadata.out.before"),
                    human_bytes(before as u64),
                ),
                StatItem::new(
                    t("tools.pdf.strip_metadata.out.after"),
                    human_bytes(after as u64),
                ),
            ],
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None).with_view(view))
    }
}
