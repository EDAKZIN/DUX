# Claves i18n nuevas de Tools (tanda 5, red y sistema)

Las añade el agente principal en `crates/core/locales/es.txt` y `en.txt`.
Formato de cada línea: clave, luego el texto en español, un separador `|` y el texto en inglés.

Notas:
- Todas las claves empiezan por `tools.network.` o `tools.system.` y no existían en `crates/core/locales`.
- Los mensajes de error de validación son texto directo en español en el código (igual que en las tandas anteriores).
- El filtro de archivos del lector QR reutiliza `tools.image.filter.images`, ya existente en los locales.
- Los valores de `Choice` usan el valor interno como sufijo de la clave (`opt.<valor>`).
- No hay claves `out.*` para `system.pixel_meter`: su lectura es siempre `X, Y · #RRGGBB`.

## Test de velocidad de Internet (network.speed_test)

tools.network.speed_test.title = Test de velocidad de Internet | Internet speed test
tools.network.speed_test.description = Mide la velocidad de bajada y subida y la latencia contra un servidor compatible (Cloudflare por defecto). Muestra el progreso y se puede cancelar. | Measures download and upload speed and latency against a compatible server (Cloudflare by default). Shows progress and can be cancelled.
tools.network.speed_test.field.base_url = Servidor | Server
tools.network.speed_test.field.base_url.hint = URL base del servidor de pruebas. Si se deja vacío se usa speed.cloudflare.com. | Base URL of the test server. If left empty, speed.cloudflare.com is used.
tools.network.speed_test.field.base_url.placeholder = https://speed.cloudflare.com | https://speed.cloudflare.com
tools.network.speed_test.field.mode = Modo | Mode
tools.network.speed_test.field.mode.hint = Rápido usa menos datos y termina antes; Normal mide con más datos y más muestras de latencia. | Fast uses less data and finishes sooner; Normal measures with more data and more latency samples.
tools.network.speed_test.opt.fast = Rápido (~10 s) | Fast (~10 s)
tools.network.speed_test.opt.normal = Normal (~20 s) | Normal (~20 s)
tools.network.speed_test.progress.latency = Midiendo latencia | Measuring latency
tools.network.speed_test.progress.download = Descargando | Downloading
tools.network.speed_test.progress.upload = Subiendo | Uploading
tools.network.speed_test.progress.done = Prueba completada | Test complete
tools.network.speed_test.out.download = Bajada | Download
tools.network.speed_test.out.upload = Subida | Upload
tools.network.speed_test.out.latency = Latencia | Latency

## Selector de color de pantalla (system.color_picker)

tools.system.color_picker.title = Selector de color de pantalla | Screen color picker
tools.system.color_picker.description = Congela el monitor bajo el cursor y muestra una lupa; haz clic para obtener el color del píxel en HEX, RGB y HSL. Escape cancela. | Freezes the monitor under the cursor and shows a magnifier; click to get the pixel color in HEX, RGB and HSL. Escape cancels.
tools.system.color_picker.out.hex = HEX | HEX
tools.system.color_picker.out.rgb = RGB | RGB
tools.system.color_picker.out.hsl = HSL | HSL
tools.system.color_picker.out.position = Posición | Position

## Regla de pantalla (system.screen_ruler)

tools.system.screen_ruler.title = Regla de pantalla | Screen ruler
tools.system.screen_ruler.description = Congela el monitor bajo el cursor; arrastra para medir un rectángulo y su diagonal en píxeles y en DIP según el DPI del monitor. Escape cancela. | Freezes the monitor under the cursor; drag to measure a rectangle and its diagonal in pixels and in DIPs based on the monitor DPI. Escape cancels.
tools.system.screen_ruler.out.width = Ancho | Width
tools.system.screen_ruler.out.height = Alto | Height
tools.system.screen_ruler.out.diagonal = Diagonal | Diagonal
tools.system.screen_ruler.out.dpi = DPI | DPI
tools.system.screen_ruler.out.hint_title = Regla de pantalla | Screen ruler
tools.system.screen_ruler.out.hint_body = Arrastra para medir · Esc cancela | Drag to measure · Esc cancels

## Medidor de píxeles (system.pixel_meter)

tools.system.pixel_meter.title = Medidor de píxeles | Pixel meter
tools.system.pixel_meter.description = Congela el monitor bajo el cursor y muestra las coordenadas (relativas al monitor) y el color del píxel bajo el ratón. Un clic o Escape termina y devuelve la lectura. | Freezes the monitor under the cursor and shows the coordinates (relative to the monitor) and color of the pixel under the mouse. A click or Escape ends and returns the reading.

## Lector de códigos QR (system.qr_read)

tools.system.qr_read.title = Lector de códigos QR | QR code reader
tools.system.qr_read.description = Lee uno o varios códigos QR de una imagen o de una región seleccionada de la pantalla. | Reads one or more QR codes from an image or from a selected region of the screen.
tools.system.qr_read.field.file = Imagen | Image
tools.system.qr_read.field.file.hint = Opcional. Si se deja vacío se captura la pantalla para seleccionar una región con el ratón. | Optional. If left empty, the screen is captured so you can select a region with the mouse.
tools.system.qr_read.progress.capture = Capturando la pantalla | Capturing the screen
tools.system.qr_read.progress.decode = Buscando códigos QR | Looking for QR codes
tools.system.qr_read.progress.done = Lectura completada | Reading complete
tools.system.qr_read.out.hint_title = Selecciona el código QR | Select the QR code
tools.system.qr_read.out.hint_body = Arrastra un rectángulo · Esc cancela | Drag a rectangle · Esc cancels
