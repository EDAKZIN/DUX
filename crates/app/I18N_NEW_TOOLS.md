# Claves i18n nuevas del panel - Herramientas (app)

Formato: `clave = Texto español | English text`. Integrar en `crates/core/locales/{es,en}.txt`.

El rediseño reutiliza las claves `tools.panel.*` existentes (`title`, `search_placeholder`,
`all`, `empty`, `empty_hint`, `no_fields`, `execute`, `clear`, `copy`, `save`, `back`,
`running`, `result`, `error`, `no_result`, `files`, `folder`, `save_title`, `save_filter`,
`save_filename`, `cancelled`) y `common.cancel` para el botón "Cancelar". Las claves
`tools.panel.no_selection` y `tools.panel.subtitle` dejan de usarse en el panel (se
conservan en los catálogos por compatibilidad).

Nuevas:

tools.panel.edit = Editar | Edit
tools.panel.clear_filters = Quitar filtros | Clear filters

## Regiones nuevas (no son claves i18n)

- `tools.search_clear`: botón × para vaciar la búsqueda del catálogo.
- `tools.item`: tarjeta del catálogo (extra = índice en la lista filtrada).
- `tools.chip`: categoría de la barra lateral (extra = 0 Todas, 1.. categorías presentes).
- `tools.fav`: estrella de favorito (extra = índice en el catálogo o 0 en la vista de herramienta).
- `tools.filters_clear`: botón "Quitar filtros" del estado vacío.
- `tools.back`: botón "Volver" de la cabecera (vuelve al catálogo conservando el filtro).
- `tools.edit`: botón "Editar" del resultado (vuelve al formulario).
- `tools.cancel`: botón "Cancelar" de la ejecución (solo visible si la app llama a
  `ToolsPanel::set_cancel_supported(true)` y consume `ToolsPanel::take_cancel_request()`).
- Resto de regiones sin cambios: `tools.search`, `tools.clear`, `tools.execute`,
  `tools.copy`, `tools.save`, `tools.file`, `tools.folder`.
