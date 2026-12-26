//! Comparación de dos PDF por su texto, página a página, con diff por líneas.
//!
//! Solo se compara texto seleccionable: las páginas escaneadas sin texto (o con OCR
//! pendiente) no producen líneas y dos páginas sin texto se consideran iguales.

use dux_contracts::result::{DiffView, ResultView, StatItem};
use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use similar::{Algorithm, ChangeTag, TextDiff};

use super::layout::{self, Block, PageLayout, Run};
use super::{
    FILTER_PDF, FILTER_TXT, descriptor, ensure_unencrypted, load_pdf, read_bytes, require_total,
    required_path, resolve_output, stats_view, write_bytes,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(ComparePdf)]
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn runs_text(runs: &[Run]) -> String {
    let joined: String = runs.iter().map(|run| run.text.as_str()).collect();
    collapse_ws(&joined)
}

/// Líneas normalizadas de una página a partir de sus bloques de layout.
fn page_lines(page: &PageLayout) -> Vec<String> {
    let mut lines = Vec::new();
    for block in &page.blocks {
        match block {
            Block::Heading { runs, .. } | Block::Paragraph { runs } => {
                let text = runs_text(runs);
                if !text.is_empty() {
                    lines.push(text);
                }
            }
            Block::ListItem {
                ordered,
                indent,
                runs,
            } => {
                let text = runs_text(runs);
                if !text.is_empty() {
                    let pad = "  ".repeat((*indent).min(4) as usize);
                    let marker = if *ordered { "-" } else { "•" };
                    lines.push(format!("{pad}{marker} {text}"));
                }
            }
            Block::Table { rows } => {
                for row in rows {
                    let cells: Vec<String> = row.iter().map(|runs| runs_text(runs)).collect();
                    if cells.iter().any(|cell| !cell.is_empty()) {
                        lines.push(cells.join(" | "));
                    }
                }
            }
            Block::Image { .. } | Block::PageBreak => {}
        }
    }
    lines
}

fn extract_pages(
    total: u32,
    bytes: &[u8],
    message: &str,
    base: f32,
    span: f32,
    ctx: &dyn ToolRunContext,
) -> Result<Vec<Vec<String>>, ToolError> {
    let selected: Vec<u32> = (1..=total).collect();
    let pages = layout::analyze(bytes, &selected, |index, count| {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        ctx.progress(base + span * (index as f32 / count.max(1) as f32), message);
        Ok(())
    })?;
    Ok(pages.iter().map(page_lines).collect())
}

/// Diff por líneas con Myers; mismo formato que `text.diff` y contadores de cambios.
fn diff_lines(left: &[String], right: &[String]) -> (String, usize, usize) {
    let left_refs: Vec<&str> = left.iter().map(String::as_str).collect();
    let right_refs: Vec<&str> = right.iter().map(String::as_str).collect();
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(&left_refs, &right_refs);
    let mut added = 0usize;
    let mut removed = 0usize;
    let rendered = diff
        .iter_all_changes()
        .map(|change| {
            let sign = match change.tag() {
                ChangeTag::Equal => '=',
                ChangeTag::Delete => {
                    removed += 1;
                    '-'
                }
                ChangeTag::Insert => {
                    added += 1;
                    '+'
                }
            };
            format!("{sign} {}", change.value())
        })
        .collect::<Vec<_>>()
        .join("\n");
    (rendered, added, removed)
}

#[derive(Default, Debug, PartialEq)]
struct Summary {
    same: usize,
    changed: usize,
    only_a: usize,
    only_b: usize,
    added: usize,
    removed: usize,
}

fn build_sections(left: &[Vec<String>], right: &[Vec<String>]) -> (String, Summary) {
    let total = left.len().max(right.len());
    let mut summary = Summary::default();
    let mut sections = Vec::new();
    for index in 0..total {
        let header = format!("{} {}", t("tools.pdf.compare.out.page"), index + 1);
        match (left.get(index), right.get(index)) {
            (Some(a), Some(b)) if a == b => {
                summary.same += 1;
                sections.push(format!(
                    "{header}\n{}",
                    t("tools.pdf.compare.out.no_changes")
                ));
            }
            (Some(a), Some(b)) => {
                summary.changed += 1;
                let (body, added, removed) = diff_lines(a, b);
                summary.added += added;
                summary.removed += removed;
                sections.push(format!("{header}\n{body}"));
            }
            (Some(a), None) => {
                summary.only_a += 1;
                summary.removed += a.len();
                let mut section = format!("{header}\n{}", t("tools.pdf.compare.out.only_a"));
                for line in a {
                    section.push_str(&format!("\n- {line}"));
                }
                sections.push(section);
            }
            (None, Some(b)) => {
                summary.only_b += 1;
                summary.added += b.len();
                let mut section = format!("{header}\n{}", t("tools.pdf.compare.out.only_b"));
                for line in b {
                    section.push_str(&format!("\n+ {line}"));
                }
                sections.push(section);
            }
            (None, None) => {}
        }
    }
    (sections.join("\n\n"), summary)
}

struct ComparePdf;

impl Tool for ComparePdf {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("pdf.compare", || {
            vec![
                ToolField::new(
                    "file_a",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.compare.field.file_a",
                )
                .required(),
                ToolField::new(
                    "file_b",
                    FieldKind::File(FILTER_PDF),
                    "tools.pdf.compare.field.file_b",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_TXT),
                    "tools.pdf.compare.field.output",
                )
                .hint("tools.pdf.compare.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source_a = required_path(input, "file_a", "selecciona el PDF original")?;
        let source_b = required_path(input, "file_b", "selecciona el PDF nuevo")?;
        let bytes_a = read_bytes(&source_a)?;
        let bytes_b = read_bytes(&source_b)?;
        let doc_a = load_pdf(&source_a)?;
        ensure_unencrypted(&doc_a, &source_a)?;
        let total_a = require_total(&doc_a, &source_a)?;
        drop(doc_a);
        let doc_b = load_pdf(&source_b)?;
        ensure_unencrypted(&doc_b, &source_b)?;
        let total_b = require_total(&doc_b, &source_b)?;
        drop(doc_b);
        let message = t("tools.pdf.compare.progress");
        let left = extract_pages(total_a, &bytes_a, &message, 0.0, 0.5, ctx)?;
        let right = extract_pages(total_b, &bytes_b, &message, 0.5, 0.5, ctx)?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }

        let raw_output = input.text("output");
        let output = if raw_output.trim().is_empty() {
            None
        } else {
            Some(resolve_output(
                &source_a,
                raw_output,
                "txt",
                "-comparacion",
            )?)
        };
        let pages_unit = t("tools.pdf.compare.unit.pages");
        let output_label = t("tools.pdf.compare.out.output");

        if left == right {
            let pages = left.len();
            let mut text = format!(
                "{} ({pages} {pages_unit}).",
                t("tools.pdf.compare.out.no_diff")
            );
            if let Some(path) = &output {
                write_bytes(path, format!("{text}\n").as_bytes())?;
                text.push_str(&format!("\n{output_label}: {}", path.display()));
            }
            ctx.progress(1.0, &message);
            let view = stats_view(
                StatItem::new(
                    t("tools.pdf.compare.out.result"),
                    t("tools.pdf.compare.out.no_diff"),
                )
                .detail(format!("{pages} {pages_unit}"))
                .hero(),
                vec![StatItem::new(
                    t("tools.pdf.compare.out.same"),
                    pages.to_string(),
                )],
            );
            let files = output.into_iter().collect();
            return Ok(ToolOutput::mixed(Some(text), files, None).with_view(view));
        }

        let (sections, summary) = build_sections(&left, &right);
        let mut report = format!(
            "{} · {}: {} · {}: {} · {}: {} · {}: {} · {}: {} · {}: {}",
            t("tools.pdf.compare.out.summary"),
            t("tools.pdf.compare.out.same"),
            summary.same,
            t("tools.pdf.compare.out.changed"),
            summary.changed,
            t("tools.pdf.compare.out.only_a_pages"),
            summary.only_a,
            t("tools.pdf.compare.out.only_b_pages"),
            summary.only_b,
            t("tools.pdf.compare.out.added"),
            summary.added,
            t("tools.pdf.compare.out.removed"),
            summary.removed,
        );
        if let Some(path) = &output {
            report.push_str(&format!(" · {output_label}: {}", path.display()));
        }
        if !sections.is_empty() {
            report.push_str("\n\n");
            report.push_str(&sections);
        }
        if let Some(path) = &output {
            write_bytes(path, format!("{report}\n").as_bytes())?;
        }
        ctx.progress(1.0, &message);
        let view = ResultView::Diff(DiffView {
            title: None,
            unified: report.clone(),
        });
        let files = output.into_iter().collect();
        Ok(ToolOutput::mixed(Some(report), files, None).with_view(view))
    }
}
