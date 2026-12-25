# Claves i18n nuevas para la isla (las añade el agente principal en crates/core/locales)

La isla (`dux-ui::pill`) no define textos propios: la app rellena `pill::Texts` con estas claves ya traducidas.

Ya existen en `crates/core/locales`:
- `island.tasks.title` -> `Texts.tasks` (Tareas / Tasks)
- `island.tasks.empty` -> `Texts.no_tasks` (No hay tareas en curso / No tasks running)

Propuestas nuevas (formato `clave = español | english`):
island.tabs.home = Inicio | Home
island.open_settings = Abrir ajustes | Open settings
island.tasks.cancel_all = Cancelar todas | Cancel all
island.tasks.active = {n} tareas activas | {n} active tasks

Notas:
- `island.tasks.active` es el texto que la app pasa en `Texts.active_tasks` ya formateado; `{n}` se sustituye por el número de tareas activas (se usa la misma forma para singular y plural).
- `Texts.open_settings` se usa como etiqueta del botón primario de la pestaña Inicio.
- El botón de cerrar de la isla expandida muestra el símbolo `×` (sin clave i18n).
- El resumen de tareas ocultas usa el literal `+N` (sin clave i18n).
