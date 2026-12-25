use dux_contracts::tool::{
    Category, FieldKind, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput, ToolRunContext,
};
use dux_core::i18n::translate;

use super::*;

struct Dummy {
    id: &'static str,
    name_key: &'static str,
}

impl Dummy {
    fn make(id: &'static str, name_key: &'static str) -> Box<dyn Tool> {
        Box::new(Self { id, name_key })
    }
}

impl Tool for Dummy {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: self.id,
            name_key: self.name_key,
            description_key: "tools.test.description",
            categories: &[Category::Misc],
            fields: &[],
            custom_view: false,
        }
    }

    fn run(&self, _input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::text(self.id))
    }
}

#[test]
fn registro_vacio_y_alta_sin_duplicados() {
    let mut registry = ToolRegistry::new();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(registry.register(Dummy::make("misc.uno", "menu.settings")));
    assert!(!registry.register(Dummy::make("misc.uno", "common.close")));
    assert_eq!(registry.len(), 1);
    assert!(registry.get("misc.uno").is_some());
    assert!(registry.get("misc.otro").is_none());
    let descriptors = registry.descriptors();
    assert_eq!(descriptors.len(), 1);
    assert_eq!(descriptors[0].id, "misc.uno");
    assert_eq!(registry.by_category(Category::Misc).len(), 1);
    assert!(registry.by_category(Category::Text).is_empty());
}

#[test]
fn catalogo_integrado_tiene_las_herramientas_y_respeta_la_nomenclatura() {
    let registry = ToolRegistry::with_builtin();
    let image_count = crate::image::tools().len();
    let media_count = crate::media::tools().len();
    let documents_count = crate::documents::tools().len();
    let network_count = crate::network::tools().len();
    let system_count = crate::system::tools().len();
    assert_eq!(image_count, 20);
    assert_eq!(media_count, 25);
    assert_eq!(documents_count, 18);
    assert_eq!(network_count, 1);
    assert_eq!(system_count, 4);
    assert_eq!(
        registry.len(),
        48 + image_count + media_count + documents_count + network_count + system_count
    );
    assert!(!registry.is_empty());
    let expected = [
        (Category::Text, 9),
        (Category::Dev, 14),
        (Category::Calc, 20),
        (Category::Files, 4),
        (Category::Image, image_count),
        (Category::Video, 16),
        (Category::Audio, 9),
        (Category::Pdf, documents_count),
        (Category::Network, network_count),
        (Category::Misc, 1 + system_count),
    ];
    let mut total_by_category = 0;
    for (category, count) in expected {
        let tools = registry.by_category(category);
        assert_eq!(tools.len(), count, "categoría {category:?}");
        total_by_category += count;
    }
    assert_eq!(
        total_by_category,
        registry.len(),
        "sin herramientas fuera de tanda"
    );

    let mut ids = std::collections::BTreeSet::new();
    for descriptor in registry.descriptors() {
        assert!(ids.insert(descriptor.id), "id duplicado: {}", descriptor.id);
        assert!(!descriptor.custom_view, "{}", descriptor.id);
        assert_eq!(
            descriptor.name_key,
            format!("tools.{}.title", descriptor.id)
        );
        assert_eq!(
            descriptor.description_key,
            format!("tools.{}.description", descriptor.id)
        );
        assert!(
            descriptor.categories.iter().any(|category| [
                Category::Text,
                Category::Dev,
                Category::Calc,
                Category::Files,
                Category::Image,
                Category::Video,
                Category::Audio,
                Category::Pdf,
                Category::Network,
                Category::Misc
            ]
            .contains(category)),
            "{} sin categoría de la tanda",
            descriptor.id
        );
        let mut field_keys = std::collections::BTreeSet::new();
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
                    assert!(!choice.value.is_empty());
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
    assert_eq!(
        ids.len(),
        48 + image_count + media_count + documents_count + network_count + system_count
    );
}

#[test]
fn buscador_encuentra_por_id_sin_distinguir_mayusculas() {
    let registry = ToolRegistry::with_builtin();
    let json = registry.search("JSON");
    assert_eq!(json.len(), 5);
    assert!(json.iter().any(|tool| tool.id == "dev.json.format"));
    assert!(json.iter().any(|tool| tool.id == "dev.yaml.to_json"));
    let total = registry.len();
    assert_eq!(registry.search("  ").len(), total);
    assert!(registry.search("inexistente-xyz").is_empty());
    let sha = registry.search("sha");
    assert_eq!(sha.len(), 2);
    assert!(sha.iter().all(|tool| tool.id.starts_with("dev.sha")));
}

#[test]
fn buscador_ordena_por_relevancia() {
    let mut registry = ToolRegistry::new();
    // "Abrir ajustes" contiene "ajustes" y empieza por "abrir".
    registry.register(Dummy::make("a.otro", "menu.settings"));
    // El id contiene "ajustes" pero el nombre no.
    registry.register(Dummy::make("b.ajustes", "common.close"));
    // El id empieza por "abrir" y el nombre no coincide.
    registry.register(Dummy::make("abrir.algo", "common.retry"));
    assert_ne!(translate("es", "menu.settings"), "menu.settings");
    let ajustes = registry.search("ajustes");
    let ids: Vec<&str> = ajustes.iter().map(|tool| tool.id).collect();
    assert_eq!(ids, vec!["a.otro", "b.ajustes"]);
    let abrir = registry.search("abrir");
    let ids: Vec<&str> = abrir.iter().map(|tool| tool.id).collect();
    assert_eq!(ids, vec!["a.otro", "abrir.algo"]);
}

#[test]
fn registro_es_send_y_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ToolRegistry>();
}
