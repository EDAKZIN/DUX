# Claves i18n de UX de Herramientas (textos de campos)

Cada línea lleva la clave, el texto en español, el separador `|` y el texto en inglés.
Integrar en `crates/core/locales/{es,en}.txt`.

Las claves nuevas de pistas y placeholders de campos usan la nomenclatura `tools.<id>.hint.<campo>`
y `tools.<id>.placeholder.<campo>`; las pruebas de nomenclatura de `crates/tools` aceptan también
la forma clásica `tools.<id>.field.<campo>.hint` y `tools.<id>.field.<campo>.placeholder`.

## Vídeo

tools.video.scale.hint.percent = Porcentaje del original: 50 = mitad, 200 = doble (1-400). Para píxeles exactos usa el cambiador de resolución. | Percentage of the original: 50 = half, 200 = double (1-400). For exact pixels use the resolution changer.
tools.video.resize.hint.width = Ancho final en píxeles (no %). Deja el alto vacío para calcularlo manteniendo la proporción. | Final width in pixels (not %). Leave height empty to keep the aspect ratio.
tools.video.resize.hint.height = Alto final en píxeles (no %). Deja el ancho vacío para calcularlo manteniendo la proporción. | Final height in pixels (not %). Leave width empty to keep the aspect ratio.
tools.video.split.hint.mode = Por duración usa «Duración por parte»; por puntos de corte usa la lista de tiempos de «Puntos de corte». | By duration uses “Segment duration”; by cut points uses the list of times in “Cut points”.
tools.video.add_audio.hint.mode = Reemplazar sustituye el audio original; Mezclar lo combina con el nuevo. Copiar códec solo vale al reemplazar. | Replace swaps the original audio; Mix combines both. Copy codec only works with Replace.
tools.video.make_gif.hint.frame_ms = Con imágenes, cuánto dura cada una (200 ms = 5 por segundo). En vídeo, intervalo entre fotogramas (100 ms = 10 fps). | For images, how long each one is shown (200 ms = 5 per second). For video, time between frames (100 ms = 10 fps).

## Audio

tools.audio.normalize.hint.mode = EBU R128 iguala la sonoridad percibida (-16 LUFS). Pico solo baja o sube el máximo a -1 dB sin tocar la dinámica. | EBU R128 evens out perceived loudness (-16 LUFS). Peak only sets the maximum to -1 dB without changing dynamics.
tools.audio.convert_channels.hint.mode = Izquierdo/Derecho sacan ese canal como mono; Intercambiar requiere estéreo. Para mono/estéreo usa el conversor de canales. | Left/Right extract that channel as mono; Swap needs stereo. To convert mono/stereo use the mono/stereo converter.

## Archivos

tools.files.bulk_rename.hint.pattern = {n} es el número correlativo (desde «Número inicial») y {name} el nombre original sin extensión. Ejemplo: foto_{n}. | {n} is the sequential number (from “Start number”) and {name} the original name without extension. E.g. photo_{n}.
tools.files.bulk_rename.placeholder.pattern = foto_{n} | photo_{n}
tools.files.change_extension.hint.from_ext = Extensión actual sin punto (por ejemplo jpeg). Solo se renombran los archivos que la tengan. | Current extension without the dot (for example jpeg). Only files that have it are renamed.
tools.files.change_extension.hint.to_ext = Extensión nueva sin punto (jpg, png). Déjala vacía para quitar la extensión a esos archivos. | New extension without the dot (jpg, png). Leave it empty to remove the extension from those files.

## Desarrollo

tools.dev.color.convert.placeholder.color = #3b82f6 | #3b82f6
tools.dev.color.convert.hint.color = Acepta HEX (#RGB o #RRGGBB), rgb(r, g, b) 0-255 y hsl(h, s%, l%) con tono 0-360. Devuelve los tres formatos. | Accepts HEX (#RGB or #RRGGBB), rgb(r, g, b) 0-255 and hsl(h, s%, l%) with hue 0-360. Returns all three formats.
tools.dev.json.to_csv.hint.json = Pega un array JSON de objetos con las mismas claves: cada objeto será una fila y las claves la cabecera. | Paste a JSON array of objects with the same keys: each object becomes a row and the keys the header.
tools.dev.csv.to_json.hint.csv = La primera línea es la cabecera; separa columnas con comas (usa comillas si un valor lleva coma). Cada fila será un objeto. | First line is the header; separate columns with commas (quote values containing commas). Each row becomes an object.
tools.dev.uuid.generate.hint.count = Cuántos UUID v4 generar, uno por línea (de 1 a 100). | How many v4 UUIDs to generate, one per line (1 to 100).
tools.dev.uuid.generate.hint.uppercase = Muestra las letras en mayúsculas; desactivado salen en minúsculas. | Show letters in uppercase; when off they are lowercase.

## Imagen

tools.image.remove_background.hint.color = Color a hacer transparente en HEX. Déjalo vacío para detectar el color dominante en bordes y esquinas. | Color to make transparent in HEX. Leave empty to detect the dominant color along edges and corners.
tools.image.remove_background.hint.tolerance = Distancia de color (0-100): 0 quita solo el color exacto; valores altos quitan más tonos y pueden borrar la figura. | Color distance (0-100): 0 removes only the exact color; higher values remove more shades and may erase the subject.
tools.image.watermark.hint.position = Lugar donde se dibuja el texto: Centro lo centra y las demás opciones lo alinean a esa esquina. | Where the text is drawn: Center centers it and the other options align it to that corner.
tools.image.watermark.hint.opacity = Transparencia del texto: 100 es opaco y 0 invisible (por defecto 60). | Text transparency: 100 is opaque and 0 invisible (60 by default).
tools.image.batch_convert.hint.files = Varias imágenes, una por línea (puedes soltarlas aquí). Déjalo vacío si prefieres indicar una carpeta abajo. | Several images, one per line (you can drop them here). Leave empty if you prefer to pick a folder below.

## PDF y documentos

tools.pdf.split.hint.ranges = Cada rango crea un PDF: 1-3,5 hace uno con 1-3 y otro con la 5 (7- = de la 7 al final). Vacío para dividir cada N páginas. | Each range makes one PDF: 1-3,5 gives 1-3 and 5 (7- = 7 to the end). Leave empty to split every N pages.
tools.pdf.extract_pages.hint.pages = Páginas a conservar, separadas por comas y en orden: 1,3,5-7 (5-7 incluye 5, 6 y 7); 7- va de la 7 al final. | Pages to keep, comma-separated and in order: 1,3,5-7 (5-7 includes 5, 6 and 7); 7- means 7 to the end.
tools.pdf.remove_pages.hint.pages = Páginas a quitar, separadas por comas: 1,3,5-7 (5-7 incluye 5, 6 y 7). No se pueden quitar todas. | Pages to remove, comma-separated: 1,3,5-7 (5-7 includes 5, 6 and 7). You cannot remove every page.
tools.pdf.reorder_pages.hint.order = Orden nuevo con todas las páginas una sola vez: 3,1,2 pone la 3 delante y luego la 1 y la 2. | New order with every page once: 3,1,2 puts page 3 first, then 1 and 2.
tools.pdf.watermark.hint.position = Centro escribe el texto en diagonal sobre la página; las esquinas lo colocan recto en esa esquina. | Center draws the text diagonally across the page; the corner options place it straight in that corner.
tools.pdf.watermark.hint.pages = Páginas donde poner la marca, p. ej. 1-3,5. Déjalo vacío para todas. | Pages to stamp, e.g. 1-3,5. Leave empty for all pages.
tools.pdf.page_numbers.hint.pages = Páginas que se numeran, p. ej. 2- para saltar la portada o 1,3-4. Déjalo vacío para todas. | Pages to number, e.g. 2- to skip the cover or 1,3-4. Leave empty for all pages.
tools.doc.markdown_to_pdf.hint.file = Títulos #, **negrita**, *cursiva*, `código`, listas (- o 1.), citas >, bloques ``` y párrafos. No enlaces, imágenes ni tablas. | Headings #, **bold**, *italic*, `code`, lists (- or 1.), > quotes, ``` blocks and paragraphs. No links, images or tables.

## Sistema

tools.system.qr_read.hint.file = Deja vacío para seleccionar una región de la pantalla. | Leave empty to select a region of the screen.
tools.system.qr_read.placeholder.file = Sin archivo: seleccionar región de la pantalla | No file: pick a screen region

## Calculadora

tools.calc.dates.hint.date = Fecha en formato YYYY-MM-DD (año-mes-día), por ejemplo 2026-12-24. | Date as YYYY-MM-DD (year-month-day), for example 2026-12-24.
tools.calc.date_diff.hint.start = Fecha inicial en formato YYYY-MM-DD, por ejemplo 2026-12-01. | Start date as YYYY-MM-DD, for example 2026-12-01.
tools.calc.date_diff.hint.end = Fecha final en formato YYYY-MM-DD, por ejemplo 2026-12-31. | End date as YYYY-MM-DD, for example 2026-12-31.
tools.calc.time_format.hint.time = Hora en 24 h (18:30) o en 12 h con AM/PM (6:30 PM). Devuelve el formato contrario. | Time in 24 h (18:30) or 12 h with AM/PM (6:30 PM). Returns the other format.
tools.calc.roman.hint.value = Número del 1 al 3999 (2026) o su romano canónico en mayúsculas (MMXXVI); devuelve el otro formato. | Number from 1 to 3999 (2026) or its canonical uppercase Roman numeral (MMXXVI); returns the other format.

## Claves sustituidas (obsoletas, se pueden borrar de locales al integrar)

tools.video.scale.field.percent.hint
tools.video.resize.field.width.hint
tools.video.resize.field.height.hint
tools.video.make_gif.field.frame_ms.hint
tools.audio.normalize.field.mode.hint
tools.audio.convert_channels.field.mode.hint
tools.files.bulk_rename.field.pattern.placeholder
tools.files.bulk_rename.field.pattern.hint
tools.files.change_extension.field.to_ext.hint
tools.dev.color.convert.field.color.placeholder
tools.dev.color.convert.field.color.hint
tools.dev.uuid.generate.field.count.hint
tools.image.remove_background.field.color.hint
tools.image.remove_background.field.tolerance.hint
tools.image.watermark.field.opacity.hint
tools.image.batch_convert.field.files.hint
tools.pdf.split.field.ranges.hint
tools.pdf.extract_pages.field.pages.hint
tools.pdf.remove_pages.field.pages.hint
tools.pdf.reorder_pages.field.order.hint
tools.pdf.watermark.field.pages.hint
tools.pdf.page_numbers.field.pages.hint
tools.doc.markdown_to_pdf.field.file.hint
tools.system.qr_read.field.file.hint
tools.calc.time_format.field.time.hint
tools.calc.roman.field.value.hint
