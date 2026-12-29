# Languages in DUX

Versión en español: [idiomas.md](idiomas.md)

DUX serves the interface in Spanish (`es`) and English (`en`). Every visible text lives in two catalogs:

- `crates/core/locales/es.txt`
- `crates/core/locales/en.txt`

## Catalog format

- One entry per line: `key = text`.
- The key starts in column 1 and contains no spaces; the text is everything after the first `=`.
- Empty lines and lines starting with `#` are ignored.
- No empty texts are left.
- Both files have exactly the same keys; the test `los_catalogos_tienen_las_mismas_claves_y_ninguna_vacia` (`crates/core/src/i18n.rs`) checks it.
- Catalogs are embedded in the executable with `include_str!`: there is nothing to copy or register anywhere.

If the requested language does not have a key, `i18n::translate` looks it up in English and, if it is missing there too, returns the key itself (useful for spotting untranslated texts).

## Key conventions

- Semantic and stable keys: `<area>.<subarea>.<name>` (e.g. `settings.language.es`, `search.action.open`, `performance.overlay.transparency`). Never use the text as the key.
- Reusable texts under `common.*` (`common.cancel`, `common.close`...). If a text is only repeated inside one panel, a key of its own for that panel is preferable.
- Placeholders in braces: `{count}`, `{n}`, `{title}`... Code replaces them with `reemplazar` or `format!`; always write the same spelling in both languages.
- Tools (`crates/tools`): `tools.<id>.title`, `.description`, `.field.<field>` (label), `.field.<field>.hint`, `.field.<field>.placeholder`, `.opt.<value>` (options of a `Choice`), `.progress*`, `.out.*`. The tests of each category check that every key in the descriptors exists in both languages.
- Tools panel: `tools.panel.*`. Generic UI: `ui.*`, `ui.form.*`. Settings: `settings.*`. Island notifications: `toast.*`.

## Adding or changing a text

1. Add or edit the line in `es.txt` and in `en.txt` at the same time, at the same point in both files.
2. Use the key from code with `i18n::t("key")` (global language) or through the `Translator` injected into panels and tools.
3. Remove keys you stop using from both catalogs: no dead keys are left.
4. Check:

```powershell
cargo test -p dux-core      # es/en parity and non-empty texts
cargo test --workspace      # the rest of the crates validate their own keys
```

There is no need to touch the code to fix a translation: editing the `locales` files is enough. If a key name changes, also update the code that uses it.

## Adding a new language

Example for adding French (`fr`). There is no need to touch panels or modules: they all use the translator.

1. Create `crates/core/locales/fr.txt` with the same keys as `en.txt`, translated.
2. In `crates/core/src/i18n.rs`:
   - add the constant and include the catalog: `const FR_SOURCE: &str = include_str!("../locales/fr.txt");`
   - add the code to `SUPPORTED_LANGUAGES` (`&["es", "en", "fr"]`);
   - register it in `catalogs()`: `map.insert("fr", parse_catalog(FR_SOURCE));`
   - add its arm in `normalize_language`: `"fr" => "fr"`;
   - update the parity test to iterate over every catalog (today it only compares `es` and `en`) and the unknown language test (use a code that does not exist).
3. In `crates/core/src/config.rs`, validation of `general.language` checks `SUPPORTED_LANGUAGES`; update the error message if it mentions the languages.
4. In `crates/settings/src/lib.rs`, the language selector in Settings currently has two fixed options (`LANG_ES`, `LANG_EN`). Add the constant and the label for the new language (`settings.language.fr` in the catalogs), and turn the control into a drop-down list or a wider segmented control if there are already more than two.
5. Add a test in `crates/core/src/i18n.rs` with `translate("fr", ...)` of a known key.
6. Run `cargo test --workspace` and try Settings → Language.

The default language (`DEFAULT_LANGUAGE`) and the fallback language (`FALLBACK_LANGUAGE`) are also in `crates/core/src/i18n.rs`.
