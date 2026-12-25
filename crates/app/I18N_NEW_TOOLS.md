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

## Claves nuevas de `ui::form` (campos de ruta y botón Pegar)

Las usa `crates/ui/src/form.rs` a través de la closure de etiquetas del panel. Reutiliza
`ui.form.choose` («Elegir…») para el botón pill de los campos de ruta; `ui.form.browse`
(«Examinar») deja de mostrarse y queda obsoleta.

ui.form.choose_file = Elegir archivo… | Choose a file…
ui.form.choose_files = Elegir archivos… | Choose files…
ui.form.choose_folder = Elegir carpeta… | Choose a folder…
ui.form.save_as = Guardar como… | Save as…
ui.form.paste = Pegar | Paste
ui.form.file_one = 1 archivo | 1 file
ui.form.files = archivos | files

## Regiones nuevas del formulario (no son claves i18n)

- `form.clear` (`FORM_CLEAR_FIELD`, extra = índice del campo): botón × de 24×24 de un campo de
  ruta con valor. `FormState::click` devuelve `FormAction::ClearField { field }` y el panel
  limpia el campo con `FormState::set_value(field, "")`.
- `form.paste` (`FORM_PASTE`, extra = índice del campo): botón pill «Pegar» de la esquina
  superior derecha de los campos multilínea. `FormState::click` enfoca el campo, lee
  `dux_platform::clipboard::get_text()`, pega con `FormState::paste` y devuelve `None`.
- `form.field` (`FORM_FIELD`) sigue cubriendo todo el campo de ruta: pulsar el pill «Elegir…»
  o cualquier punto del campo devuelve `FormAction::PickPath { field, kind }`.

## Arrastrar y soltar

`ToolsPanel::accept_dropped_paths(&mut self, paths: &[String]) -> bool` rellena el primer campo
de archivo de la herramienta abierta (`File`/`Folder`/`SaveFile` toman `paths[0]`, `Files` une
todas con `\n`) y devuelve `true` si hubo cambio; sin herramienta abierta, en ejecución o con
resultado visible, sin campos de archivo o sin rutas devuelve `false`.
