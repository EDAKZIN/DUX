//! Herramientas de texto: contadores, mayúsculas/minúsculas, buscar y reemplazar, diff y Lorem Ipsum.

use std::sync::OnceLock;

use dux_contracts::tool::{
    Category, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};
use dux_core::i18n::t;
use similar::{Algorithm, ChangeTag, TextDiff};

const CATEGORIES: &[Category] = &[Category::Text];

/// Construye la etiqueta traducida de un resultado: `"Etiqueta: valor"`.
fn labeled(label_key: &str, value: impl std::fmt::Display) -> String {
    format!("{}: {value}", t(label_key))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let count = input.text("text").split_whitespace().count();
        Ok(ToolOutput::text(&labeled(
            "tools.text.word_count.out.words",
            count,
        )))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = input.text("text");
        let with_spaces = text.chars().count();
        let without_spaces = text.chars().filter(|ch| !ch.is_whitespace()).count();
        let output = format!(
            "{}\n{}",
            labeled("tools.text.char_count.out.with_spaces", with_spaces),
            labeled("tools.text.char_count.out.without_spaces", without_spaces)
        );
        Ok(ToolOutput::text(&output))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let count = input.text("text").lines().count();
        Ok(ToolOutput::text(&labeled(
            "tools.text.line_count.out.lines",
            count,
        )))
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
        Ok(ToolOutput::text(&labeled(
            "tools.text.paragraph_count.out.paragraphs",
            paragraphs,
        )))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = non_empty(input, "text", "el texto está vacío")?;
        Ok(ToolOutput::text(&text.to_uppercase()))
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
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let text = non_empty(input, "text", "el texto está vacío")?;
        Ok(ToolOutput::text(&text.to_lowercase()))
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
        let output = format!(
            "{replaced}\n\n{}",
            labeled("tools.text.find_replace.out.replacements", count)
        );
        Ok(ToolOutput::text(&output))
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
        Ok(ToolOutput::text(&rendered))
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
        Ok(ToolOutput::text(&lorem_paragraphs(count as usize)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimpleContext;
    use dux_core::i18n::translate;

    fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        tool.run(&input, &ctx)
    }

    fn text_of(tool: &dyn Tool, input: ToolInput) -> String {
        run(tool, input).unwrap().text.unwrap()
    }

    fn es(key: &str) -> String {
        translate("es", key)
    }

    #[test]
    fn contador_de_palabras() {
        let out = text_of(
            &WordCount,
            ToolInput::new().with("text", "Hola mundo, esto es DUX"),
        );
        assert_eq!(out, format!("{}: 5", es("tools.text.word_count.out.words")));
        let out = text_of(
            &WordCount,
            ToolInput::new().with("text", "  uno \n dos\t tres  "),
        );
        assert_eq!(out, format!("{}: 3", es("tools.text.word_count.out.words")));
        let out = text_of(&WordCount, ToolInput::new());
        assert_eq!(out, format!("{}: 0", es("tools.text.word_count.out.words")));
    }

    #[test]
    fn contador_de_caracteres_con_y_sin_espacios() {
        let out = text_of(&CharCount, ToolInput::new().with("text", "a b\nc"));
        assert_eq!(
            out,
            format!(
                "{}: 5\n{}: 3",
                es("tools.text.char_count.out.with_spaces"),
                es("tools.text.char_count.out.without_spaces")
            )
        );
        let out = text_of(&CharCount, ToolInput::new().with("text", "áé"));
        assert_eq!(
            out,
            format!(
                "{}: 2\n{}: 2",
                es("tools.text.char_count.out.with_spaces"),
                es("tools.text.char_count.out.without_spaces")
            )
        );
        let out = text_of(&CharCount, ToolInput::new());
        assert_eq!(
            out,
            format!(
                "{}: 0\n{}: 0",
                es("tools.text.char_count.out.with_spaces"),
                es("tools.text.char_count.out.without_spaces")
            )
        );
    }

    #[test]
    fn contador_de_lineas_y_parrafos() {
        let lines = text_of(
            &LineCount,
            ToolInput::new().with("text", "uno\r\ndos\ntres\n"),
        );
        assert_eq!(
            lines,
            format!("{}: 3", es("tools.text.line_count.out.lines"))
        );
        let empty = text_of(&LineCount, ToolInput::new());
        assert_eq!(
            empty,
            format!("{}: 0", es("tools.text.line_count.out.lines"))
        );

        let paragraphs = text_of(
            &ParagraphCount,
            ToolInput::new().with("text", "p1\np2\n\np3\n   \n\np4\n"),
        );
        assert_eq!(
            paragraphs,
            format!("{}: 3", es("tools.text.paragraph_count.out.paragraphs"))
        );
        let empty = text_of(&ParagraphCount, ToolInput::new().with("text", "  \n\n "));
        assert_eq!(
            empty,
            format!("{}: 0", es("tools.text.paragraph_count.out.paragraphs"))
        );
    }

    #[test]
    fn mayusculas_y_minusculas() {
        let upper = text_of(&Uppercase, ToolInput::new().with("text", "Hola ñandú 123"));
        assert_eq!(upper, "HOLA ÑANDÚ 123");
        let lower = text_of(&Lowercase, ToolInput::new().with("text", "HOLA Ñandú 123"));
        assert_eq!(lower, "hola ñandú 123");
        assert!(matches!(
            run(&Uppercase, ToolInput::new().with("text", "   ")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&Lowercase, ToolInput::new()),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn buscar_y_reemplazar_con_opciones() {
        let tool = FindReplace;
        let out = text_of(
            &tool,
            ToolInput::new()
                .with("text", "El gato y GATO2 y gato")
                .with("find", "gato")
                .with("replace", "perro"),
        );
        let expected = format!(
            "El perro y perro2 y perro\n\n{}: 3",
            es("tools.text.find_replace.out.replacements")
        );
        assert_eq!(out, expected);

        let out = text_of(
            &tool,
            ToolInput::new()
                .with("text", "El gato y GATO2 y gato")
                .with("find", "gato")
                .with("replace", "perro")
                .with("case_sensitive", "true")
                .with("whole_word", "true"),
        );
        let expected = format!(
            "El perro y GATO2 y perro\n\n{}: 2",
            es("tools.text.find_replace.out.replacements")
        );
        assert_eq!(out, expected);

        let out = text_of(
            &tool,
            ToolInput::new()
                .with("text", "a-b-a")
                .with("find", "a")
                .with("replace", ""),
        );
        assert_eq!(
            out,
            format!(
                "-b-\n\n{}: 2",
                es("tools.text.find_replace.out.replacements")
            )
        );

        // Unicode con caja distinta y reemplazo vacío.
        let out = text_of(
            &tool,
            ToolInput::new()
                .with("text", "CAÑA caña")
                .with("find", "caña")
                .with("replace", "x"),
        );
        assert_eq!(
            out,
            format!(
                "x x\n\n{}: 2",
                es("tools.text.find_replace.out.replacements")
            )
        );

        assert!(matches!(
            run(
                &tool,
                ToolInput::new().with("text", "hola").with("find", "")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("text", "  ").with("find", "a")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn comparador_de_textos() {
        let tool = Diff;
        let same = text_of(
            &tool,
            ToolInput::new()
                .with("left", "uno\ndos")
                .with("right", "uno\ndos\n"),
        );
        assert_eq!(same, es("tools.text.diff.out.no_diff"));

        let changed = text_of(
            &tool,
            ToolInput::new()
                .with("left", "uno\ndos\ntres")
                .with("right", "uno\nDOS\ntres\ncuatro"),
        );
        assert_eq!(changed, "= uno\n- dos\n+ DOS\n= tres\n+ cuatro");

        let added = text_of(
            &tool,
            ToolInput::new().with("left", "").with("right", "nueva"),
        );
        assert_eq!(added, "+ nueva");
        assert!(matches!(
            run(&tool, ToolInput::new().with("left", "  ").with("right", "")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn diff_por_lineas_inserciones_borrados_y_vacios() {
        assert_eq!(diff_lines(&[], &["x", "y"]), "+ x\n+ y");
        assert_eq!(diff_lines(&["x", "y"], &[]), "- x\n- y");
        assert_eq!(diff_lines(&["igual"], &["igual"]), "= igual");

        let reemplazo = diff_lines(&["a", "b", "c"], &["a", "x", "c"]);
        assert_eq!(reemplazo, "= a\n- b\n+ x\n= c");

        let insercion = text_of(
            &Diff,
            ToolInput::new()
                .with("left", "uno\ndos")
                .with("right", "cero\nuno\ndos\ntres\n"),
        );
        assert_eq!(insercion, "+ cero\n= uno\n= dos\n+ tres");

        // Lineas CRLF y sin salto final: se comparan por lineas logicas.
        let crlf = text_of(
            &Diff,
            ToolInput::new()
                .with("left", "uno\r\ndos\r\n")
                .with("right", "uno\ndos"),
        );
        assert_eq!(crlf, es("tools.text.diff.out.no_diff"));
        let reordenado = diff_lines(&["b", "a"], &["a", "b"]);
        assert!(reordenado.contains("= a") || reordenado.contains("= b"));
        assert!(reordenado.contains("- ") && reordenado.contains("+ "));
    }

    #[test]
    fn lorem_ipsum_parrafos_y_frases() {
        let tool = LoremIpsum;
        let out = text_of(&tool, ToolInput::new().with("paragraphs", "4"));
        let paragraphs: Vec<&str> = out.split("\n\n").collect();
        assert_eq!(paragraphs.len(), 4);
        assert!(paragraphs[0].starts_with("Lorem ipsum dolor sit amet"));
        for paragraph in &paragraphs {
            let sentences = paragraph.matches('.').count();
            assert!(
                (2..=4).contains(&sentences),
                "frases: {sentences} en {paragraph}"
            );
        }
        let default = text_of(&tool, ToolInput::new());
        assert_eq!(default.split("\n\n").count(), 3);
        assert!(matches!(
            run(&tool, ToolInput::new().with("paragraphs", "0")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("paragraphs", "51")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("paragraphs", "dos")),
            Err(ToolError::Invalid(_))
        ));
    }
}
