//! Conversores de documentos: Word a PDF, DOCX a TXT, TXT a PDF y Markdown a PDF.

use dux_contracts::tool::{
    FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;

use super::docxutil::{self, DocxParagraph};
use super::pdfutil::{
    A4_MARGIN, FontKind, PdfBuilder, TextPage, decode_text, fmt_number, pdf_literal, rgb_operators,
};
use super::{
    FILTER_DOCX, FILTER_MD, FILTER_PDF, FILTER_TXT, descriptor, read_bytes, required_path,
    resolve_output, write_bytes,
};

pub(crate) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(WordToPdf),
        Box::new(DocxToTxt),
        Box::new(TxtToPdf),
        Box::new(MarkdownToPdf),
    ]
}

// ---------------------------------------------------------------------------
// Flujo de texto con saltos de página
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    kind: FontKind,
    size: f32,
    color: (u8, u8, u8),
}

impl Style {
    fn regular(size: f32, color: (u8, u8, u8)) -> Self {
        Self {
            kind: FontKind::Regular,
            size,
            color,
        }
    }
}

#[derive(Clone, Debug)]
struct Span {
    text: String,
    style: Style,
}

impl Span {
    fn new(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

struct Word {
    text: String,
    style: Style,
    gap: f32,
    width: f32,
}

struct RawToken {
    text: String,
    style: Style,
    space_before: bool,
}

fn tokenize(spans: &[Span]) -> Vec<RawToken> {
    let mut tokens: Vec<RawToken> = Vec::new();
    let mut pending_space = false;
    for span in spans {
        for ch in span.text.chars() {
            if ch.is_whitespace() {
                if !tokens.is_empty() {
                    pending_space = true;
                }
                continue;
            }
            if let Some(last) = tokens.last_mut()
                && !pending_space
                && last.style == span.style
            {
                last.text.push(ch);
            } else {
                tokens.push(RawToken {
                    text: ch.to_string(),
                    style: span.style,
                    space_before: pending_space,
                });
            }
            pending_space = false;
        }
    }
    tokens
}

fn word_pieces(word: &str, style: Style, max_width: f32) -> Vec<String> {
    if style.kind.text_width(word, style.size) <= max_width {
        return vec![word.to_string()];
    }
    let mut pieces = Vec::new();
    let mut current = String::new();
    let mut width = 0.0;
    for ch in word.chars() {
        let char_width = style.kind.char_width(ch, style.size);
        if !current.is_empty() && width + char_width > max_width {
            pieces.push(std::mem::take(&mut current));
            width = 0.0;
        }
        current.push(ch);
        width += char_width;
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    pieces
}

fn layout_spans(spans: &[Span], max_width: f32) -> Vec<Vec<Word>> {
    let max_width = max_width.max(20.0);
    let mut lines: Vec<Vec<Word>> = Vec::new();
    let mut current: Vec<Word> = Vec::new();
    let mut current_width = 0.0f32;
    for token in tokenize(spans) {
        for (piece_index, piece) in word_pieces(&token.text, token.style, max_width)
            .into_iter()
            .enumerate()
        {
            let width = token.style.kind.text_width(&piece, token.style.size);
            let wants_space = piece_index == 0 && token.space_before;
            let space_width = token.style.kind.char_width(' ', token.style.size);
            let gap = if current.is_empty() {
                0.0
            } else if wants_space {
                space_width
            } else {
                0.0
            };
            if !current.is_empty() && current_width + gap + width > max_width {
                lines.push(std::mem::take(&mut current));
                current_width = 0.0;
            }
            let gap = if current.is_empty() {
                0.0
            } else if wants_space {
                space_width
            } else {
                0.0
            };
            current_width += gap + width;
            current.push(Word {
                text: piece,
                style: token.style,
                gap,
                width,
            });
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

struct FlowWriter {
    builder: PdfBuilder,
    page: TextPage,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    y: f32,
}

impl FlowWriter {
    fn new() -> Self {
        let page = TextPage::a4();
        let top = A4_MARGIN;
        Self {
            builder: PdfBuilder::new(),
            page,
            left: A4_MARGIN,
            right: A4_MARGIN,
            top,
            bottom: A4_MARGIN,
            y: top,
        }
    }

    fn usable_width(&self) -> f32 {
        self.page.width - self.left - self.right
    }

    fn new_page(&mut self) {
        let previous = std::mem::replace(&mut self.page, TextPage::a4());
        self.builder.push_page(previous);
        self.y = self.top;
    }

    fn ensure(&mut self, height: f32) {
        if self.page.height - self.bottom - self.y < height && self.y > self.top + 0.1 {
            self.new_page();
        }
    }

    fn blank(&mut self, height: f32) {
        self.ensure(height);
        self.y += height;
    }

    /// Dibuja un bloque de spans con salto de línea y sangría izquierda.
    fn draw_spans(&mut self, spans: &[Span], indent: f32, right_extra: f32, space_after: f32) {
        let max_width = (self.usable_width() - indent - right_extra).max(30.0);
        let lines = layout_spans(spans, max_width);
        if lines.is_empty() {
            self.blank(space_after);
            return;
        }
        for line in lines {
            let max_size = line
                .iter()
                .map(|word| word.style.size)
                .fold(0.0f32, f32::max)
                .max(6.0);
            let line_height = max_size * 1.45;
            self.ensure(line_height);
            let baseline = self.y + max_size * 0.95;
            let color = line
                .last()
                .map(|word| word.style.color)
                .unwrap_or((30, 30, 30));
            self.draw_words(baseline, color, self.left + indent, &line);
            self.y += line_height;
        }
        self.y += space_after;
    }

    /// Dibuja las palabras de una línea en un único objeto de texto PDF.
    fn draw_words(&mut self, baseline_top: f32, color: (u8, u8, u8), start_x: f32, words: &[Word]) {
        if words.is_empty() {
            return;
        }
        let baseline = self.page.height - baseline_top;
        let mut ops: Vec<u8> = Vec::new();
        ops.extend_from_slice(b"q ");
        ops.extend_from_slice(rgb_operators(color).as_bytes());
        ops.extend_from_slice(b" rg BT\n");
        let mut current_font: Option<(FontKind, f32)> = None;
        let mut x = start_x;
        for word in words {
            let draw_x = x;
            let has_space = word.gap > 0.0;
            x += word.gap + word.width;
            let font_key = (word.style.kind, word.style.size);
            if current_font != Some(font_key) {
                ops.extend_from_slice(
                    format!(
                        "/{} {} Tf\n",
                        word.style.kind.pdf_name(),
                        fmt_number(word.style.size)
                    )
                    .as_bytes(),
                );
                current_font = Some(font_key);
            }
            ops.extend_from_slice(
                format!(
                    "1 0 0 1 {} {} Tm\n",
                    fmt_number(draw_x),
                    fmt_number(baseline)
                )
                .as_bytes(),
            );
            let text = if has_space {
                format!(" {}", word.text)
            } else {
                word.text.clone()
            };
            ops.extend_from_slice(&pdf_literal(&text));
            ops.extend_from_slice(b" Tj\n");
        }
        ops.extend_from_slice(b"ET Q\n");
        self.page.ops.extend_from_slice(&ops);
    }

    /// Línea monoespaciada con sangría y espacios iniciales conservados.
    fn draw_mono_line(
        &mut self,
        text: &str,
        indent: f32,
        size: f32,
        color: (u8, u8, u8),
        background: Option<(u8, u8, u8)>,
    ) {
        let available = (self.usable_width() - indent).max(30.0);
        let char_width = (size * 0.6).max(1.0);
        let mut chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            chars.push(' ');
        }
        let max_chars = ((available / char_width).floor() as usize).max(1);
        let line_height = size * 1.55;
        for chunk in chars.chunks(max_chars) {
            self.ensure(line_height);
            if let Some(fill) = background {
                self.page.fill_rect(
                    self.left + indent - 6.0,
                    self.y,
                    available + 12.0,
                    line_height,
                    fill,
                );
            }
            let content: String = chunk.iter().collect();
            let baseline = self.y + size * 1.08;
            self.page.draw_text(
                FontKind::Mono,
                size,
                self.left + indent,
                baseline,
                color,
                &content,
            );
            self.y += line_height;
        }
    }

    fn rule(&mut self) {
        self.ensure(12.0);
        self.page.fill_rect(
            self.left,
            self.y + 4.0,
            self.usable_width(),
            0.7,
            (205, 205, 205),
        );
        self.y += 12.0;
    }

    fn finish(mut self) -> PdfBuilder {
        if !self.page.ops.is_empty() || self.builder.is_empty() {
            self.builder.push_page(self.page);
        }
        self.builder
    }
}

// ---------------------------------------------------------------------------
// Word (.docx) a PDF
// ---------------------------------------------------------------------------

struct WordToPdf;

/// Convierte párrafos DOCX en contenido PDF respetando saltos y formato básico.
fn write_docx_flow(paragraphs: &[DocxParagraph]) -> FlowWriter {
    let mut flow = FlowWriter::new();
    for paragraph in paragraphs {
        // Saltos manuales dentro de un run y celdas de tabla con tabuladores.
        let mut lines: Vec<Vec<Span>> = vec![Vec::new()];
        for run in &paragraph.runs {
            let text = run.text.replace('\t', "  |  ");
            for (index, piece) in text.split('\n').enumerate() {
                if index > 0 {
                    lines.push(Vec::new());
                }
                if piece.is_empty() {
                    continue;
                }
                let style = Style {
                    kind: FontKind::from_style(run.bold, run.italic),
                    size: run.size.unwrap_or(11.0).clamp(6.0, 72.0),
                    color: (30, 30, 30),
                };
                if let Some(line) = lines.last_mut() {
                    line.push(Span::new(piece, style));
                }
            }
        }
        let has_text = lines.iter().any(|line| !line.is_empty());
        if !has_text {
            flow.blank(12.0);
            continue;
        }
        for line in &lines {
            if line.is_empty() {
                flow.blank(7.0);
            } else {
                flow.draw_spans(line, 0.0, 0.0, 0.0);
            }
        }
        flow.blank(5.0);
    }
    flow
}

impl Tool for WordToPdf {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("doc.word_to_pdf", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_DOCX),
                    "tools.doc.word_to_pdf.field.file",
                )
                .required()
                .hint("tools.doc.word_to_pdf.field.file.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.doc.word_to_pdf.field.output",
                )
                .hint("tools.doc.word_to_pdf.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un documento Word (.docx)")?;
        let bytes = read_bytes(&source)?;
        let message = t("tools.doc.word_to_pdf.progress");
        ctx.progress(0.2, &message);
        let paragraphs = docxutil::read_docx_paragraphs(&bytes)?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let flow = write_docx_flow(&paragraphs);
        let builder = flow.finish();
        let output = resolve_output(&source, input.text("output"), "pdf", "-convertido")?;
        let (pages, _) = builder.save(&output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.doc.word_to_pdf.out.paragraphs"),
            paragraphs.len(),
            t("tools.doc.word_to_pdf.out.pages"),
            pages,
            t("tools.doc.word_to_pdf.out.output"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
    }
}

// ---------------------------------------------------------------------------
// DOCX a TXT
// ---------------------------------------------------------------------------

struct DocxToTxt;

impl Tool for DocxToTxt {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("doc.docx_to_txt", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_DOCX),
                    "tools.doc.docx_to_txt.field.file",
                )
                .required(),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_TXT),
                    "tools.doc.docx_to_txt.field.output",
                )
                .hint("tools.doc.docx_to_txt.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un documento Word (.docx)")?;
        let bytes = read_bytes(&source)?;
        let message = t("tools.doc.docx_to_txt.progress");
        ctx.progress(0.2, &message);
        let paragraphs = docxutil::read_docx_paragraphs(&bytes)?;
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let mut lines = Vec::with_capacity(paragraphs.len());
        for paragraph in &paragraphs {
            lines.push(paragraph.plain_text());
        }
        let content = lines.join("\n");
        let output = resolve_output(&source, input.text("output"), "txt", "-texto")?;
        write_bytes(&output, content.as_bytes())?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.doc.docx_to_txt.out.paragraphs"),
            paragraphs.len(),
            t("tools.doc.docx_to_txt.out.output"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
    }
}

// ---------------------------------------------------------------------------
// TXT a PDF
// ---------------------------------------------------------------------------

struct TxtToPdf;

impl Tool for TxtToPdf {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("doc.txt_to_pdf", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_TXT),
                    "tools.doc.txt_to_pdf.field.file",
                )
                .required()
                .hint("tools.doc.txt_to_pdf.field.file.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.doc.txt_to_pdf.field.output",
                )
                .hint("tools.doc.txt_to_pdf.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un archivo de texto (.txt)")?;
        let bytes = read_bytes(&source)?;
        let message = t("tools.doc.txt_to_pdf.progress");
        ctx.progress(0.2, &message);
        let decoded = decode_text(&bytes);
        let normalized = decoded.replace("\r\n", "\n").replace('\r', "\n");
        let style = Style::regular(11.0, (30, 30, 30));
        let mut flow = FlowWriter::new();
        for (index, raw_line) in normalized.split('\n').enumerate() {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            if index % 200 == 0 {
                ctx.progress(0.2, &message);
            }
            let line = raw_line.replace('\t', "    ");
            if line.trim().is_empty() {
                flow.blank(8.0);
            } else {
                flow.draw_spans(&[Span::new(line, style)], 0.0, 0.0, 0.0);
            }
        }
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let builder = flow.finish();
        let output = resolve_output(&source, input.text("output"), "pdf", "-convertido")?;
        let (pages, _) = builder.save(&output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.doc.txt_to_pdf.out.pages"),
            pages,
            t("tools.doc.txt_to_pdf.out.output"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
    }
}

// ---------------------------------------------------------------------------
// Markdown a PDF
// ---------------------------------------------------------------------------

struct MarkdownToPdf;

#[derive(Clone, Copy)]
struct InlineBase {
    bold: bool,
    italic: bool,
    size: f32,
    color: (u8, u8, u8),
}

fn flush_inline(
    buffer: &mut String,
    spans: &mut Vec<Span>,
    base: InlineBase,
    bold: bool,
    italic: bool,
    mono: bool,
) {
    if buffer.is_empty() {
        return;
    }
    let style = if mono {
        Style {
            kind: FontKind::Mono,
            size: (base.size * 0.9).max(6.0),
            color: base.color,
        }
    } else {
        Style {
            kind: FontKind::from_style(base.bold ^ bold, base.italic ^ italic),
            size: base.size,
            color: base.color,
        }
    };
    let piece = std::mem::take(buffer);
    if let Some(last) = spans.last_mut()
        && last.style == style
    {
        last.text.push_str(&piece);
    } else {
        spans.push(Span::new(piece, style));
    }
}

/// Subconjunto de Markdown en línea: `**negrita**`, `*cursiva*` y `` `código` ``.
fn parse_inline(text: &str, base: InlineBase) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<Span> = Vec::new();
    let mut buffer = String::new();
    let mut bold = false;
    let mut italic = false;
    let mut mono = false;
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if mono {
            if ch == '`' {
                mono = false;
                flush_inline(&mut buffer, &mut spans, base, bold, italic, mono);
            } else {
                buffer.push(ch);
            }
            index += 1;
            continue;
        }
        match ch {
            '`' => {
                flush_inline(&mut buffer, &mut spans, base, bold, italic, mono);
                mono = true;
                index += 1;
            }
            '*' => {
                if index + 1 < chars.len() && chars[index + 1] == '*' {
                    flush_inline(&mut buffer, &mut spans, base, bold, italic, mono);
                    bold = !bold;
                    index += 2;
                } else {
                    flush_inline(&mut buffer, &mut spans, base, bold, italic, mono);
                    italic = !italic;
                    index += 1;
                }
            }
            _ => {
                buffer.push(ch);
                index += 1;
            }
        }
    }
    flush_inline(&mut buffer, &mut spans, base, bold, italic, mono);
    spans
}

fn heading_size(level: usize) -> f32 {
    match level {
        1 => 24.0,
        2 => 19.0,
        3 => 15.0,
        4 => 13.0,
        _ => 11.5,
    }
}

fn is_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3
        && (trimmed.chars().all(|ch| ch == '-')
            || trimmed.chars().all(|ch| ch == '*')
            || trimmed.chars().all(|ch| ch == '_'))
}

fn ordered_marker(line: &str) -> Option<(String, &str)> {
    let (digits, rest) = line.split_once('.')?;
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let rest = rest.strip_prefix(' ')?;
    Some((format!("{digits}."), rest))
}

fn flush_markdown_paragraph(flow: &mut FlowWriter, paragraph: &mut Vec<String>) {
    if paragraph.is_empty() {
        return;
    }
    let joined = paragraph.join(" ");
    paragraph.clear();
    let spans = parse_inline(
        &joined,
        InlineBase {
            bold: false,
            italic: false,
            size: 11.0,
            color: (30, 30, 30),
        },
    );
    flow.draw_spans(&spans, 0.0, 0.0, 7.0);
}

fn render_markdown(text: &str) -> FlowWriter {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut flow = FlowWriter::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let raw = lines[index];
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            index += 1;
            let mut code_lines: Vec<&str> = Vec::new();
            while index < lines.len() && !lines[index].trim().starts_with("```") {
                code_lines.push(lines[index]);
                index += 1;
            }
            if index < lines.len() {
                index += 1;
            }
            for code_line in code_lines {
                flow.draw_mono_line(code_line, 14.0, 9.5, (45, 50, 60), Some((243, 244, 246)));
            }
            flow.blank(6.0);
            continue;
        }
        if trimmed.is_empty() {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            index += 1;
            continue;
        }
        let hashes = trimmed.chars().take_while(|&ch| ch == '#').count();
        if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            let heading_text = trimmed[hashes..].trim();
            let size = heading_size(hashes);
            let spans = parse_inline(
                heading_text,
                InlineBase {
                    bold: true,
                    italic: false,
                    size,
                    color: (17, 24, 39),
                },
            );
            flow.ensure(size * 2.2);
            flow.y += 6.0;
            flow.draw_spans(&spans, 0.0, 0.0, 8.0);
            index += 1;
            continue;
        }
        if is_rule(trimmed) {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            flow.rule();
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            let quote = rest.trim();
            let spans = parse_inline(
                quote,
                InlineBase {
                    bold: false,
                    italic: true,
                    size: 10.5,
                    color: (95, 99, 108),
                },
            );
            flow.draw_spans(&spans, 16.0, 0.0, 6.0);
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            let mut spans = vec![Span::new("•", Style::regular(11.0, (80, 80, 80)))];
            spans.extend(parse_inline(
                rest.trim(),
                InlineBase {
                    bold: false,
                    italic: false,
                    size: 11.0,
                    color: (30, 30, 30),
                },
            ));
            flow.draw_spans(&spans, 18.0, 0.0, 4.0);
            index += 1;
            continue;
        }
        if let Some((marker, rest)) = ordered_marker(trimmed) {
            flush_markdown_paragraph(&mut flow, &mut paragraph);
            let mut spans = vec![Span::new(marker, Style::regular(11.0, (80, 80, 80)))];
            spans.extend(parse_inline(
                rest.trim(),
                InlineBase {
                    bold: false,
                    italic: false,
                    size: 11.0,
                    color: (30, 30, 30),
                },
            ));
            flow.draw_spans(&spans, 18.0, 0.0, 4.0);
            index += 1;
            continue;
        }
        paragraph.push(trimmed.to_string());
        index += 1;
    }
    flush_markdown_paragraph(&mut flow, &mut paragraph);
    flow
}

impl Tool for MarkdownToPdf {
    fn descriptor(&self) -> ToolDescriptor {
        descriptor!("doc.markdown_to_pdf", || {
            vec![
                ToolField::new(
                    "file",
                    FieldKind::File(FILTER_MD),
                    "tools.doc.markdown_to_pdf.field.file",
                )
                .required()
                .hint("tools.doc.markdown_to_pdf.field.file.hint"),
                ToolField::new(
                    "output",
                    FieldKind::SaveFile(FILTER_PDF),
                    "tools.doc.markdown_to_pdf.field.output",
                )
                .hint("tools.doc.markdown_to_pdf.field.output.hint"),
            ]
        })
    }

    fn run(&self, input: &ToolInput, ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let source = required_path(input, "file", "selecciona un documento Markdown (.md)")?;
        let bytes = read_bytes(&source)?;
        let message = t("tools.doc.markdown_to_pdf.progress");
        ctx.progress(0.2, &message);
        let decoded = decode_text(&bytes);
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let builder = render_markdown(&decoded).finish();
        let output = resolve_output(&source, input.text("output"), "pdf", "-convertido")?;
        let (pages, _) = builder.save(&output)?;
        ctx.progress(1.0, &message);
        let text = format!(
            "{}: {}\n{}: {}",
            t("tools.doc.markdown_to_pdf.out.pages"),
            pages,
            t("tools.doc.markdown_to_pdf.out.output"),
            output.display()
        );
        Ok(ToolOutput::mixed(Some(text), vec![output], None))
    }
}
