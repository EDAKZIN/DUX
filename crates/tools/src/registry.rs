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
#[path = "../tests/unit/registry_tests.rs"]
mod tests;
