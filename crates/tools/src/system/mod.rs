//! Herramientas de sistema (tanda 5): selector de color de pantalla, regla, medidor de píxeles
//! y lector de códigos QR. Todas pertenecen a la categoría `Misc`.

pub mod capture;
pub mod color_picker;
pub mod pixel_meter;
pub mod qr;
pub mod ruler;

#[cfg(test)]
mod manual_tests;

use dux_contracts::tool::Tool;

/// Las cuatro herramientas de sistema.
pub fn tools() -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = Vec::new();
    tools.extend(color_picker::tools());
    tools.extend(ruler::tools());
    tools.extend(pixel_meter::tools());
    tools.extend(qr::tools());
    tools
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use dux_contracts::tool::{Category, FieldKind};

    use super::*;
    use crate::network;

    /// Claves que no cuelgan de un descriptor (progreso, salidas y textos de overlay).
    const RUNTIME_KEYS: &[&str] = &[
        "tools.network.speed_test.progress.latency",
        "tools.network.speed_test.progress.download",
        "tools.network.speed_test.progress.upload",
        "tools.network.speed_test.progress.done",
        "tools.network.speed_test.out.download",
        "tools.network.speed_test.out.upload",
        "tools.network.speed_test.out.latency",
        "tools.system.color_picker.out.hex",
        "tools.system.color_picker.out.rgb",
        "tools.system.color_picker.out.hsl",
        "tools.system.color_picker.out.position",
        "tools.system.screen_ruler.out.width",
        "tools.system.screen_ruler.out.height",
        "tools.system.screen_ruler.out.diagonal",
        "tools.system.screen_ruler.out.dpi",
        "tools.system.screen_ruler.out.hint_title",
        "tools.system.screen_ruler.out.hint_body",
        "tools.system.qr_read.progress.capture",
        "tools.system.qr_read.progress.decode",
        "tools.system.qr_read.progress.done",
        "tools.system.qr_read.out.hint_title",
        "tools.system.qr_read.out.hint_body",
    ];

    fn md_keys() -> BTreeSet<String> {
        include_str!("../../I18N_NEW_SYSTEM.md")
            .lines()
            .chain(include_str!("../../I18N_NEW_UX.md").lines())
            .filter_map(|line| line.split_once('='))
            .map(|(key, _)| key.trim().to_string())
            .filter(|key| !key.is_empty() && !key.starts_with('#'))
            .collect()
    }

    #[test]
    fn catalogo_de_red_y_sistema_respeta_la_nomenclatura() {
        let mut all = network::tools();
        all.extend(tools());
        assert_eq!(all.len(), 5, "herramientas de red y sistema registradas");
        let mut ids = BTreeSet::new();
        let mut network_count = 0;
        let mut misc_count = 0;
        for tool in &all {
            let descriptor = tool.descriptor();
            assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
            assert!(
                !descriptor.custom_view,
                "{} no debe pedir vista propia",
                descriptor.id
            );
            assert_eq!(
                descriptor.name_key,
                format!("tools.{}.title", descriptor.id)
            );
            assert_eq!(
                descriptor.description_key,
                format!("tools.{}.description", descriptor.id)
            );
            if descriptor.id.starts_with("network.") {
                network_count += 1;
                assert_eq!(descriptor.categories, &[Category::Network]);
            } else {
                assert!(
                    descriptor.id.starts_with("system."),
                    "prefijo inesperado: {}",
                    descriptor.id
                );
                misc_count += 1;
                assert_eq!(descriptor.categories, &[Category::Misc]);
            }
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
        assert_eq!(network_count, 1);
        assert_eq!(misc_count, 4);
        for id in [
            "network.speed_test",
            "system.color_picker",
            "system.screen_ruler",
            "system.pixel_meter",
            "system.qr_read",
        ] {
            assert!(ids.contains(id), "falta la herramienta {id}");
        }
    }

    #[test]
    fn claves_i18n_de_red_y_sistema_estan_documentadas() {
        let documented = md_keys();
        let mut required = BTreeSet::new();
        let mut all = network::tools();
        all.extend(tools());
        for tool in &all {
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
        assert!(missing.is_empty(), "claves sin documentar: {missing:?}");
        for line in include_str!("../../I18N_NEW_SYSTEM.md")
            .lines()
            .chain(include_str!("../../I18N_NEW_UX.md").lines())
        {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.trim().starts_with('#') || key.trim().is_empty() {
                continue;
            }
            let (spanish, english) = value
                .split_once(" | ")
                .unwrap_or_else(|| panic!("clave sin traducción en inglés: {}", key.trim()));
            assert!(
                !spanish.trim().is_empty() && !english.trim().is_empty(),
                "traducción vacía en {}",
                key.trim()
            );
        }
    }
}
