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

## Rediseño y superposición tipo Afterburner

performance.overlay = Superposición | Overlay
performance.overlay.metrics = Métricas de la superposición | Overlay metrics
performance.overlay.nodata = Sin datos | No data
performance.overlay.anchor.top_center = Arriba centro | Top center
performance.overlay.anchor.top_right = Arriba derecha | Top right
performance.overlay.anchor.bottom_right = Abajo derecha | Bottom right
performance.overlay.anchor.bottom_left = Abajo izquierda | Bottom left
performance.hidden_metrics = Sin datos en este equipo: {list} | No data on this device: {list}
performance.no_data = Sin datos disponibles en este equipo | No data available on this device

## Apariencia configurable de la superposición

performance.overlay.labels_white = Etiquetas blancas | White labels
performance.overlay.opacity = Opacidad | Opacity
performance.overlay.clock = Hora | Time
performance.overlay.clock_label = HORA | TIME

Notas:
- `performance.save_error` se concatena con el error de `PerformanceSettings::save`.
- El selector usa `performance.extended` / `performance.compact` como etiquetas del segmentado.
- `performance.overlay` es la etiqueta del interruptor que alterna `PerformanceSettings.overlay`.
- `performance.overlay.metrics` es el botón que abre el selector de métricas de la superposición
  y el título de ese selector. Tanto el selector de Métricas como el de la superposición listan
  solo métricas con dato en la última muestra (`sample.value` finito).
- `performance.overlay.anchor.*` además de etiquetas son los chips de posición de la fila de
  configuración de la superposición (región `performance.overlay.anchor`, extra 0..3 =
  `[TopCenter, TopRight, BottomRight, BottomLeft]`).
- `performance.overlay.nodata` se pinta centrado en la píldora cuando ninguna métrica visible tiene dato.
- `performance.overlay.anchor.*` son etiquetas para que la app muestre el selector de `OverlayAnchor`
  (`top_center` por defecto; el valor JSON se guarda como `top_center`, `top_right`, `bottom_right`,
  `bottom_left` y un valor desconocido cae en `top_center`).
- `performance.hidden_metrics` lleva `{list}` sustituido por los nombres traducidos de las métricas
  visibles sin sensor separados por comas; solo se pinta si queda alguna tarjeta con dato.
- `performance.no_data` sustituye a la rejilla cuando todas las métricas visibles carecen de dato.
- Los rótulos cortos de la píldora (`CPU`, `GPU`, `FPS`, `RAM`, `VRAM`) no usan claves i18n.
- `performance.overlay.labels_white`, `performance.overlay.opacity` y `performance.overlay.clock`
  son los rótulos de los controles de la segunda fila de configuración de la superposición
  (regiones `performance.overlay.labels_white`, `performance.overlay.opacity` con extra =
  índice en `OVERLAY_OPACITIES = [50, 70, 88, 100]` y `performance.overlay.clock`).
- `performance.overlay.clock_label` es la etiqueta corta del campo de hora local que se añade
  al final de la píldora cuando `overlay_clock` está activo; el valor se pinta como `HH:MM`.
