//! Herramientas de texto: contadores, mayúsculas/minúsculas, buscar y reemplazar, diff y Lorem Ipsum.

use std::sync::OnceLock;

use dux_contracts::result::{CodeView, DiffView, ResultView, StatItem, StatsView};
use dux_contracts::tool::{
    Category, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput,
    ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;
use similar::{Algorithm, ChangeTag, TextDiff};

const CATEGORIES: &[Category] = &[Category::Text];

/// Construye la etiqueta traducida de un resultado: `"Etiqueta: valor"`.
fn labeled(label_key: &str, value: impl std::fmt::Display) -> String {
    format!("{}: {value}", t(label_key))
}

/// Vista de una sola tarjeta héroe con la etiqueta ya traducida y la cifra.
fn single_stat(label: String, value: usize) -> ResultView {
    ResultView::Stats(StatsView {
        items: vec![StatItem::new(label, value.to_string()).hero()],
    })
}

/// Vista de texto monoespaciado con título opcional.
fn code_view(title: Option<String>, source: &str) -> ResultView {
    ResultView::Code(CodeView {
        title,
        source: source.to_string(),
    })
}

/// Falla si el texto está vacío o solo tiene espacios.
fn non_empty<'a>(input: &'a ToolInput, key: &str, message: &str) -> Result<&'a str, ToolError> {
    if input.text(key).trim().is_empty() {
        return Err(ToolError::invalid(message));
    }
    Ok(input.text(key))
}

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(WordCount),
        Box::new(CharCount),
        Box::new(LineCount),
        Box::new(ParagraphCount),
        Box::new(Uppercase),
        Box::new(Lowercase),
        Box::new(FindReplace),
        Box::new(Diff),
        Box::new(LoremIpsum),
    ]
}

struct WordCount;

impl Tool for WordCount {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.word_count",
            name_key: "tools.text.word_count.title",
            description_key: "tools.text.word_count.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.word_count.field.text",
                    )
                    .placeholder("tools.text.word_count.field.text.placeholder")
                    .hint("tools.text.word_count.field.text.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let count = input.text("text").split_whitespace().count();
        let label = t("tools.text.word_count.out.words");
        let text = format!("{label}: {count}");
        Ok(ToolOutput::text(&text).with_view(single_stat(label, count)))
    }
}

struct CharCount;

impl Tool for CharCount {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.char_count",
            name_key: "tools.text.char_count.title",
            description_key: "tools.text.char_count.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.char_count.field.text",
                    )
                    .placeholder("tools.text.char_count.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = input.text("text");
        let with_spaces = text.chars().count();
        let without_spaces = text.chars().filter(|ch| !ch.is_whitespace()).count();
        let with_label = t("tools.text.char_count.out.with_spaces");
        let without_label = t("tools.text.char_count.out.without_spaces");
        let output = format!("{with_label}: {with_spaces}\n{without_label}: {without_spaces}");
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(with_label, with_spaces.to_string()).hero(),
                StatItem::new(without_label, without_spaces.to_string()),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
    }
}

struct LineCount;

impl Tool for LineCount {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.line_count",
            name_key: "tools.text.line_count.title",
            description_key: "tools.text.line_count.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.line_count.field.text",
                    )
                    .placeholder("tools.text.line_count.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let count = input.text("text").lines().count();
        let label = t("tools.text.line_count.out.lines");
        let text = format!("{label}: {count}");
        Ok(ToolOutput::text(&text).with_view(single_stat(label, count)))
    }
}

struct ParagraphCount;

impl Tool for ParagraphCount {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.paragraph_count",
            name_key: "tools.text.paragraph_count.title",
            description_key: "tools.text.paragraph_count.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.paragraph_count.field.text",
                    )
                    .placeholder("tools.text.paragraph_count.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = input.text("text");
        let mut paragraphs = 0usize;
        let mut inside = false;
        for line in text.lines() {
            if line.trim().is_empty() {
                inside = false;
            } else if !inside {
                inside = true;
                paragraphs += 1;
            }
        }
        let label = t("tools.text.paragraph_count.out.paragraphs");
        let text = format!("{label}: {paragraphs}");
        Ok(ToolOutput::text(&text).with_view(single_stat(label, paragraphs)))
    }
}

struct Uppercase;

impl Tool for Uppercase {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.uppercase",
            name_key: "tools.text.uppercase.title",
            description_key: "tools.text.uppercase.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.uppercase.field.text",
                    )
                    .required()
                    .placeholder("tools.text.uppercase.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = non_empty(input, "text", "el texto está vacío")?;
        let converted = text.to_uppercase();
        Ok(ToolOutput::text(&converted).with_view(code_view(None, &converted)))
    }
}

struct Lowercase;

impl Tool for Lowercase {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.lowercase",
            name_key: "tools.text.lowercase.title",
            description_key: "tools.text.lowercase.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.lowercase.field.text",
                    )
                    .required()
                    .placeholder("tools.text.lowercase.field.text.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = non_empty(input, "text", "el texto está vacío")?;
        let converted = text.to_lowercase();
        Ok(ToolOutput::text(&converted).with_view(code_view(None, &converted)))
    }
}

struct FindReplace;

impl Tool for FindReplace {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.find_replace",
            name_key: "tools.text.find_replace.title",
            description_key: "tools.text.find_replace.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "text",
                        FieldKind::Multiline,
                        "tools.text.find_replace.field.text",
                    )
                    .required()
                    .placeholder("tools.text.find_replace.field.text.placeholder"),
                    ToolField::new(
                        "find",
                        FieldKind::Text,
                        "tools.text.find_replace.field.find",
                    )
                    .required()
                    .placeholder("tools.text.find_replace.field.find.placeholder"),
                    ToolField::new(
                        "replace",
                        FieldKind::Text,
                        "tools.text.find_replace.field.replace",
                    )
                    .placeholder("tools.text.find_replace.field.replace.placeholder"),
                    ToolField::new(
                        "case_sensitive",
                        FieldKind::Bool,
                        "tools.text.find_replace.field.case_sensitive",
                    )
                    .default_value("false"),
                    ToolField::new(
                        "whole_word",
                        FieldKind::Bool,
                        "tools.text.find_replace.field.whole_word",
                    )
                    .default_value("false")
                    .hint("tools.text.find_replace.field.whole_word.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = non_empty(input, "text", "el texto está vacío")?;
        let find = input.text("find");
        if find.is_empty() {
            return Err(ToolError::invalid("el texto a buscar está vacío"));
        }
        let replacement = input.text("replace");
        let case_sensitive = input.bool("case_sensitive");
        let whole_word = input.bool("whole_word");
        let (replaced, count) =
            find_and_replace(text, find, replacement, case_sensitive, whole_word);
        let count_label = labeled("tools.text.find_replace.out.replacements", count);
        let output = format!("{replaced}\n\n{count_label}");
        Ok(ToolOutput::text(&output).with_view(code_view(Some(count_label), &replaced)))
    }
}

/// Busca y reemplaza sin recursividad (el reemplazo no se vuelve a buscar).
fn find_and_replace(
    text: &str,
    find: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> (String, usize) {
    let (haystack, map) = if case_sensitive {
        (text.to_string(), (0..=text.len()).collect::<Vec<_>>())
    } else {
        lowercase_with_map(text)
    };
    let needle = if case_sensitive {
        find.to_string()
    } else {
        find.to_lowercase()
    };
    let mut result = String::with_capacity(text.len());
    let mut last = 0usize;
    let mut count = 0usize;
    for (start, matched) in haystack.match_indices(&needle) {
        let end = start + matched.len();
        let original_start = map[start];
        let original_end = map[end];
        if original_start < last {
            continue;
        }
        if whole_word && !is_whole_word(text, original_start, original_end) {
            continue;
        }
        result.push_str(&text[last..original_start]);
        result.push_str(replacement);
        last = original_end;
        count += 1;
    }
    result.push_str(&text[last..]);
    (result, count)
}

/// Copia en minúsculas y tabla que lleva cada byte de la copia a su byte original.
fn lowercase_with_map(text: &str) -> (String, Vec<usize>) {
    let mut lower = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len() + 1);
    for (byte_index, ch) in text.char_indices() {
        for lowered in ch.to_lowercase() {
            let before = lower.len();
            lower.push(lowered);
            let width = lower.len() - before;
            for _ in 0..width {
                map.push(byte_index);
            }
        }
    }
    map.push(text.len());
    (lower, map)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
}

struct Diff;

impl Tool for Diff {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.diff",
            name_key: "tools.text.diff.title",
            description_key: "tools.text.diff.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("left", FieldKind::Multiline, "tools.text.diff.field.left")
                        .required()
                        .placeholder("tools.text.diff.field.left.placeholder"),
                    ToolField::new("right", FieldKind::Multiline, "tools.text.diff.field.right")
                        .required()
                        .placeholder("tools.text.diff.field.right.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let left = input.text("left");
        let right = input.text("right");
        if left.trim().is_empty() && right.trim().is_empty() {
            return Err(ToolError::invalid("indica al menos un texto para comparar"));
        }
        let left_lines: Vec<&str> = left.lines().collect();
        let right_lines: Vec<&str> = right.lines().collect();
        if left_lines == right_lines {
            return Ok(ToolOutput::text(&t("tools.text.diff.out.no_diff")));
        }
        let rendered = diff_lines(&left_lines, &right_lines);
        let view = ResultView::Diff(DiffView {
            title: None,
            unified: rendered.clone(),
        });
        Ok(ToolOutput::text(&rendered).with_view(view))
    }
}

/// Diff por líneas con Myers; conserva el formato `"= "` igual, `"- "` eliminada y `"+ "` añadida.
fn diff_lines(left: &[&str], right: &[&str]) -> String {
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .diff_slices(left, right);
    diff.iter_all_changes()
        .map(|change| {
            let sign = match change.tag() {
                ChangeTag::Equal => '=',
                ChangeTag::Delete => '-',
                ChangeTag::Insert => '+',
            };
            format!("{sign} {}", change.value())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

struct LoremIpsum;

const LOREM_SENTENCES: [&str; 8] = [
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit.",
    "Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.",
    "Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.",
    "Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur.",
    "Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.",
    "Integer posuere erat a ante venenatis dapibus posuere velit aliquet.",
    "Praesent commodo cursus magna, vel scelerisque nisl consectetur et.",
    "Nullam quis risus eget urna mollis ornare vel eu leo.",
];

/// Párrafos deterministas de 2 a 4 frases; el primero empieza siempre por "Lorem ipsum".
fn lorem_paragraphs(count: usize) -> String {
    let mut paragraphs = Vec::with_capacity(count);
    for index in 0..count {
        let count_sentences = 2 + (index % 3);
        let start = if index == 0 {
            0
        } else {
            1 + ((index * 3) % (LOREM_SENTENCES.len() - 1))
        };
        let sentences: Vec<&str> = (0..count_sentences)
            .map(|offset| LOREM_SENTENCES[(start + offset) % LOREM_SENTENCES.len()])
            .collect();
        paragraphs.push(sentences.join(" "));
    }
    paragraphs.join("\n\n")
}

impl Tool for LoremIpsum {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "text.lorem_ipsum",
            name_key: "tools.text.lorem_ipsum.title",
            description_key: "tools.text.lorem_ipsum.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "paragraphs",
                        FieldKind::Integer,
                        "tools.text.lorem_ipsum.field.paragraphs",
                    )
                    .default_value("3")
                    .hint("tools.text.lorem_ipsum.field.paragraphs.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = input.text("paragraphs").trim();
        let count = if raw.is_empty() {
            3
        } else {
            input.integer("paragraphs")?
        };
        if !(1..=50).contains(&count) {
            return Err(ToolError::invalid(
                "la cantidad de párrafos debe estar entre 1 y 50",
            ));
        }
        let lorem = lorem_paragraphs(count as usize);
        Ok(ToolOutput::text(&lorem).with_view(code_view(None, &lorem)))
    }
}

#[cfg(test)]
#[path = "../tests/unit/text_tests.rs"]
mod tests;
