# Idiomas en DUX

English version: [languages.md](languages.md)

DUX sirve la interfaz en español (`es`) e inglés (`en`). Todos los textos visibles viven en dos catálogos:

- `crates/core/locales/es.txt`
- `crates/core/locales/en.txt`

## Formato de los catálogos

- Una entrada por línea: `clave = texto`.
- La clave empieza en la columna 1 y no contiene espacios; el texto es todo lo que va tras el primer `=`.
- Las líneas vacías y las que empiezan por `#` se ignoran.
- No se dejan textos vacíos.
- Los dos archivos tienen exactamente las mismas claves; el test `los_catalogos_tienen_las_mismas_claves_y_ninguna_vacia` (`crates/core/src/i18n.rs`) lo comprueba.
- Los catálogos se incrustan en el ejecutable con `include_str!`: no hay que copiarlos ni registrarlos en ningún sitio.

Si el idioma pedido no tiene una clave, `i18n::translate` busca en inglés y, si tampoco está, devuelve la propia clave (útil para detectar textos sin traducir).

## Convenciones de claves

- Claves semánticas y estables: `<área>.<subárea>.<nombre>` (p. ej. `settings.language.es`, `search.action.open`, `performance.overlay.transparency`). Nunca usar el texto como clave.
- Textos reutilizables en `common.*` (`common.cancel`, `common.close`...). Si un texto solo se repite dentro de un panel, es preferible una clave propia del panel.
- Marcadores entre llaves: `{count}`, `{n}`, `{title}`... El código los sustituye con `reemplazar` o `format!`; escribe siempre la misma grafía en ambos idiomas.
- Herramientas (`crates/tools`): `tools.<id>.title`, `.description`, `.field.<campo>` (etiqueta), `.field.<campo>.hint`, `.field.<campo>.placeholder`, `.opt.<valor>` (opciones de un `Choice`), `.progress*`, `.out.*`. Los tests de cada categoría comprueban que todas las claves de los descriptores existen en los dos idiomas.
- Panel de Herramientas: `tools.panel.*`. UI genérica: `ui.*`, `ui.form.*`. Ajustes: `settings.*`. Notificaciones de la isla: `toast.*`.

## Añadir o cambiar un texto

1. Añade o edita la línea en `es.txt` y en `en.txt` a la vez, en el mismo punto de ambos archivos.
2. Usa la clave desde el código con `i18n::t("clave")` (idioma global) o mediante el `Translator` inyectado en paneles y herramientas.
3. Borra de los dos catálogos las claves que dejes de usar: no se dejan claves muertas.
4. Comprueba:

```powershell
cargo test -p dux-core      # paridad es/en y textos no vacíos
cargo test --workspace      # el resto de crates valida sus propias claves
```

No hace falta tocar el código para corregir una traducción: basta con editar los archivos de `locales`. Si el nombre de la clave cambia, actualiza también el código que la usa.

## Añadir un idioma nuevo

Ejemplo para añadir francés (`fr`). No hay que tocar los paneles ni los módulos: todos usan el traductor.

1. Crea `crates/core/locales/fr.txt` con las mismas claves que `en.txt` traducidas.
2. En `crates/core/src/i18n.rs`:
   - añade la constante e incluye el catálogo: `const FR_SOURCE: &str = include_str!("../locales/fr.txt");`
   - añade el código a `SUPPORTED_LANGUAGES` (`&["es", "en", "fr"]`);
   - regístralo en `catalogs()`: `map.insert("fr", parse_catalog(FR_SOURCE));`
   - añade su brazo en `normalize_language`: `"fr" => "fr"`;
   - actualiza el test de paridad para recorrer todos los catálogos (hoy compara solo `es` y `en`) y el test de idioma desconocido (usa un código que no exista).
3. En `crates/core/src/config.rs`, la validación de `general.language` comprueba `SUPPORTED_LANGUAGES`; actualiza el mensaje de error si menciona los idiomas.
4. En `crates/settings/src/lib.rs`, el selector de idioma de Ajustes tiene hoy dos opciones fijas (`LANG_ES`, `LANG_EN`). Añade la constante y la etiqueta del idioma nuevo (`settings.language.fr` en los catálogos), y pasa el control a una lista desplegable o a un segmentado más ancho si ya son más de dos.
5. Añade una prueba en `crates/core/src/i18n.rs` con `translate("fr", ...)` de una clave conocida.
6. Ejecuta `cargo test --workspace` y prueba Ajustes → Idioma.

El idioma por defecto (`DEFAULT_LANGUAGE`) y el de respaldo (`FALLBACK_LANGUAGE`) están también en `crates/core/src/i18n.rs`.
