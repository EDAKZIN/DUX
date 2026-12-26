//! Analizador de layout común para PDF: convierte glifos con geometría en bloques
//! (títulos, párrafos, listas, tablas e imágenes) que comparten PDF a DOCX y PDF a Markdown.
//!
//! Sin IA: heurísticas de tamaño de fuente, huecos, alineación de columnas y bandas de
//! encabezado/pie. Las pruebas puras usan `Span` sintéticos; `analyze` extrae los glifos
//! con PDFium y las anotaciones/imágenes con lopdf.

use std::collections::{HashMap, HashSet};

use dux_contracts::tool::ToolError;
use dux_core::logging;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, GrayImage, ImageEncoder, RgbImage};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use super::pdfium;
use super::pdfutil::decode_pdf_string;

const A4_WIDTH: f32 = 595.28;
const A4_HEIGHT: f32 = 841.89;

// ---------------------------------------------------------------------------
// Bloques y ejecución
// ---------------------------------------------------------------------------

/// Fragmento de texto con estilo y enlace opcional.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub url: Option<String>,
}

/// Bloque de contenido con formato común para DOCX y Markdown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    Paragraph {
        runs: Vec<Run>,
    },
    ListItem {
        ordered: bool,
        indent: u8,
        runs: Vec<Run>,
    },
    Table {
        rows: Vec<Vec<Vec<Run>>>,
    },
    Image {
        bytes: Vec<u8>,
        ext: &'static str,
        width: u32,
        height: u32,
    },
    PageBreak,
}

/// Contenido analizado de una página.
#[derive(Clone, Debug)]
pub(crate) struct PageLayout {
    /// Número de página en el PDF original (1-based).
    #[allow(dead_code)]
    pub number: u32,
    pub width: f32,
    pub height: f32,
    pub blocks: Vec<Block>,
    pub has_text: bool,
    /// Encabezado y pie repetidos detectados (se omiten del flujo).
    #[allow(dead_code)]
    pub header: Option<String>,
    #[allow(dead_code)]
    pub footer: Option<String>,
}

/// Recuento de elementos para resúmenes y vistas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LayoutStats {
    pub pages: usize,
    pub headings: usize,
    pub paragraphs: usize,
    pub lists: usize,
    pub tables: usize,
    pub images: usize,
    pub scanned: usize,
}

pub(crate) fn count_stats(pages: &[PageLayout]) -> LayoutStats {
    let mut stats = LayoutStats {
        pages: pages.len(),
        ..LayoutStats::default()
    };
    for page in pages {
        if !page.has_text {
            stats.scanned += 1;
        }
        for block in &page.blocks {
            match block {
                Block::Heading { .. } => stats.headings += 1,
                Block::Paragraph { .. } => stats.paragraphs += 1,
                Block::ListItem { .. } => stats.lists += 1,
                Block::Table { .. } => stats.tables += 1,
                Block::Image { .. } => stats.images += 1,
                Block::PageBreak => {}
            }
        }
    }
    stats
}

/// Encadena los bloques de todas las páginas con un salto de página entre ellas.
pub(crate) fn join_pages(pages: &[PageLayout]) -> Vec<Block> {
    let mut blocks = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            blocks.push(Block::PageBreak);
        }
        blocks.extend(page.blocks.iter().cloned());
    }
    blocks
}

// ---------------------------------------------------------------------------
// Entrada geométrica
// ---------------------------------------------------------------------------

/// Fragmento de texto con caja y estilo; `y` es la línea base con el eje hacia abajo.
#[derive(Clone, Debug)]
pub(crate) struct Span {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub url: Option<String>,
}

/// Página de entrada del analizador (glifos ya extraídos e imágenes sueltas).
#[derive(Clone, Debug)]
pub(crate) struct PageInput {
    pub number: u32,
    pub width: f32,
    pub height: f32,
    pub spans: Vec<Span>,
    pub images: Vec<Block>,
}

#[derive(Clone, Debug)]
struct Piece {
    runs: Vec<Run>,
    text: String,
    x: f32,
    x2: f32,
    baseline: f32,
    size: f32,
    size_sum: f32,
    chars: usize,
    bold_chars: usize,
}

#[derive(Clone, Debug)]
struct Row {
    baseline: f32,
    size: f32,
    pieces: Vec<Piece>,
}

#[derive(Clone, Debug)]
struct FlowItem {
    piece: Piece,
    left: f32,
    right: f32,
}

impl Piece {
    fn new(baseline: f32, size: f32, x: f32) -> Self {
        Self {
            runs: Vec::new(),
            text: String::new(),
            x,
            x2: x,
            baseline,
            size,
            size_sum: 0.0,
            chars: 0,
            bold_chars: 0,
        }
    }

    fn quick_x2(&self) -> f32 {
        // Los spans se añaden ordenados por x; se guarda el borde derecho real.
        self.x2
    }

    fn push(&mut self, span: &Span, allow_space: bool) {
        let text = span.text.trim();
        if text.is_empty() {
            return;
        }
        let gap = span.x - self.x2;
        if allow_space && gap > 0.22 * span.size.max(self.size.max(1.0)) {
            insert_space(&mut self.runs, span.bold, span.italic, span.url.as_deref());
        }
        push_run(
            &mut self.runs,
            text,
            span.bold,
            span.italic,
            span.url.as_deref(),
        );
        self.text = runs_text(&self.runs);
        self.x2 = self.x2.max(span.x + span.width);
        let chars = text.chars().filter(|ch| !ch.is_whitespace()).count().max(1);
        self.size_sum += span.size * chars as f32;
        self.chars += chars;
        if span.bold {
            self.bold_chars += chars;
        }
        self.size = round_half(self.size_sum / self.chars as f32);
    }

    fn bold_ratio(&self) -> f32 {
        if self.chars == 0 {
            0.0
        } else {
            self.bold_chars as f32 / self.chars as f32
        }
    }
}

fn round_half(value: f32) -> f32 {
    (value * 2.0).round() / 2.0
}

fn runs_text(runs: &[Run]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect()
}

fn push_run(runs: &mut Vec<Run>, text: &str, bold: bool, italic: bool, url: Option<&str>) {
    if text.is_empty() {
        return;
    }
    let url = url.map(str::to_string);
    if let Some(last) = runs.last_mut()
        && last.bold == bold
        && last.italic == italic
        && last.url == url
    {
        last.text.push_str(text);
    } else {
        runs.push(Run {
            text: text.to_string(),
            bold,
            italic,
            url,
        });
    }
}

/// Inserta un espacio antes de un texto nuevo; si comparte estilo y enlace con el run
/// anterior se funde en él para no partir negritas ni enlaces.
fn insert_space(runs: &mut Vec<Run>, bold: bool, italic: bool, url: Option<&str>) {
    let merge = runs.last().is_some_and(|last| {
        last.bold == bold && last.italic == italic && last.url.as_deref() == url
    });
    if merge {
        if let Some(last) = runs.last_mut() {
            last.text.push(' ');
        }
    } else if !runs
        .last()
        .is_some_and(|last| last.text.ends_with(' ') || last.text.is_empty())
    {
        runs.push(Run {
            text: " ".to_string(),
            bold: false,
            italic: false,
            url: None,
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    Space,
    Direct,
}

fn append_runs(target: &mut Vec<Run>, next: &[Run], join: Join) {
    if join == Join::Space
        && let Some(first) = next.first()
    {
        insert_space(target, first.bold, first.italic, first.url.as_deref());
    }
    for run in next {
        push_run(target, &run.text, run.bold, run.italic, run.url.as_deref());
    }
}

fn strip_trailing_hyphen(runs: &mut Vec<Run>) -> bool {
    let Some(last) = runs.last_mut() else {
        return false;
    };
    let trimmed_len = last.text.trim_end().len();
    if trimmed_len == 0 || !last.text[..trimmed_len].ends_with(['-', '\u{2010}']) {
        return false;
    }
    last.text.truncate(trimmed_len - 1);
    runs.retain(|run| !run.text.is_empty());
    true
}

fn append_line(target: &mut Vec<Run>, next: &[Run], hyphen_join: bool) {
    if hyphen_join && strip_trailing_hyphen(target) {
        append_runs(target, next, Join::Direct);
    } else {
        append_runs(target, next, Join::Space);
    }
}

// ---------------------------------------------------------------------------
// Filas, piezas y métricas de página
// ---------------------------------------------------------------------------

fn build_pieces(mut spans: Vec<Span>, baseline: f32) -> Vec<Piece> {
    spans.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut pieces: Vec<Piece> = Vec::new();
    for span in spans {
        if span.text.trim().is_empty() || span.size <= 0.0 || span.width <= 0.0 {
            continue;
        }
        let starts_new = match pieces.last() {
            None => true,
            Some(piece) => span.x - piece.quick_x2() > 1.5 * span.size.max(piece.size.max(6.0)),
        };
        if starts_new {
            let mut piece = Piece::new(baseline, round_half(span.size), span.x);
            piece.push(&span, false);
            pieces.push(piece);
        } else if let Some(piece) = pieces.last_mut() {
            piece.push(&span, true);
        }
    }
    pieces
}

fn weighted_size(pieces: &[Piece]) -> f32 {
    let total: usize = pieces.iter().map(|piece| piece.chars).sum();
    if total == 0 {
        return 12.0;
    }
    let sum: f32 = pieces
        .iter()
        .map(|piece| piece.size * piece.chars as f32)
        .sum();
    round_half(sum / total as f32)
}

fn build_rows(spans: Vec<Span>) -> Vec<Row> {
    let mut items: Vec<Span> = spans
        .into_iter()
        .filter(|span| !span.text.trim().is_empty() && span.size > 0.0 && span.width > 0.0)
        .collect();
    items.sort_by(|a, b| {
        a.y.partial_cmp(&b.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut groups: Vec<(f32, Vec<Span>)> = Vec::new();
    for span in items {
        let mut target = None;
        for (index, (baseline, group)) in groups.iter().enumerate().rev() {
            let group_size = group.iter().map(|item| item.size).fold(0.0f32, f32::max);
            if (baseline - span.y).abs() <= 0.45 * span.size.max(group_size) {
                target = Some(index);
                break;
            }
            if *baseline < span.y - 4.0 * span.size {
                break;
            }
        }
        match target {
            Some(index) => groups[index].1.push(span),
            None => groups.push((span.y, vec![span])),
        }
    }
    let mut rows = Vec::with_capacity(groups.len());
    for (baseline, group) in groups {
        let pieces = build_pieces(group, baseline);
        if pieces.is_empty() {
            continue;
        }
        rows.push(Row {
            baseline,
            size: weighted_size(&pieces),
            pieces,
        });
    }
    rows.sort_by(|a, b| {
        a.baseline
            .partial_cmp(&b.baseline)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn median(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        Some((values[middle - 1] + values[middle]) / 2.0)
    } else {
        Some(values[middle])
    }
}

/// Tamaño de cuerpo: moda (en pasos de 0,5 pt) ponderada por caracteres; si no domina,
/// mediana ponderada.
fn estimate_body_size(rows: &[Row]) -> f32 {
    let mut buckets: Vec<(i32, usize)> = Vec::new();
    for row in rows {
        for piece in &row.pieces {
            let key = (piece.size * 2.0).round() as i32;
            let chars = piece.chars.max(1);
            match buckets.iter_mut().find(|(bucket, _)| *bucket == key) {
                Some((_, count)) => *count += chars,
                None => buckets.push((key, chars)),
            }
        }
    }
    if buckets.is_empty() {
        return 12.0;
    }
    let total: usize = buckets.iter().map(|(_, count)| *count).sum();
    let (best_key, best_count) = buckets
        .iter()
        .copied()
        .max_by_key(|(_, count)| *count)
        .expect("hay tamaños");
    if best_count * 100 >= total * 30 {
        return best_key as f32 / 2.0;
    }
    buckets.sort_by_key(|(key, _)| *key);
    let half = total / 2;
    let mut accumulated = 0usize;
    for (key, count) in buckets {
        accumulated += count;
        if accumulated > half {
            return key as f32 / 2.0;
        }
    }
    12.0
}

/// Interlineado mediano: saltos entre líneas de un solo fragmento y del mismo tamaño.
fn estimate_pitch(rows: &[Row], body: f32) -> f32 {
    let mut diffs: Vec<f32> = Vec::new();
    for pair in rows.windows(2) {
        if pair[0].pieces.len() != 1 || pair[1].pieces.len() != 1 {
            continue;
        }
        let first = &pair[0].pieces[0];
        let second = &pair[1].pieces[0];
        let diff = pair[1].baseline - pair[0].baseline;
        if (first.size - second.size).abs() <= 0.5 && diff > 0.6 * body && diff <= 1.6 * body {
            diffs.push(diff);
        }
    }
    median(&mut diffs).unwrap_or(1.2 * body)
}

fn normalize_repeated(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for ch in word.chars() {
            if ch.is_ascii_digit() {
                out.push('#');
            } else {
                out.extend(ch.to_lowercase());
            }
        }
    }
    out
}

fn band_of(row: &Row, page_height: f32) -> Option<char> {
    if row.baseline <= page_height * 0.12 {
        Some('T')
    } else if row.baseline >= page_height * 0.88 {
        Some('F')
    } else {
        None
    }
}

fn row_text(row: &Row) -> String {
    row.pieces
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Claves `T:<texto>` / `F:<texto>` repetidas en la misma banda en al menos 2 páginas.
fn repeated_band_keys(pages: &[(f32, f32, Vec<Row>)]) -> HashSet<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    if pages.len() < 2 {
        return HashSet::new();
    }
    for (_, height, rows) in pages {
        let mut seen: HashSet<String> = HashSet::new();
        for row in rows {
            let Some(band) = band_of(row, *height) else {
                continue;
            };
            let text = normalize_repeated(&row_text(row));
            if text.is_empty() {
                continue;
            }
            seen.insert(format!("{band}:{text}"));
        }
        for key in seen {
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count >= 2)
        .map(|(key, _)| key)
        .collect()
}

// ---------------------------------------------------------------------------
// Tablas
// ---------------------------------------------------------------------------

fn match_table(rows: &[Row], start: usize, body: f32) -> Option<(usize, Vec<Vec<Vec<Run>>>)> {
    let mut end = start;
    while end < rows.len() && rows[end].pieces.len() >= 2 {
        if end > start {
            let gap = rows[end].baseline - rows[end - 1].baseline;
            let limit = 3.5 * body.max(rows[end].size);
            if gap > limit {
                break;
            }
        }
        end += 1;
    }
    if end - start < 2 {
        return None;
    }
    let run = &rows[start..end];
    let tolerance = (body * 0.6).max(6.0);
    // Columnas por posición x inicial.
    let mut xs: Vec<f32> = run
        .iter()
        .flat_map(|row| row.pieces.iter().map(|piece| piece.x))
        .collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut columns: Vec<f32> = Vec::new();
    for x in xs {
        match columns.last() {
            Some(anchor) if (x - *anchor).abs() <= tolerance => {}
            _ => columns.push(x),
        }
    }
    let columns_count = columns.len();
    if columns_count < 2 {
        return None;
    }
    let mut table: Vec<Vec<Vec<Run>>> = Vec::with_capacity(run.len());
    let mut column_rows = vec![0usize; columns_count];
    let mut total_words = 0usize;
    let mut total_cells = 0usize;
    for row in run {
        let mut cells: Vec<Vec<Run>> = vec![Vec::new(); columns_count];
        let mut used: Vec<usize> = Vec::with_capacity(row.pieces.len());
        for piece in &row.pieces {
            let mut best: Option<(usize, f32)> = None;
            for (index, anchor) in columns.iter().enumerate() {
                let distance = (piece.x - *anchor).abs();
                if distance <= tolerance && best.is_none_or(|(_, current)| distance < current) {
                    best = Some((index, distance));
                }
            }
            let (index, _) = best?;
            if used.last().is_some_and(|previous| index <= *previous) {
                return None;
            }
            used.push(index);
            if cells[index].is_empty() {
                column_rows[index] += 1;
                total_cells += 1;
                total_words += piece.text.split_whitespace().count();
            }
            cells[index] = piece.runs.clone();
        }
        if used.len() < 2 {
            return None;
        }
        table.push(cells);
    }
    let aligned_columns = column_rows.iter().filter(|count| **count >= 2).count();
    if aligned_columns < 2 {
        return None;
    }
    // Dos columnas de texto corrido son columnas de lectura, no una tabla.
    if columns_count == 2 && total_cells > 0 && total_words * 10 > total_cells * 35 {
        return None;
    }
    Some((end - start, table))
}

// ---------------------------------------------------------------------------
// Columnas de lectura
// ---------------------------------------------------------------------------

fn detect_gutter(pieces: &[&Piece], page_width: f32) -> Option<(f32, f32)> {
    if pieces.len() < 4 {
        return None;
    }
    let min_x = pieces
        .iter()
        .map(|piece| piece.x)
        .fold(f32::INFINITY, f32::min);
    let max_x = pieces
        .iter()
        .map(|piece| piece.x2)
        .fold(f32::NEG_INFINITY, f32::max);
    let text_width = max_x - min_x;
    if text_width < 80.0 {
        return None;
    }
    let mut events: Vec<(f32, i32)> = Vec::with_capacity(pieces.len() * 2);
    for piece in pieces {
        events.push((piece.x, 1));
        events.push((piece.x2, -1));
    }
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    // Se toleran hasta dos piezas cruzando el hueco (títulos centrados).
    let allowed = 2;
    let mut regions: Vec<(f32, f32)> = Vec::new();
    let mut open: Option<f32> = None;
    let mut active = 0i32;
    let mut index = 0usize;
    while index < events.len() {
        let x = events[index].0;
        let mut delta = 0i32;
        while index < events.len() && (events[index].0 - x).abs() < 0.001 {
            delta += events[index].1;
            index += 1;
        }
        active += delta;
        if active <= allowed {
            if open.is_none() {
                open = Some(x);
            }
        } else if let Some(start) = open.take() {
            regions.push((start, x));
        }
    }
    if let Some(start) = open.take() {
        regions.push((start, max_x));
    }
    let mut best: Option<(f32, f32)> = None;
    for (start, end) in regions {
        let width = end - start;
        if width < 8.0 || width < 0.015 * page_width {
            continue;
        }
        let center = (start + end) / 2.0;
        if !(center >= 0.30 * page_width && center <= 0.70 * page_width) {
            continue;
        }
        if !(center >= min_x + 0.2 * text_width && center <= min_x + 0.8 * text_width) {
            continue;
        }
        let left: Vec<&&Piece> = pieces
            .iter()
            .filter(|piece| (piece.x + piece.x2) / 2.0 < center - 1.0)
            .collect();
        let right: Vec<&&Piece> = pieces
            .iter()
            .filter(|piece| (piece.x + piece.x2) / 2.0 > center + 1.0)
            .collect();
        if left.len() < 2 || right.len() < 2 {
            continue;
        }
        let left_words: usize = left
            .iter()
            .map(|piece| piece.text.split_whitespace().count())
            .sum();
        let right_words: usize = right
            .iter()
            .map(|piece| piece.text.split_whitespace().count())
            .sum();
        if left_words < 4 || right_words < 4 {
            continue;
        }
        if best.is_none_or(|(best_start, best_end)| end - start > best_end - best_start) {
            best = Some((start, end));
        }
    }
    best
}

fn bounds_of(pieces: &[&Piece]) -> (f32, f32) {
    let left = pieces
        .iter()
        .map(|piece| piece.x)
        .fold(f32::INFINITY, f32::min);
    let right = pieces
        .iter()
        .map(|piece| piece.x2)
        .fold(f32::NEG_INFINITY, f32::max);
    (left, right)
}

fn flatten_rows(rows: &[Row], gutter: Option<(f32, f32)>) -> Vec<FlowItem> {
    let Some((gutter_left, gutter_right)) = gutter else {
        let all: Vec<&Piece> = rows.iter().flat_map(|row| row.pieces.iter()).collect();
        if all.is_empty() {
            return Vec::new();
        }
        let (left, right) = bounds_of(&all);
        return rows
            .iter()
            .flat_map(|row| {
                row.pieces.iter().map(move |piece| FlowItem {
                    piece: piece.clone(),
                    left,
                    right,
                })
            })
            .collect();
    };
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Side {
        Left,
        Right,
        Full,
    }
    let classify = |piece: &Piece| -> Side {
        if piece.x < gutter_left - 1.0 && piece.x2 > gutter_right + 1.0 {
            Side::Full
        } else if piece.x >= gutter_left {
            Side::Right
        } else if piece.x2 <= gutter_right {
            Side::Left
        } else {
            Side::Full
        }
    };
    let mut left_pieces: Vec<&Piece> = Vec::new();
    let mut right_pieces: Vec<&Piece> = Vec::new();
    let mut full_pieces: Vec<&Piece> = Vec::new();
    for row in rows {
        for piece in &row.pieces {
            match classify(piece) {
                Side::Left => left_pieces.push(piece),
                Side::Right => right_pieces.push(piece),
                Side::Full => full_pieces.push(piece),
            }
        }
    }
    let left_bounds = bounds_of(&left_pieces);
    let right_bounds = bounds_of(&right_pieces);
    let full_bounds = if full_pieces.is_empty() {
        (
            left_bounds.0.min(right_bounds.0),
            left_bounds.1.max(right_bounds.1),
        )
    } else {
        bounds_of(&full_pieces)
    };
    let mut out: Vec<FlowItem> = Vec::new();
    let mut pending_left: Vec<Piece> = Vec::new();
    let mut pending_right: Vec<Piece> = Vec::new();
    fn flush(
        left: &mut Vec<Piece>,
        right: &mut Vec<Piece>,
        left_bounds: (f32, f32),
        right_bounds: (f32, f32),
        out: &mut Vec<FlowItem>,
    ) {
        for piece in left.drain(..) {
            out.push(FlowItem {
                piece,
                left: left_bounds.0,
                right: left_bounds.1,
            });
        }
        for piece in right.drain(..) {
            out.push(FlowItem {
                piece,
                left: right_bounds.0,
                right: right_bounds.1,
            });
        }
    }
    for row in rows {
        for piece in &row.pieces {
            match classify(piece) {
                Side::Left => pending_left.push(piece.clone()),
                Side::Right => pending_right.push(piece.clone()),
                Side::Full => {
                    flush(
                        &mut pending_left,
                        &mut pending_right,
                        left_bounds,
                        right_bounds,
                        &mut out,
                    );
                    out.push(FlowItem {
                        piece: piece.clone(),
                        left: full_bounds.0,
                        right: full_bounds.1,
                    });
                }
            }
        }
    }
    flush(
        &mut pending_left,
        &mut pending_right,
        left_bounds,
        right_bounds,
        &mut out,
    );
    out
}

// ---------------------------------------------------------------------------
// Listas, títulos y párrafos
// ---------------------------------------------------------------------------

const BULLET_CHARS: &[char] = &[
    '•', '·', '-', '–', '—', '*', '▪', '◦', '●', '○', '‣', '■', '□',
];

/// Devuelve `(ordenada, caracteres consumidos)` si el texto empieza por marcador de lista.
fn strip_list_marker(text: &str) -> Option<(bool, usize)> {
    let start = text.find(|ch: char| !ch.is_whitespace())?;
    let rest = &text[start..];
    let lead_chars = text[..start].chars().count();
    let first = rest.chars().next()?;
    if BULLET_CHARS.contains(&first) {
        let after = &rest[first.len_utf8()..];
        let spaces = after.chars().take_while(|ch| ch.is_whitespace()).count();
        if spaces == 0 {
            return None;
        }
        return Some((false, lead_chars + 1 + spaces));
    }
    let token_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    if token_end == rest.len() {
        return None;
    }
    let token = &rest[..token_end];
    let spaces = rest[token_end..]
        .chars()
        .take_while(|ch| ch.is_whitespace())
        .count();
    let core = token
        .strip_prefix('(')
        .and_then(|value| value.strip_suffix(')'))
        .unwrap_or(token);
    let numeric = |value: &str| -> bool {
        let digits = value.strip_suffix(['.', ')']).unwrap_or(value);
        !digits.is_empty()
            && digits.chars().all(|ch| ch.is_ascii_digit())
            && digits.len() <= 4
            && (value.ends_with('.') || value.ends_with(')') || value.starts_with('('))
    };
    let letter = |value: &str| -> bool {
        let body = value.strip_suffix(['.', ')']).unwrap_or(value);
        !body.is_empty()
            && body.len() <= 6
            && (value.ends_with('.') || value.ends_with(')') || value.starts_with('('))
            && (body
                .chars()
                .all(|ch| ch.is_ascii_alphabetic() && "ivxlcdm".contains(ch.to_ascii_lowercase()))
                || (body.chars().count() == 1 && body.chars().all(|ch| ch.is_ascii_alphabetic())))
    };
    if numeric(core) || letter(core) {
        return Some((true, lead_chars + token.chars().count() + spaces));
    }
    None
}

fn strip_chars_prefix(runs: &[Run], mut count: usize) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for run in runs {
        if count > 0 {
            let chars: Vec<char> = run.text.chars().collect();
            if count >= chars.len() {
                count -= chars.len();
                continue;
            }
            let rest: String = chars[count..].iter().collect();
            count = 0;
            out.push(Run {
                text: rest,
                ..run.clone()
            });
        } else {
            out.push(run.clone());
        }
    }
    if let Some(first) = out.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    out.retain(|run| !run.text.is_empty());
    out
}

fn list_indent(offset: f32) -> u8 {
    if offset <= 6.0 {
        0
    } else {
        ((offset / 18.0).round() as i32).clamp(1, 4) as u8
    }
}

fn heading_level(piece: &Piece, body: f32, gap: f32, pitch: f32, is_first: bool) -> Option<u8> {
    let ratio = piece.size / body.max(1.0);
    let chars = piece.text.trim().chars().count();
    let short = chars <= 90;
    if short && ratio >= 1.6 {
        return Some(1);
    }
    if short && ratio >= 1.3 {
        return Some(2);
    }
    if short && ratio >= 1.15 {
        return Some(3);
    }
    let bold = piece.bold_ratio() >= 0.85 && ratio >= 0.95;
    let terminal = piece.text.trim_end().ends_with(['.', ',', ';']);
    if bold && chars <= 80 && !terminal && (is_first || gap > 1.2 * pitch.max(body)) {
        return Some(3);
    }
    None
}

fn paragraph_breaks(prev: &FlowItem, item: &FlowItem, gap: f32, threshold: f32) -> bool {
    if gap > threshold {
        return true;
    }
    let previous = &prev.piece;
    let current = &item.piece;
    let previous_text = previous.text.trim_end();
    let ends_sentence = previous_text.ends_with(['.', ';', '!', '?']);
    let short_margin = (0.9 * previous.size.max(6.0)).max(0.06 * (prev.right - prev.left).max(1.0));
    if ends_sentence && previous.x2 < prev.right - short_margin {
        return true;
    }
    let indented = current.x > item.left + 0.8 * current.size;
    if indented {
        let previous_indented = previous.x > prev.left + 0.8 * previous.size;
        if !previous_indented || (current.x - previous.x).abs() > 0.5 * current.size {
            return true;
        }
    }
    if (current.size - previous.size).abs() > 0.6 {
        return true;
    }
    if (previous.bold_ratio() >= 0.8) != (current.bold_ratio() >= 0.8) {
        return true;
    }
    false
}

enum OpenBlock {
    Paragraph(Vec<Run>),
    Heading {
        level: u8,
        runs: Vec<Run>,
    },
    List {
        ordered: bool,
        indent: u8,
        runs: Vec<Run>,
    },
}

fn flush_block(open: &mut Option<OpenBlock>, blocks: &mut Vec<Block>) {
    match open.take() {
        Some(OpenBlock::Paragraph(runs)) => {
            if !runs_text(&runs).trim().is_empty() {
                blocks.push(Block::Paragraph { runs });
            }
        }
        Some(OpenBlock::Heading { level, runs }) => {
            if !runs_text(&runs).trim().is_empty() {
                blocks.push(Block::Heading {
                    level: level.clamp(1, 3),
                    runs,
                });
            }
        }
        Some(OpenBlock::List {
            ordered,
            indent,
            runs,
        }) => blocks.push(Block::ListItem {
            ordered,
            indent: indent.min(4),
            runs,
        }),
        None => {}
    }
}

fn parse_flow(items: Vec<FlowItem>, body: f32, pitch: f32) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut open: Option<OpenBlock> = None;
    let mut prev: Option<FlowItem> = None;
    let paragraph_threshold = 1.45 * pitch;
    for item in items {
        let piece = &item.piece;
        let gap = prev
            .as_ref()
            .map(|previous| piece.baseline - previous.piece.baseline)
            .unwrap_or(f32::INFINITY);
        let ends_hyphen = prev
            .as_ref()
            .is_some_and(|previous| previous.piece.text.trim_end().ends_with(['-', '\u{2010}']));
        let starts_lower = piece
            .text
            .trim_start()
            .chars()
            .next()
            .is_some_and(|ch| ch.is_lowercase());
        let hyphen_join = prev.is_some()
            && ends_hyphen
            && starts_lower
            && gap <= paragraph_threshold
            && gap > 0.0;
        let ratio = piece.size / body.max(1.0);
        let marker = strip_list_marker(&piece.text);
        let large = ratio >= 1.15;
        if let Some((ordered, consumed)) = marker
            && !large
        {
            flush_block(&mut open, &mut blocks);
            let runs = strip_chars_prefix(&piece.runs, consumed);
            let indent = list_indent(piece.x - item.left);
            open = Some(OpenBlock::List {
                ordered,
                indent,
                runs,
            });
            prev = Some(item);
            continue;
        }
        // Continuación de una lista (línea envuelta del mismo elemento).
        if let Some(OpenBlock::List { runs, .. }) = &mut open
            && gap <= paragraph_threshold
            && (piece.size - body).abs() <= 0.8
        {
            append_line(runs, &piece.runs, hyphen_join);
            prev = Some(item);
            continue;
        }
        let heading = heading_level(piece, body, gap, pitch, prev.is_none());
        if let Some(level) = heading {
            if let Some(OpenBlock::Heading {
                level: current,
                runs,
            }) = &mut open
                && *current == level
                && gap <= body * 1.3
            {
                append_runs(runs, &piece.runs, Join::Space);
                prev = Some(item);
                continue;
            }
            flush_block(&mut open, &mut blocks);
            open = Some(OpenBlock::Heading {
                level,
                runs: piece.runs.clone(),
            });
            prev = Some(item);
            continue;
        }
        let start_new = match &open {
            None => true,
            Some(OpenBlock::Heading { .. }) | Some(OpenBlock::List { .. }) => true,
            Some(OpenBlock::Paragraph(_)) => {
                !hyphen_join
                    && prev.as_ref().is_none_or(|previous| {
                        paragraph_breaks(previous, &item, gap, paragraph_threshold)
                    })
            }
        };
        if start_new {
            flush_block(&mut open, &mut blocks);
            open = Some(OpenBlock::Paragraph(piece.runs.clone()));
        } else if let Some(OpenBlock::Paragraph(runs)) = &mut open {
            append_line(runs, &piece.runs, hyphen_join);
        }
        prev = Some(item);
    }
    flush_block(&mut open, &mut blocks);
    blocks
}

fn parse_rows(rows: &[Row], body: f32, pitch: f32, page_width: f32) -> Vec<Block> {
    if rows.is_empty() {
        return Vec::new();
    }
    let pieces: Vec<&Piece> = rows.iter().flat_map(|row| row.pieces.iter()).collect();
    let gutter = detect_gutter(&pieces, page_width);
    let items = flatten_rows(rows, gutter);
    parse_flow(items, body, pitch)
}

// ---------------------------------------------------------------------------
// Análisis de páginas ya extraídas (función pura)
// ---------------------------------------------------------------------------

pub(crate) fn analyze_pages(inputs: &[PageInput]) -> Vec<PageLayout> {
    let mut raw: Vec<(f32, f32, Vec<Row>)> = Vec::with_capacity(inputs.len());
    for input in inputs {
        let rows = build_rows(input.spans.clone());
        raw.push((input.width, input.height, rows));
    }
    let repeated = repeated_band_keys(&raw);
    let mut pages = Vec::with_capacity(inputs.len());
    for (input, (width, height, rows)) in inputs.iter().zip(raw.into_iter()) {
        let has_text = !input.spans.is_empty();
        let mut header: Option<String> = None;
        let mut footer: Option<String> = None;
        let mut body_rows: Vec<Row> = Vec::new();
        for row in rows {
            if let Some(band) = band_of(&row, height) {
                let text = normalize_repeated(&row_text(&row));
                if !text.is_empty() && repeated.contains(&format!("{band}:{text}")) {
                    let plain = row_text(&row);
                    if band == 'T' {
                        header.get_or_insert(plain);
                    } else {
                        footer.get_or_insert(plain);
                    }
                    continue;
                }
            }
            body_rows.push(row);
        }
        let body = estimate_body_size(&body_rows);
        let pitch = estimate_pitch(&body_rows, body);
        let mut blocks: Vec<Block> = input.images.clone();
        let mut segment: Vec<Row> = Vec::new();
        let mut index = 0usize;
        while index < body_rows.len() {
            if let Some((consumed, table)) = match_table(&body_rows, index, body) {
                if !segment.is_empty() {
                    blocks.extend(parse_rows(&segment, body, pitch, width));
                    segment.clear();
                }
                blocks.push(Block::Table { rows: table });
                index += consumed;
            } else {
                segment.push(body_rows[index].clone());
                index += 1;
            }
        }
        if !segment.is_empty() {
            blocks.extend(parse_rows(&segment, body, pitch, width));
        }
        pages.push(PageLayout {
            number: input.number,
            width: if width > 1.0 { width } else { A4_WIDTH },
            height: if height > 1.0 { height } else { A4_HEIGHT },
            blocks,
            has_text,
            header,
            footer,
        });
    }
    pages
}

// ---------------------------------------------------------------------------
// Extracción real con PDFium + lopdf
// ---------------------------------------------------------------------------

struct PageLink {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    url: String,
}

impl PageLink {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

fn resolve_object<'a>(doc: &'a Document, object: &'a Object) -> Option<&'a Object> {
    match object {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn page_dictionary(doc: &Document, page_id: ObjectId) -> Option<&Dictionary> {
    doc.get_dictionary(page_id).ok()
}

fn page_links(doc: &Document, page_id: ObjectId, page_height: f32) -> Vec<PageLink> {
    let mut links = Vec::new();
    let Some(page) = page_dictionary(doc, page_id) else {
        return links;
    };
    let Some(annots) = page
        .get(b"Annots")
        .ok()
        .and_then(|object| resolve_object(doc, object))
        .and_then(|object| object.as_array().ok())
    else {
        return links;
    };
    for annotation in annots {
        let Some(dict) = resolve_object(doc, annotation).and_then(|object| object.as_dict().ok())
        else {
            continue;
        };
        if let Ok(Object::Name(subtype)) = dict.get(b"Subtype")
            && subtype.as_slice() != b"Link"
        {
            continue;
        }
        let action = dict
            .get(b"A")
            .ok()
            .and_then(|object| resolve_object(doc, object))
            .and_then(|object| object.as_dict().ok());
        let Some(action) = action else {
            continue;
        };
        let url = match action.get(b"URI").ok() {
            Some(Object::String(bytes, _)) => decode_pdf_string(bytes),
            Some(Object::Name(name)) => String::from_utf8_lossy(name).into_owned(),
            _ => continue,
        };
        let url = url.trim().to_string();
        if url.is_empty() {
            continue;
        }
        let Some(rect) = dict
            .get(b"Rect")
            .ok()
            .and_then(|object| resolve_object(doc, object))
            .and_then(|object| object.as_array().ok())
            .filter(|rect| rect.len() >= 4)
        else {
            continue;
        };
        let value = |index: usize| -> Option<f32> {
            resolve_object(doc, &rect[index])
                .and_then(|object| object.as_float().ok())
                .filter(|value| value.is_finite())
        };
        let (Some(x1), Some(y1), Some(x2), Some(y2)) = (value(0), value(1), value(2), value(3))
        else {
            continue;
        };
        // Rect en coordenadas PDF (y hacia arriba) -> eje hacia abajo.
        let top = page_height - y1.max(y2);
        let bottom = page_height - y1.min(y2);
        links.push(PageLink {
            left: x1.min(x2),
            right: x1.max(x2),
            top,
            bottom,
            url,
        });
    }
    links
}

fn dict_i64(dict: &Dictionary, key: &[u8]) -> Option<i64> {
    dict.get(key)
        .ok()
        .and_then(|object| object.as_i64().ok())
        .or_else(|| {
            dict.get(key)
                .ok()
                .and_then(|object| object.as_float().ok())
                .map(|value| value as i64)
        })
}

fn stream_filters(dict: &Dictionary) -> Option<Vec<Vec<u8>>> {
    match dict.get(b"Filter") {
        Err(_) => Some(Vec::new()),
        Ok(Object::Name(name)) => Some(vec![name.clone()]),
        Ok(Object::Array(items)) => {
            let mut names = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Object::Name(name) => names.push(name.clone()),
                    _ => return None,
                }
            }
            Some(names)
        }
        Ok(_) => None,
    }
}

fn color_components(dict: &Dictionary) -> Option<usize> {
    match dict.get(b"ColorSpace").ok()? {
        Object::Name(name) => match name.as_slice() {
            b"DeviceRGB" | b"RGB" => Some(3),
            b"DeviceGray" | b"G" => Some(1),
            b"DeviceCMYK" | b"CMYK" => Some(4),
            _ => None,
        },
        _ => None,
    }
}

fn encode_png(width: u32, height: u32, data: &[u8], color: ExtendedColorType) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(data, width, height, color)
        .ok()?;
    Some(out)
}

/// Convierte un XObject de imagen (JPEG incrustado o mapa de bits 8 bits) en bloque.
fn extract_image_block(stream: &Stream) -> Option<Block> {
    let width = dict_i64(&stream.dict, b"Width").filter(|value| *value > 0)?;
    let height = dict_i64(&stream.dict, b"Height").filter(|value| *value > 0)?;
    if matches!(stream.dict.get(b"ImageMask"), Ok(Object::Boolean(true))) {
        return None;
    }
    let filters = stream_filters(&stream.dict)?;
    let has_dct = filters
        .iter()
        .any(|filter| filter.as_slice() == b"DCTDecode");
    if has_dct {
        if filters.len() == 1 && stream.content.starts_with(&[0xFF, 0xD8]) {
            return Some(Block::Image {
                bytes: stream.content.clone(),
                ext: "jpg",
                width: width as u32,
                height: height as u32,
            });
        }
        return None;
    }
    let supported = filters.iter().all(|filter| {
        matches!(
            filter.as_slice(),
            b"FlateDecode"
                | b"Fl"
                | b"ASCII85Decode"
                | b"A85"
                | b"ASCIIHexDecode"
                | b"AHx"
                | b"LZWDecode"
                | b"LZW"
        )
    });
    if !supported || dict_i64(&stream.dict, b"BitsPerComponent") != Some(8) {
        return None;
    }
    let components = color_components(&stream.dict)?;
    let raw = if filters.is_empty() {
        stream.content.clone()
    } else {
        stream.decompressed_content().ok()?
    };
    let expected = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(components)?;
    if expected > 100_000_000 || raw.len() < expected {
        return None;
    }
    let width = width as u32;
    let height = height as u32;
    let bytes = match components {
        1 => {
            let gray = GrayImage::from_raw(width, height, raw[..expected].to_vec())?;
            encode_png(width, height, gray.as_raw(), ExtendedColorType::L8)?
        }
        3 => encode_png(width, height, &raw[..expected], ExtendedColorType::Rgb8)?,
        4 => {
            let mut rgb = RgbImage::new(width, height);
            for (pixel, cmyk) in rgb.pixels_mut().zip(raw[..expected].chunks_exact(4)) {
                let convert = |component: u8| -> u8 {
                    let complement = u16::from(255 - component);
                    let black = u16::from(255 - cmyk[3]);
                    ((complement * black + 127) / 255) as u8
                };
                *pixel = image::Rgb([convert(cmyk[0]), convert(cmyk[1]), convert(cmyk[2])]);
            }
            encode_png(width, height, rgb.as_raw(), ExtendedColorType::Rgb8)?
        }
        _ => return None,
    };
    Some(Block::Image {
        bytes,
        ext: "png",
        width,
        height,
    })
}

fn page_images(doc: &Document, page_id: ObjectId) -> Vec<Block> {
    let mut images = Vec::new();
    let mut current = Some(page_id);
    let mut seen = HashSet::new();
    let mut resources: Option<&Dictionary> = None;
    while let Some(id) = current {
        if !seen.insert(id) {
            break;
        }
        let Ok(dict) = doc.get_dictionary(id) else {
            break;
        };
        if let Ok(value) = dict.get(b"Resources")
            && let Some(Object::Dictionary(found)) = resolve_object(doc, value)
        {
            resources = Some(found);
            break;
        }
        current = dict.get(b"Parent").ok().and_then(|p| p.as_reference().ok());
    }
    let Some(resources) = resources else {
        return images;
    };
    let Some(xobjects) = resources
        .get(b"XObject")
        .ok()
        .and_then(|object| resolve_object(doc, object))
        .and_then(|object| object.as_dict().ok())
    else {
        return images;
    };
    let mut visited: HashSet<ObjectId> = HashSet::new();
    for (_, value) in xobjects.iter() {
        if let Ok(id) = value.as_reference()
            && !visited.insert(id)
        {
            continue;
        }
        let Some(stream) = resolve_object(doc, value).and_then(|object| match object {
            Object::Stream(stream) => Some(stream),
            _ => None,
        }) else {
            continue;
        };
        let is_image = matches!(
            stream.dict.get(b"Subtype"),
            Ok(Object::Name(name)) if name.as_slice() == b"Image"
        );
        if !is_image {
            continue;
        }
        if let Some(block) = extract_image_block(stream) {
            images.push(block);
        }
    }
    images
}

/// Analiza las páginas indicadas (1-based) de un PDF: glifos y páginas escaneadas con
/// PDFium; enlaces e imágenes incrustadas con lopdf.
pub(crate) fn analyze<F>(
    pdf_bytes: &[u8],
    pages: &[u32],
    mut on_page: F,
) -> Result<Vec<PageLayout>, ToolError>
where
    F: FnMut(usize, usize) -> Result<(), ToolError>,
{
    let raw_pages = pdfium::extract_pages(pdf_bytes, pages, &mut on_page).map_err(|error| {
        if matches!(error, ToolError::Cancelled) {
            error
        } else {
            logging::warn(&format!(
                "layout: no se pudo leer el PDF con PDFium: {error}"
            ));
            ToolError::failed("No se pudo leer el PDF.")
        }
    })?;
    let document = Document::load_mem(pdf_bytes).ok();
    let page_map = document.as_ref().map(|doc| doc.get_pages());
    let mut inputs = Vec::with_capacity(raw_pages.len());
    let mut scanned_pages: Vec<(usize, u32)> = Vec::new();
    for (index, page) in raw_pages.into_iter().enumerate() {
        let length = page.glyphs.len();
        let mut spans = Vec::with_capacity(length);
        let mut images: Vec<Block> = Vec::new();
        let page_id = page_map
            .as_ref()
            .and_then(|map| map.get(&page.number).copied());
        let links = match (document.as_ref(), page_id) {
            (Some(doc), Some(page_id)) => page_links(doc, page_id, page.height),
            _ => Vec::new(),
        };
        for glyph in page.glyphs {
            let center_x = (glyph.left + glyph.right) / 2.0;
            let center_y = (glyph.top + glyph.bottom) / 2.0;
            let url = links
                .iter()
                .find(|link| link.contains(center_x, center_y))
                .map(|link| link.url.clone());
            spans.push(Span {
                text: glyph.ch.to_string(),
                x: glyph.left,
                y: glyph.baseline,
                width: glyph.right - glyph.left,
                size: glyph.size,
                bold: glyph.bold,
                italic: glyph.italic,
                url,
            });
        }
        if spans.is_empty() {
            // Página sin texto (escaneada): se añade renderizada a 96 ppp como imagen.
            scanned_pages.push((index, page.number));
        } else if let (Some(doc), Some(page_id)) = (document.as_ref(), page_id) {
            images = page_images(doc, page_id);
        }
        inputs.push(PageInput {
            number: page.number,
            width: page.width,
            height: page.height,
            spans,
            images,
        });
    }
    if !scanned_pages.is_empty() {
        for (index, number) in scanned_pages {
            let rendered = pdfium::render_pages(pdf_bytes, &[number], 96, |_, _| Ok(()));
            match rendered {
                Ok(mut pages) => {
                    if let Some((_, image)) = pages.pop() {
                        let (width, height) = (image.width(), image.height());
                        if let Some(bytes) =
                            encode_png(width, height, image.as_raw(), ExtendedColorType::Rgb8)
                        {
                            inputs[index].images = vec![Block::Image {
                                bytes,
                                ext: "png",
                                width,
                                height,
                            }];
                        }
                    }
                }
                Err(error) => {
                    logging::warn(&format!(
                        "layout: no se pudo renderizar la página {number} sin texto: {error}"
                    ));
                }
            }
        }
    }
    Ok(analyze_pages(&inputs))
}

// ---------------------------------------------------------------------------
// Render de bloques a Markdown
// ---------------------------------------------------------------------------

/// Imagen generada junto al Markdown (`imagen-N.ext`).
#[derive(Clone, Debug)]
pub(crate) struct MarkdownImage {
    pub name: String,
    pub bytes: Vec<u8>,
}

fn escape_markdown(text: &str, line_break: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' | '*' | '_' | '[' | ']' | '#' | '|' | '`' | '<' | '>' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => out.push_str(line_break),
            _ => out.push(ch),
        }
    }
    out
}

fn runs_markdown_with(runs: &[Run], line_break: &str) -> String {
    let mut out = String::new();
    for run in runs {
        let escaped = escape_markdown(&run.text, line_break);
        if escaped.is_empty() {
            continue;
        }
        let leading_len = escaped.len() - escaped.trim_start().len();
        let trailing_len = escaped.len() - escaped.trim_end().len();
        let core_end = escaped.len().saturating_sub(trailing_len).max(leading_len);
        let leading = &escaped[..leading_len];
        let trailing = &escaped[core_end..];
        let core = &escaped[leading_len..core_end];
        if core.is_empty() {
            out.push_str(&escaped);
            continue;
        }
        let mut inner = core.to_string();
        if run.bold && run.italic {
            inner = format!("***{inner}***");
        } else if run.bold {
            inner = format!("**{inner}**");
        } else if run.italic {
            inner = format!("*{inner}*");
        }
        if let Some(url) = run.url.as_deref() {
            let destination = if url.contains([' ', '(', ')']) {
                format!("<{url}>")
            } else {
                url.to_string()
            };
            inner = format!("[{inner}]({destination})");
        }
        out.push_str(leading);
        out.push_str(&inner);
        out.push_str(trailing);
    }
    out
}

fn runs_markdown(runs: &[Run]) -> String {
    runs_markdown_with(runs, " ")
}

fn cell_markdown(runs: &[Run]) -> String {
    runs_markdown_with(runs, "<br>")
}

fn table_markdown(rows: &[Vec<Vec<Run>>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return String::new();
    }
    let mut lines = Vec::with_capacity(rows.len() + 1);
    let format_row = |row: &Vec<Vec<Run>>| -> String {
        let cells: Vec<String> = (0..columns)
            .map(|index| {
                row.get(index)
                    .map(|runs| cell_markdown(runs))
                    .unwrap_or_default()
            })
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    lines.push(format_row(&rows[0]));
    lines.push(format!("| {} |", vec!["---"; columns].join(" | ")));
    for row in rows.iter().skip(1) {
        lines.push(format_row(row));
    }
    lines.join("\n")
}

fn markdown_destination(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        return name.to_string();
    }
    let path = format!("{folder}/{name}");
    if path.contains([' ', '(', ')']) {
        format!("<{path}>")
    } else {
        path
    }
}

/// Convierte bloques a Markdown GFM; devuelve el texto y las imágenes a guardar.
pub(crate) fn blocks_to_markdown(
    blocks: &[Block],
    image_folder: &str,
) -> (String, Vec<MarkdownImage>) {
    let mut parts: Vec<String> = Vec::new();
    let mut images: Vec<MarkdownImage> = Vec::new();
    for block in blocks {
        let rendered = match block {
            Block::Heading { level, runs } => {
                let hashes = "#".repeat((*level).clamp(1, 3) as usize);
                // Los títulos ya son negrita en Markdown; se omite `**` en sus runs.
                let plain: Vec<Run> = runs
                    .iter()
                    .map(|run| Run {
                        bold: false,
                        ..run.clone()
                    })
                    .collect();
                format!("{hashes} {}", runs_markdown(&plain))
            }
            Block::Paragraph { runs } => runs_markdown(runs),
            Block::ListItem {
                ordered,
                indent,
                runs,
            } => {
                let pad = "  ".repeat((*indent).min(4) as usize);
                let marker = if *ordered { "1. " } else { "- " };
                format!("{pad}{marker}{}", runs_markdown(runs))
            }
            Block::Table { rows } => table_markdown(rows),
            Block::Image { bytes, ext, .. } => {
                let number = images.len() + 1;
                let name = format!("imagen-{number}.{ext}");
                images.push(MarkdownImage {
                    name: name.clone(),
                    bytes: bytes.clone(),
                });
                let destination = markdown_destination(image_folder, &name);
                format!("![Imagen {number}]({destination})")
            }
            Block::PageBreak => "---".to_string(),
        };
        let rendered = rendered.trim_end().to_string();
        if !rendered.is_empty() {
            parts.push(rendered);
        }
    }
    (parts.join("\n\n"), images)
}

#[cfg(test)]
#[path = "../../tests/unit/layout_tests.rs"]
mod tests;
