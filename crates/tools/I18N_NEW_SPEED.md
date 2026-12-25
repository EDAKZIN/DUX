# Claves i18n del test de velocidad (network.speed_test) contra speedtest.net

Las añade el agente principal en `crates/core/locales/es.txt` y `en.txt`.
Formato de cada línea: clave, luego el texto en español, un separador `|` y el texto en inglés.

Notas:
- Prefijo `tools.network.speed_test.`; el id (`network.speed_test`) y la categoría (`Network`) no cambian.
- La herramienta ya no tiene campo de servidor (`base_url`): solo queda `mode` (`fast`/`normal`).
- Los mensajes de error van como texto directo en español en el código (igual que en las tandas anteriores), no usan claves i18n.
- Los valores de `Choice` usan el valor interno como sufijo de la clave (`opt.<valor>`).

## Claves vigentes (nuevas, cambiadas o reutilizadas sin cambios)

### Nuevas

tools.network.speed_test.progress.server = Buscando servidor | Finding server
tools.network.speed_test.out.server = Servidor | Server

### Cambiadas (actualizar el texto en locales)

tools.network.speed_test.description = Mide la velocidad de bajada y subida y la latencia contra speedtest.net (servidor más cercano). Muestra el progreso y se puede cancelar. | Measures download and upload speed and latency against speedtest.net (nearest server). Shows progress and can be cancelled.
tools.network.speed_test.opt.fast = Rápido (~8 s) | Fast (~8 s)
tools.network.speed_test.opt.normal = Normal (~16 s) | Normal (~16 s)

### Sin cambios (se siguen usando; no tocar)

tools.network.speed_test.title = Test de velocidad de Internet | Internet speed test
tools.network.speed_test.field.mode = Modo | Mode
tools.network.speed_test.field.mode.hint = Rápido usa menos datos y termina antes; Normal mide con más datos y más muestras de latencia. | Fast uses less data and finishes sooner; Normal measures with more data and more latency samples.
tools.network.speed_test.progress.latency = Midiendo latencia | Measuring latency
tools.network.speed_test.progress.download = Descargando | Downloading
tools.network.speed_test.progress.upload = Subiendo | Uploading
tools.network.speed_test.progress.done = Prueba completada | Test complete
tools.network.speed_test.out.download = Bajada | Download
tools.network.speed_test.out.upload = Subida | Upload
tools.network.speed_test.out.latency = Latencia | Latency

## Claves obsoletas (borrar de `es.txt` y `en.txt`)

tools.network.speed_test.field.base_url
tools.network.speed_test.field.base_url.hint
tools.network.speed_test.field.base_url.placeholder

Motivo: el campo editable de servidor (Cloudflare) desaparece; la herramienta elige sola el servidor de speedtest.net.
