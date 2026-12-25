# Claves i18n nuevas - buscador (panel)

Integrar en `crates/core/locales/es.txt` y `en.txt`.

## Panel

search.title = Buscar | Search
search.subtitle = Encuentra apps, archivos, ajustes y herramientas | Find apps, files, settings and tools
search.placeholder = Busca apps, archivos, ajustes o escribe una operación | Search apps, files, settings or type a calculation
search.hint = Escribe para buscar | Type to search
search.suggestions = 2+2 · 15% de 200 · nombre de una app | 2+2 · 15% of 200 · name of an app
search.empty = Sin resultados | No results
search.empty_hint = Prueba con otra palabra o escribe una operación | Try another word or type a calculation

## Filtros (chips bajo la caja de búsqueda, en orden `FILTERS`)

search.filter.all = Todo | All
search.filter.apps = Apps | Apps
search.filter.files = Archivos | Files
search.filter.settings = Ajustes | Settings
search.filter.tools = Herramientas | Tools
search.filter.web = Web | Web
search.filter.calc = Calculadora | Calculator

## Secciones de la vista "Todo" (se dibujan en mayúsculas)

search.section.calc = Calculadora | Calculator
search.section.apps = Apps | Apps
search.section.files = Archivos | Files
search.section.settings = Ajustes | Settings
search.section.tools = Herramientas | Tools
search.section.other = Otros | Other
search.section.web = Web | Web

## Etiquetas de tipo (subtítulo de respaldo si el resultado no trae uno)

search.kind.calc = Cálculo | Calculation
search.kind.setting = Ajuste | Setting
search.kind.tool = Herramienta | Tool
search.kind.app = Aplicación | App
search.kind.file = Archivo | File
search.kind.web = Web | Web
search.kind.other = Otro | Other

## Ya existentes (las usan los proveedores)

search.calc.subtitle = Resultado de {expr} | Result of {expr}
search.setting.subtitle = Ajuste | Setting
search.web.title = Buscar en la web | Search the web
search.web.subtitle = Google | Google

Notas:
- `search.suggestions` son solo ejemplos de consulta bajo la pista inicial.
- `search.kind.app` se usa como subtítulo de respaldo cuando `SearchResult.subtitle` está vacío; `search.kind.other` cubre `SearchKind::Other`.
