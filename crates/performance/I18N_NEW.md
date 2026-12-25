# Claves i18n nuevas de Performance (las añade el agente principal en crates/core/locales)

Formato: `clave = Texto español | English text`

Nuevas:
performance.title = Rendimiento | Performance
performance.metric.cpu_usage = Uso de CPU | CPU usage
performance.metric.cpu_temperature = Temperatura de CPU | CPU temperature
performance.metric.cpu_power = Consumo de CPU | CPU power
performance.metric.gpu_usage = Uso de GPU | GPU usage
performance.metric.gpu_temperature = Temperatura de GPU | GPU temperature
performance.metric.gpu_power = Consumo de GPU | GPU power
performance.metric.fps = FPS | FPS
performance.metric.ram_usage = Uso de RAM | RAM usage
performance.metric.vram_usage = Uso de VRAM | VRAM usage
performance.compact = Compacto | Compact
performance.extended = Extendido | Extended
performance.na = N/D | N/A
performance.refresh = Actualización | Refresh

Notas:
- `performance.na` es el texto que `display_value` devuelve tal cual (`N/D`) cuando una muestra no tiene valor; la UI puede sustituirlo por la traducción en inglés.
- `performance.metric.*` corresponde a `dux_performance::metric_label_key(kind)`.
