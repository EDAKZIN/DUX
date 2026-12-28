use dux_contracts::tool::{
    Category, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolInput, ToolOutput,
    ToolRunContext,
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
            run_mode: RunMode::Manual,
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
    assert_eq!(media_count, 27);
    assert_eq!(documents_count, 27);
    assert_eq!(network_count, 1);
    assert_eq!(system_count, 4);
    assert_eq!(
        registry.len(),
        49 + image_count + media_count + documents_count + network_count + system_count
    );
    assert!(!registry.is_empty());
    let expected = [
        (Category::Text, 9),
        (Category::Dev, 14),
        (Category::Calc, 21),
        (Category::Files, 4),
        (Category::Image, image_count),
        (Category::Video, 17),
        (Category::Audio, 10),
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
        49 + image_count + media_count + documents_count + network_count + system_count
    );
}

#[test]
fn modos_de_ejecucion_por_categoria_y_excepciones() {
    let registry = ToolRegistry::with_builtin();
    let descriptors = registry.descriptors();
    let mut live = Vec::new();
    let mut instant = Vec::new();
    let mut manual = 0usize;
    for descriptor in &descriptors {
        match descriptor.run_mode {
            RunMode::Live => live.push(descriptor.id),
            RunMode::Instant => instant.push(descriptor.id),
            RunMode::Manual => manual += 1,
        }
        // Las herramientas automaticas tienen campos y no escriben archivos ni carpetas.
        if descriptor.run_mode.is_auto() {
            assert!(!descriptor.fields.is_empty(), "{}", descriptor.id);
            for field in descriptor.fields {
                assert!(
                    !matches!(field.kind, FieldKind::Folder | FieldKind::SaveFile(_)),
                    "{} tiene un campo de escritura",
                    descriptor.id
                );
            }
        }
        if descriptor.run_mode == RunMode::Live {
            assert!(
                descriptor.fields.iter().all(|field| !matches!(
                    field.kind,
                    FieldKind::File(_)
                        | FieldKind::Files(_)
                        | FieldKind::Folder
                        | FieldKind::SaveFile(_)
                )),
                "{} es Live pero usa archivos",
                descriptor.id
            );
        }
    }
    // Texto (9), Desarrollo (14), Calculadoras (20) y misc.random_names.
    assert_eq!(live.len(), 44);
    // Solo lectura: analisis rapido al elegir archivo o cambiar un campo.
    let mut expected_instant = vec![
        "calc.currency",
        "image.exif_view",
        "image.palette",
        "image.pick_color",
        "image.to_ascii",
        "pdf.extract_text",
        "video.probe",
    ];
    instant.sort_unstable();
    expected_instant.sort_unstable();
    assert_eq!(instant, expected_instant);
    assert_eq!(live.len() + instant.len() + manual, descriptors.len());
    assert_eq!(manual, 77);
    let mode = |id: &str| {
        descriptors
            .iter()
            .find(|descriptor| descriptor.id == id)
            .expect("herramienta")
            .run_mode
    };
    // El test de velocidad y los overlays de captura no tienen campos: Manual.
    assert_eq!(mode("network.speed_test"), RunMode::Manual);
    assert_eq!(mode("system.color_picker"), RunMode::Manual);
    assert_eq!(mode("system.screen_ruler"), RunMode::Manual);
    assert_eq!(mode("system.pixel_meter"), RunMode::Manual);
    // Ronda 25: el lector QR es Manual; con el archivo vacío, Ejecutar captura la pantalla.
    assert_eq!(mode("system.qr_read"), RunMode::Manual);
    // pdf.metadata escribe un PDF de salida y docx_to_txt un .txt: Manual.
    assert_eq!(mode("pdf.metadata"), RunMode::Manual);
    assert_eq!(mode("doc.docx_to_txt"), RunMode::Manual);
    assert_eq!(mode("misc.random_names"), RunMode::Live);
    // Ronda 17: monedas es Instant (consulta automática); firma y HEIC son Manual.
    assert_eq!(mode("calc.currency"), RunMode::Instant);
    assert_eq!(mode("pdf.sign"), RunMode::Manual);
    assert_eq!(mode("image.heic_to_jpg"), RunMode::Manual);
    // Ronda 18: metadatos por tipo, PDF a Markdown y PDF a DOCX son Manual.
    assert_eq!(mode("video.strip_metadata"), RunMode::Manual);
    assert_eq!(mode("audio.strip_metadata"), RunMode::Manual);
    assert_eq!(mode("pdf.strip_metadata"), RunMode::Manual);
    assert_eq!(mode("doc.docx_strip_metadata"), RunMode::Manual);
    assert_eq!(mode("pdf.pdf_to_markdown"), RunMode::Manual);
    assert_eq!(mode("pdf.pdf_to_word"), RunMode::Manual);
    // Ronda 18-B: recortar, reparar, comparar, Excel y PowerPoint son Manual.
    assert_eq!(mode("pdf.crop"), RunMode::Manual);
    assert_eq!(mode("pdf.repair"), RunMode::Manual);
    assert_eq!(mode("pdf.compare"), RunMode::Manual);
    assert_eq!(mode("pdf.pdf_to_excel"), RunMode::Manual);
    assert_eq!(mode("pdf.pdf_to_powerpoint"), RunMode::Manual);
}

/// Claves visibles de los descriptores de la ronda 18-B: deben estar en los catálogos.
#[test]
fn claves_de_las_herramientas_de_la_ronda_18b_documentadas() {
    use std::collections::BTreeSet;
    let registry = ToolRegistry::with_builtin();
    let documented: BTreeSet<String> = crate::locale_keys();
    for id in [
        "pdf.crop",
        "pdf.repair",
        "pdf.compare",
        "pdf.pdf_to_excel",
        "pdf.pdf_to_powerpoint",
    ] {
        let tool = registry.get(id).unwrap_or_else(|| panic!("falta {id}"));
        let descriptor = tool.descriptor();
        let mut used: BTreeSet<String> = BTreeSet::new();
        used.insert(descriptor.name_key.to_string());
        used.insert(descriptor.description_key.to_string());
        for field in descriptor.fields {
            used.insert(field.label_key.to_string());
            if let Some(hint) = field.hint_key {
                used.insert(hint.to_string());
            }
            if let Some(placeholder) = field.placeholder_key {
                used.insert(placeholder.to_string());
            }
            if let FieldKind::Choice(choices) = field.kind {
                for choice in choices {
                    used.insert(choice.label_key.to_string());
                }
            }
        }
        let missing: Vec<&String> = used.difference(&documented).collect();
        assert!(
            missing.is_empty(),
            "claves sin documentar en {id}: {missing:?}"
        );
    }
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
