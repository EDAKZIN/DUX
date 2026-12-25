# Claves i18n nuevas del panel — dux-performance

Formato: `clave = Texto español | English text`. Integrar en `crates/core/locales/{es,en}.txt`.
Las claves `performance.title`, `performance.metric.cpu_usage`, `.cpu_temperature`, `.cpu_power`,
`.gpu_usage`, `.gpu_temperature`, `.gpu_power`, `.fps`, `.ram_usage`, `.vram_usage`,
`performance.compact`, `performance.extended` y `performance.na` ya existen en los catálogos.

Nuevas:

performance.subtitle = Métricas del sistema en tiempo real | System metrics in real time
performance.metrics_button = Métricas | Metrics
performance.metrics_title = Métricas visibles | Visible metrics
performance.metrics_hint = Elige qué métricas mostrar | Choose which metrics to display
performance.no_metrics = Sin métricas visibles | No visible metrics
performance.save_error = No se pudieron guardar los ajustes | Could not save settings

## Métricas nuevas (15 en total)

performance.metric.cpu_frequency = Frecuencia de CPU | CPU frequency
performance.metric.swap_usage = Uso de swap | Swap usage
performance.metric.disk_usage = Uso de disco | Disk usage
performance.metric.net_down = Red (bajada) | Network (down)
performance.metric.net_up = Red (subida) | Network (up)
performance.metric.process_count = Procesos | Processes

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

## Claves eliminadas (obsoletas: borrar de los catálogos si siguen)

- `performance.overlay.clock` (antes "Hora | Time"): ELIMINADA. La hora ya no se muestra en la
  superposición; se quitó el campo `overlay_clock`, el interruptor y su región.
- `performance.overlay.clock_label` (antes "HORA | TIME"): ELIMINADA. Era la etiqueta del campo
  de hora `HH:MM` de la superposición.
Ninguna otra clave de `performance.*` cambia. El resto de claves `performance.*` que ya estaban
integradas en los locales siguen vigentes.

Notas:
- `performance.save_error` se concatena con el error de `PerformanceSettings::save`.
- El selector usa `performance.extended` / `performance.compact` como etiquetas del segmentado.
- `performance.overlay` es la etiqueta del interruptor que alterna `PerformanceSettings.overlay`.
- `performance.overlay.metrics` es el botón que abre el selector de métricas de la superposición
  y el título de ese selector. Tanto el selector de Métricas como el de la superposición listan
  solo métricas con dato en la última muestra (`sample.value` finito), en orden de `METRIC_ORDER`.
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
- Los rótulos cortos de la píldora no usan claves i18n: `CPU` (uso, temperatura, consumo y
  frecuencia), `GPU`, `FPS`, `RAM`, `VRAM`, `SWAP`, `DISK`, `NET↓` (bajada), `NET↑` (subida)
  y `PROC` (procesos).
- `performance.metric.*` son las etiquetas de las tarjetas y de los dos selectores de métricas;
  las 6 nuevas (`cpu_frequency`, `swap_usage`, `disk_usage`, `net_down`, `net_up`,
  `process_count`) están arriba.
- `performance.overlay.labels_white` y `performance.overlay.opacity` son los rótulos de los
  controles de la segunda fila de configuración de la superposición (regiones
  `performance.overlay.labels_white` y `performance.overlay.opacity` con extra = índice en
  `OVERLAY_OPACITIES = [50, 70, 88, 100]`). La opacidad es creciente: 100 % es el fondo más
  opaco y 50 % el más transparente.
- El popup de métricas es de 3 columnas × hasta 5 filas (15 métricas) y cabe en el área
  embebida del panel tanto con la superposición activa como sin ella.
