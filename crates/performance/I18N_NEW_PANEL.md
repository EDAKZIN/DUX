# Claves i18n nuevas del panel — dux-performance

Formato: `clave = Texto español | English text`. Integrar en `crates/core/locales/{es,en}.txt`.
Las claves `performance.title`, `performance.metric.*`, `performance.compact`,
`performance.extended` y `performance.na` ya existen en los catálogos.

Nuevas:

performance.subtitle = Métricas del sistema en tiempo real | System metrics in real time
performance.metrics_button = Métricas | Metrics
performance.metrics_title = Métricas visibles | Visible metrics
performance.metrics_hint = Elige qué métricas mostrar | Choose which metrics to display
performance.no_metrics = Sin métricas visibles | No visible metrics
performance.save_error = No se pudieron guardar los ajustes | Could not save settings

Notas:
- `performance.save_error` se concatena con el error de `PerformanceSettings::save`.
- El selector usa `performance.extended` / `performance.compact` como etiquetas del segmentado.
