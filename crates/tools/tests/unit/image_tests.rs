use std::collections::BTreeSet;

use dux_contracts::tool::{Category, FieldKind};

use super::*;

fn md_keys() -> BTreeSet<String> {
    let mut keys = crate::locale_keys();
    // Claves de la ronda 24 pendientes de integrar en los catálogos (documentadas en el md).
    let pending =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("I18N_NEW_R24_REMOVE_BG.md");
    if let Ok(text) = std::fs::read_to_string(pending) {
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("- `")
                && let Some((key, _)) = rest.split_once('`')
                && key.starts_with("tools.")
            {
                keys.insert(key.to_string());
            }
        }
    }
    keys
}

#[test]
fn catalogo_de_imagen_respeta_la_nomenclatura_de_claves() {
    let tools = tools();
    assert_eq!(tools.len(), 21, "herramientas de imagen registradas");
    let mut ids = BTreeSet::new();
    for tool in &tools {
        let descriptor = tool.descriptor();
        assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
        assert!(descriptor.id.starts_with("image."));
        assert_eq!(descriptor.categories, &[Category::Image]);
        assert!(!descriptor.custom_view);
        assert_eq!(
            descriptor.name_key,
            format!("tools.{}.title", descriptor.id)
        );
        assert_eq!(
            descriptor.description_key,
            format!("tools.{}.description", descriptor.id)
        );
        let mut field_keys = BTreeSet::new();
        for field in descriptor.fields {
            assert!(
                field_keys.insert(field.key),
                "campo repetido en {}",
                descriptor.id
            );
            assert_eq!(
                field.label_key,
                format!("tools.{}.field.{}", descriptor.id, field.key)
            );
            if let Some(hint) = field.hint_key {
                assert!(
                    crate::field_aux_key_matches(hint, descriptor.id, field.key, "hint"),
                    "hint fuera de nomenclatura en {}: {hint}",
                    descriptor.id
                );
            }
            if let Some(placeholder) = field.placeholder_key {
                assert!(
                    crate::field_aux_key_matches(
                        placeholder,
                        descriptor.id,
                        field.key,
                        "placeholder"
                    ),
                    "placeholder fuera de nomenclatura en {}: {placeholder}",
                    descriptor.id
                );
            }
            if let FieldKind::Choice(choices) = field.kind {
                assert!(!choices.is_empty(), "choice vacío en {}", descriptor.id);
                for choice in choices {
                    assert_eq!(
                        choice.label_key,
                        format!("tools.{}.opt.{}", descriptor.id, choice.value),
                        "opción de {}",
                        descriptor.id
                    );
                }
                if let Some(default) = field.default {
                    assert!(
                        choices.iter().any(|choice| choice.value == default),
                        "valor por defecto inválido en {}.{}",
                        descriptor.id,
                        field.key
                    );
                }
            }
            if let FieldKind::Bool = field.kind
                && let Some(default) = field.default
            {
                assert!(matches!(default, "true" | "false"));
            }
        }
    }
    assert_eq!(ids.len(), 21);
}

#[test]
fn claves_i18n_de_imagen_estan_documentadas() {
    let documented = md_keys();
    let mut required = BTreeSet::new();
    required.insert("tools.image.filter.images".to_string());
    required.insert("tools.image.filter.png".to_string());
    required.insert("tools.image.filter.svg".to_string());
    required.insert("tools.image.filter.pdf".to_string());
    required.insert("tools.image.filter.ico".to_string());
    required.insert("tools.image.filter.heic".to_string());
    for tool in tools() {
        let descriptor = tool.descriptor();
        required.insert(descriptor.name_key.to_string());
        required.insert(descriptor.description_key.to_string());
        for field in descriptor.fields {
            required.insert(field.label_key.to_string());
            if let Some(hint) = field.hint_key {
                required.insert(hint.to_string());
            }
            if let Some(placeholder) = field.placeholder_key {
                required.insert(placeholder.to_string());
            }
            if let FieldKind::Choice(choices) = field.kind {
                for choice in choices {
                    required.insert(choice.label_key.to_string());
                }
            }
        }
    }
    required.extend(RUNTIME_KEYS.iter().map(|key| (*key).to_string()));
    let missing: Vec<&String> = required.difference(&documented).collect();
    assert!(missing.is_empty(), "claves sin traducir: {missing:?}");
}

/// Claves que no cuelgan de un descriptor (salidas, progreso y errores visibles).
const RUNTIME_KEYS: &[&str] = &[
    "tools.image.compress.out.before",
    "tools.image.compress.out.after",
    "tools.image.compress.out.saved",
    "tools.image.batch_convert.progress",
    "tools.image.batch_convert.out.converted",
    "tools.image.batch_convert.out.failed",
    "tools.image.batch_convert.out.errors",
    "tools.image.remove_background.out.background",
    "tools.image.remove_background.out.method",
    "tools.image.remove_background.out.model",
    "tools.image.to_pdf.progress",
    "tools.image.to_pdf.out.pages",
    "tools.image.to_pdf.out.output",
    "tools.image.pdf_extract.progress",
    "tools.image.pdf_extract.out.extracted",
    "tools.image.pdf_extract.out.omitted",
    "tools.image.pdf_extract.out.folder",
    "tools.image.pick_color.out.hex",
    "tools.image.pick_color.out.rgb",
    "tools.image.exif_view.out.format",
    "tools.image.exif_view.out.dimensions",
    "tools.image.exif_view.out.exif",
    "tools.image.exif_view.out.no_exif",
    "tools.image.heic_to_jpg.out.saved",
    "tools.image.heic_to_jpg.error.decode",
];

#[test]
fn color_hex_y_rgb() {
    assert_eq!(parse_hex_color("#FF8000").unwrap(), [255, 128, 0]);
    assert_eq!(parse_hex_color("0f8").unwrap(), [0, 255, 136]);
    assert_eq!(parse_hex_color("  #aBcDeF ").unwrap(), [171, 205, 239]);
    assert!(parse_hex_color("").is_err());
    assert!(parse_hex_color("#12").is_err());
    assert!(parse_hex_color("#GGGGGG").is_err());
    assert_eq!(rgb_hex([0, 255, 136]), "#00FF88");
}

#[test]
fn decodificacion_detecta_el_formato_real() {
    let dir = test_util::temp_dir("deteccion");
    let png = dir.path().join("falsa.jpg");
    test_util::gradient_png(&png, 8, 6);
    let (bytes, image, format) = load_image_file(&png).unwrap();
    assert!(!bytes.is_empty());
    assert_eq!(format, ImgFormat::Png);
    assert_eq!((image.width(), image.height()), (8, 6));

    let texto = dir.path().join("texto.png");
    std::fs::write(&texto, b"no soy una imagen").unwrap();
    assert!(matches!(
        load_image_file(&texto),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        load_image_file(&dir.path().join("inexistente.png")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn resolucion_de_salida_con_y_sin_conflicto() {
    let dir = test_util::temp_dir("salida");
    let input = dir.path().join("foto.png");
    std::fs::write(&input, b"x").unwrap();
    // Cambio de extensión: no hay conflicto.
    let converted = resolve_output(&input, "", "jpg", "-convertido").unwrap();
    assert_eq!(converted, dir.path().join("foto.jpg"));
    // Mismo formato: se añade sufijo.
    let same = resolve_output(&input, "", "png", "-recortado").unwrap();
    assert_eq!(same, dir.path().join("foto-recortado.png"));
    // Ruta explícita sin extensión: se añade.
    let explicit = resolve_output(
        &input,
        &dir.path().join("salida").to_string_lossy(),
        "png",
        "-x",
    )
    .unwrap();
    assert_eq!(explicit, dir.path().join("salida.png"));
    // Ruta explícita igual a la entrada: error.
    assert!(matches!(
        resolve_output(&input, &input.to_string_lossy(), "png", "-x"),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn numeros_opcionales_validan_rango() {
    let input = ToolInput::new();
    assert_eq!(
        optional_number(&input, "q", 80.0, 1.0, 100.0, "fuera").unwrap(),
        80.0
    );
    assert_eq!(optional_integer(&input, "n", 3, 0, 10, "fuera").unwrap(), 3);
    let input = ToolInput::new().with("q", "120");
    assert!(matches!(
        optional_number(&input, "q", 80.0, 1.0, 100.0, "fuera"),
        Err(ToolError::Invalid(_))
    ));
    let input = ToolInput::new().with("n", "3.5");
    assert!(matches!(
        optional_integer(&input, "n", 3, 0, 10, "fuera"),
        Err(ToolError::Invalid(_))
    ));
}
