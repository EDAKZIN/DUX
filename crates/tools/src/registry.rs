//! Registro de herramientas: alta sin duplicados, consulta por categoría y buscador.

use dux_contracts::tool::{Category, Tool, ToolDescriptor};
use dux_core::i18n::t;

/// Catálogo de herramientas implementadas, en orden de registro.
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self { tools: Vec::new() }
    }

    /// Registro con todas las herramientas integradas (tandas 1 a 5).
    pub fn with_builtin() -> Self {
        let mut registry = Self::new();
        let builtin = [
            crate::text::tools(),
            crate::dev::tools(),
            crate::calc::tools(),
            crate::files::tools(),
            crate::misc::tools(),
            crate::image::tools(),
            crate::media::tools(),
            crate::documents::tools(),
            crate::network::tools(),
            crate::system::tools(),
        ];
        for tool in builtin.into_iter().flatten() {
            let added = registry.register(tool);
            debug_assert!(added, "id de herramienta duplicado en la tanda integrada");
        }
        registry
    }

    /// Añade una herramienta; devuelve `false` si su id ya estaba registrado.
    pub fn register(&mut self, tool: Box<dyn Tool>) -> bool {
        let id = tool.descriptor().id;
        if self
            .tools
            .iter()
            .any(|existing| existing.descriptor().id == id)
        {
            return false;
        }
        self.tools.push(tool);
        true
    }

    pub fn get(&self, id: &str) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .find(|tool| tool.descriptor().id == id)
            .map(Box::as_ref)
    }

    /// Descriptores de todas las herramientas en orden de registro.
    pub fn descriptors(&self) -> Vec<ToolDescriptor> {
        self.tools.iter().map(|tool| tool.descriptor()).collect()
    }

    /// Herramientas que pertenecen a una categoría (una herramienta puede estar en varias).
    pub fn by_category(&self, category: Category) -> Vec<&dyn Tool> {
        self.tools
            .iter()
            .filter(|tool| tool.descriptor().categories.contains(&category))
            .map(Box::as_ref)
            .collect()
    }

    /// Busca por id y por nombre traducido, sin distinguir mayúsculas ni acentos de caja.
    /// Orden: empieza por la consulta > la contiene en el nombre > la contiene en el id.
    /// Una consulta vacía devuelve todas las herramientas en orden de registro.
    pub fn search(&self, query: &str) -> Vec<ToolDescriptor> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return self.descriptors();
        }
        let mut found: Vec<(u8, ToolDescriptor)> = self
            .tools
            .iter()
            .filter_map(|tool| {
                let descriptor = tool.descriptor();
                let id = descriptor.id.to_lowercase();
                let name = t(descriptor.name_key).to_lowercase();
                let rank = if name.starts_with(&query) || id.starts_with(&query) {
                    0
                } else if name.contains(&query) {
                    1
                } else if id.contains(&query) {
                    2
                } else {
                    return None;
                };
                Some((rank, descriptor))
            })
            .collect();
        // El orden es estable: dentro de la misma relevancia se conserva el registro.
        found.sort_by_key(|(rank, _)| *rank);
        found
            .into_iter()
            .map(|(_, descriptor)| descriptor)
            .collect()
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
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

        fn run(
            &self,
            _input: &ToolInput,
            _ctx: &dyn ToolRunContext,
        ) -> Result<ToolOutput, ToolError> {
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
}
