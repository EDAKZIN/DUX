# Claves i18n nuevas de Tools (tanda 3, audio y vídeo)

Las añade el agente principal en `crates/core/locales/es.txt` y `en.txt`.
Formato de cada línea: clave, luego el texto en español, un separador `|` y el texto en inglés.

Notas:
- Prefijos: `tools.video.*` (categoría Vídeo) y `tools.audio.*` (categoría Audio); los filtros comunes usan `tools.media.filter.*`.
- `video.resize` cambia a ancho/alto exactos (con proporción opcional); `video.scale` escala por porcentaje.
- `audio.channels` cambia el número de canales (mono/estéreo); `audio.convert_channels` enruta o extrae canales (izquierdo, derecho o intercambio).
- Los mensajes de error de validación son texto directo en español en el código (igual que en las tandas anteriores).

## Filtros de archivo

tools.media.filter.video = Vídeos | Videos
tools.media.filter.gif = Archivos GIF | GIF files
tools.media.filter.audio = Archivos de audio | Audio files
tools.media.filter.audio_out = Audio de salida (MP3, WAV, FLAC, AAC, M4A, OGG) | Output audio (MP3, WAV, FLAC, AAC, M4A, OGG)

## Vídeo: Convertir

tools.video.convert.title = Convertidor de vídeo | Video converter
tools.video.convert.description = Convierte entre MP4, MKV, WebM, MOV y AVI con códecs habituales de vídeo (H.264, H.265, VP9, VP8, AV1, MPEG-4 o copia) y audio (AAC, MP3, Opus, Vorbis, copia o sin audio). | Converts between MP4, MKV, WebM, MOV and AVI with common video codecs (H.264, H.265, VP9, VP8, AV1, MPEG-4 or copy) and audio codecs (AAC, MP3, Opus, Vorbis, copy or no audio).
tools.video.convert.field.file = Archivo | File
tools.video.convert.field.format = Formato de destino | Target format
tools.video.convert.field.video_codec = Códec de vídeo | Video codec
tools.video.convert.field.video_codec.hint = Automático usa el códec propio del contenedor (H.264 en MP4/MOV/MKV, VP9 en WebM, MPEG-4 en AVI). | Auto uses the container's own codec (H.264 in MP4/MOV/MKV, VP9 in WebM, MPEG-4 in AVI).
tools.video.convert.field.audio_codec = Códec de audio | Audio codec
tools.video.convert.field.audio_codec.hint = Automático recomienda AAC en MP4/MOV/MKV, Opus en WebM y MP3 en AVI. | Auto chooses AAC in MP4/MOV/MKV, Opus in WebM and MP3 in AVI.
tools.video.convert.field.quality = Calidad (CRF) | Quality (CRF)
tools.video.convert.field.quality.hint = Entre 0 y 51, menor es más calidad (23 por defecto). Define el CRF en VP9/VP8/AV1; en H.264, H.265 y MPEG-4 se traduce a tasa de bits o cuantizador. | From 0 to 51, lower is better quality (23 by default). Sets the CRF in VP9/VP8/AV1; in H.264, H.265 and MPEG-4 it maps to bitrate or quantizer.
tools.video.convert.field.output = Archivo de salida | Output file
tools.video.convert.field.output.hint = Opcional. Si se deja vacío se guarda junto al original; si el nombre coincide con la entrada se añade «-convertido». | Optional. If left empty it is saved next to the original; if the name matches the input, “-convertido” is appended.
tools.video.convert.opt.mp4 = MP4 (.mp4) | MP4 (.mp4)
tools.video.convert.opt.mkv = MKV (.mkv) | MKV (.mkv)
tools.video.convert.opt.webm = WebM (.webm) | WebM (.webm)
tools.video.convert.opt.mov = MOV (.mov) | MOV (.mov)
tools.video.convert.opt.avi = AVI (.avi) | AVI (.avi)
tools.video.convert.opt.auto = Automático | Auto
tools.video.convert.opt.h264 = H.264 | H.264
tools.video.convert.opt.hevc = H.265 (HEVC) | H.265 (HEVC)
tools.video.convert.opt.vp9 = VP9 | VP9
tools.video.convert.opt.vp8 = VP8 | VP8
tools.video.convert.opt.av1 = AV1 | AV1
tools.video.convert.opt.mpeg4 = MPEG-4 | MPEG-4
tools.video.convert.opt.copy = Copiar sin recodificar | Copy without re-encoding
tools.video.convert.opt.aac = AAC | AAC
tools.video.convert.opt.mp3 = MP3 | MP3
tools.video.convert.opt.opus = Opus | Opus
tools.video.convert.opt.vorbis = Vorbis | Vorbis
tools.video.convert.opt.none = Sin audio | No audio
tools.video.convert.progress = Convirtiendo vídeo | Converting video

## Vídeo: Recortar

tools.video.trim.title = Recortador de vídeo | Video trimmer
tools.video.trim.description = Recorta un fragmento del vídeo indicando inicio y fin (HH:MM:SS.mmm o segundos). Si no se indica ninguno se procesa completo. | Trims a video fragment by start and end time (HH:MM:SS.mmm or seconds). If neither is given the whole video is processed.
tools.video.trim.field.file = Archivo | File
tools.video.trim.field.start = Inicio | Start
tools.video.trim.field.start.placeholder = 00:00:01.000 | 00:00:01.000
tools.video.trim.field.start.hint = Opcional. Tiempo de inicio en HH:MM:SS.mmm o segundos; vacío desde el principio. | Optional. Start time as HH:MM:SS.mmm or seconds; empty means from the beginning.
tools.video.trim.field.end = Fin | End
tools.video.trim.field.end.placeholder = 00:00:05.000 | 00:00:05.000
tools.video.trim.field.end.hint = Opcional. Tiempo final en HH:MM:SS.mmm o segundos; vacío hasta el final. | Optional. End time as HH:MM:SS.mmm or seconds; empty means to the end.
tools.video.trim.field.copy = Copiar sin recodificar | Copy without re-encoding
tools.video.trim.field.copy.hint = Más rápido pero corta en los fotogramas clave; desactívalo para un corte exacto. | Faster but cuts at keyframes; turn off for an exact cut.
tools.video.trim.field.output = Archivo de salida | Output file
tools.video.trim.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-recortado». | Optional. If left empty it is saved next to the original with the “-recortado” suffix.
tools.video.trim.progress = Recortando vídeo | Trimming video

## Vídeo: Dividir

tools.video.split.title = Divisor de vídeo | Video splitter
tools.video.split.description = Divide un vídeo en partes por duración fija o en los puntos de corte indicados. | Splits a video into parts by fixed duration or at the given cut points.
tools.video.split.field.file = Archivo | File
tools.video.split.field.mode = Modo | Mode
tools.video.split.field.part_duration = Duración por parte | Duration per part
tools.video.split.field.part_duration.placeholder = 00:00:10.000 | 00:00:10.000
tools.video.split.field.part_duration.hint = Solo para el modo Duración. En HH:MM:SS.mmm o segundos. | Only for Duration mode. As HH:MM:SS.mmm or seconds.
tools.video.split.field.cuts = Puntos de corte | Cut points
tools.video.split.field.cuts.placeholder = 00:00:05.000\n00:00:12.000 | 00:00:05.000\n00:00:12.000
tools.video.split.field.cuts.hint = Solo para el modo Cortes. Un tiempo por línea, en orden creciente y dentro de la duración. | Only for Cut mode. One time per line, in increasing order and within the duration.
tools.video.split.field.copy = Copiar sin recodificar | Copy without re-encoding
tools.video.split.field.copy.hint = Más rápido pero corta en los fotogramas clave; desactívalo para cortes exactos. | Faster but cuts at keyframes; turn off for exact cuts.
tools.video.split.field.output_folder = Carpeta de salida | Output folder
tools.video.split.field.output_folder.hint = Opcional. Si se deja vacía se crea una carpeta «-partes» junto al original. | Optional. If left empty a “-partes” folder is created next to the original.
tools.video.split.opt.duration = Por duración | By duration
tools.video.split.opt.cuts = Por puntos de corte | By cut points
tools.video.split.progress = Dividiendo vídeo | Splitting video
tools.video.split.out.parts = Partes generadas | Generated parts

## Vídeo: Unir

tools.video.concat.title = Unión de vídeos | Video joiner
tools.video.concat.description = Une varios vídeos en orden. Si comparten códecs y resolución los copia sin recodificar; si no, los recodifica y ajusta a la primera resolución. | Joins several videos in order. If they share codecs and resolution it copies them without re-encoding; otherwise it re-encodes and fits to the first resolution.
tools.video.concat.field.files = Vídeos a unir | Videos to join
tools.video.concat.field.files.placeholder = C:\ruta\uno.mp4\nC:\ruta\dos.mp4 | C:\path\one.mp4\nC:\path\two.mp4
tools.video.concat.field.files.hint = Un archivo por línea, en el orden en que se unirán. | One file per line, in the order they will be joined.
tools.video.concat.field.copy = Copiar si los códecs son compatibles | Copy if codecs are compatible
tools.video.concat.field.copy.hint = Si los códecs, resolución o pistas de audio no coinciden se recodifica igualmente. | If codecs, resolution or audio tracks do not match it re-encodes anyway.
tools.video.concat.field.output = Archivo de salida | Output file
tools.video.concat.field.output.hint = Opcional. Si se deja vacío se guarda junto al primer vídeo con el sufijo «-unido». | Optional. If left empty it is saved next to the first video with the “-unido” suffix.
tools.video.concat.progress = Uniendo vídeos | Joining videos

## Vídeo: Extraer audio

tools.video.extract_audio.title = Extractor de audio de vídeo | Video audio extractor
tools.video.extract_audio.description = Extrae la pista de audio de un vídeo a MP3, M4A, OGG, WAV o FLAC. | Extracts the audio track from a video to MP3, M4A, OGG, WAV or FLAC.
tools.video.extract_audio.field.file = Vídeo | Video
tools.video.extract_audio.field.format = Formato de audio | Audio format
tools.video.extract_audio.field.quality = Calidad | Quality
tools.video.extract_audio.field.quality.hint = Para formatos con pérdida: baja (128 kb/s), normal (192 kb/s) o alta (256 kb/s). WAV y FLAC no la usan. | For lossy formats: low (128 kb/s), normal (192 kb/s) or high (256 kb/s). WAV and FLAC ignore it.
tools.video.extract_audio.field.output = Archivo de salida | Output file
tools.video.extract_audio.field.output.hint = Opcional. Si se deja vacío se guarda junto al vídeo con la extensión elegida. | Optional. If left empty it is saved next to the video with the chosen extension.
tools.video.extract_audio.opt.mp3 = MP3 (.mp3) | MP3 (.mp3)
tools.video.extract_audio.opt.m4a = M4A / AAC (.m4a) | M4A / AAC (.m4a)
tools.video.extract_audio.opt.ogg = OGG Vorbis (.ogg) | OGG Vorbis (.ogg)
tools.video.extract_audio.opt.wav = WAV PCM (.wav) | WAV PCM (.wav)
tools.video.extract_audio.opt.flac = FLAC (.flac) | FLAC (.flac)
tools.video.extract_audio.opt.low = Baja (128 kb/s) | Low (128 kb/s)
tools.video.extract_audio.opt.normal = Normal (192 kb/s) | Normal (192 kb/s)
tools.video.extract_audio.opt.high = Alta (256 kb/s) | High (256 kb/s)
tools.video.extract_audio.progress = Extrayendo audio | Extracting audio

## Vídeo: Cambiar resolución

tools.video.resize.title = Cambiador de resolución de vídeo | Video resizer
tools.video.resize.description = Cambia el ancho y/o el alto del vídeo a un tamaño exacto; si falta una dimensión se calcula manteniendo la proporción. Con proporción activada encaja dentro del tamaño indicado. | Changes the video width and/or height to an exact size; if one dimension is missing it is computed preserving the aspect ratio. With aspect enabled it fits inside the given size.
tools.video.resize.field.file = Archivo | File
tools.video.resize.field.width = Ancho (px) | Width (px)
tools.video.resize.field.width.placeholder = 1280 | 1280
tools.video.resize.field.width.hint = Opcional si indicas el alto. El resultado se ajusta a píxeles pares. | Optional if height is given. The result is adjusted to even pixels.
tools.video.resize.field.height = Alto (px) | Height (px)
tools.video.resize.field.height.placeholder = 720 | 720
tools.video.resize.field.height.hint = Opcional si indicas el ancho. El resultado se ajusta a píxeles pares. | Optional if width is given. The result is adjusted to even pixels.
tools.video.resize.field.keep_aspect = Mantener proporción | Keep aspect ratio
tools.video.resize.field.keep_aspect.hint = Si se desactiva y hay ancho y alto, deforma al tamaño exacto. | If disabled and both width and height are given, it stretches to the exact size.
tools.video.resize.field.output = Archivo de salida | Output file
tools.video.resize.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-redimensionado». | Optional. If left empty it is saved next to the original with the “-redimensionado” suffix.
tools.video.resize.progress = Redimensionando vídeo | Resizing video

## Vídeo: Rotar

tools.video.rotate.title = Rotador de vídeos | Video rotator
tools.video.rotate.description = Gira el vídeo 90, 180 o 270 grados. | Rotates the video 90, 180 or 270 degrees.
tools.video.rotate.field.file = Archivo | File
tools.video.rotate.field.angle = Ángulo | Angle
tools.video.rotate.field.output = Archivo de salida | Output file
tools.video.rotate.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-rotado». | Optional. If left empty it is saved next to the original with the “-rotado” suffix.
tools.video.rotate.opt.90 = 90° (horario) | 90° (clockwise)
tools.video.rotate.opt.180 = 180° | 180°
tools.video.rotate.opt.270 = 270° (antihorario) | 270° (counterclockwise)
tools.video.rotate.progress = Rotando vídeo | Rotating video

## Vídeo: Voltear

tools.video.flip.title = Volteador de vídeos | Video flipper
tools.video.flip.description = Voltea el vídeo horizontal o verticalmente (espejo). | Flips the video horizontally or vertically (mirror).
tools.video.flip.field.file = Archivo | File
tools.video.flip.field.direction = Dirección | Direction
tools.video.flip.field.output = Archivo de salida | Output file
tools.video.flip.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-volteado». | Optional. If left empty it is saved next to the original with the “-volteado” suffix.
tools.video.flip.opt.horizontal = Horizontal | Horizontal
tools.video.flip.opt.vertical = Vertical | Vertical
tools.video.flip.progress = Volteando vídeo | Flipping video

## Vídeo: GIF a vídeo

tools.video.gif_to_video.title = Conversor de GIF a vídeo | GIF to video converter
tools.video.gif_to_video.description = Convierte un GIF animado a MP4 (H.264) o WebM (VP9). | Converts an animated GIF to MP4 (H.264) or WebM (VP9).
tools.video.gif_to_video.field.file = Archivo GIF | GIF file
tools.video.gif_to_video.field.format = Formato de salida | Output format
tools.video.gif_to_video.field.output = Archivo de salida | Output file
tools.video.gif_to_video.field.output.hint = Opcional. Si se deja vacío se guarda junto al GIF con el sufijo «-gif». | Optional. If left empty it is saved next to the GIF with the “-gif” suffix.
tools.video.gif_to_video.opt.mp4 = MP4 (H.264) | MP4 (H.264)
tools.video.gif_to_video.opt.webm = WebM (VP9) | WebM (VP9)
tools.video.gif_to_video.progress = Convirtiendo GIF a vídeo | Converting GIF to video

## Vídeo: Vídeo a GIF

tools.video.to_gif.title = Conversor de vídeo a GIF | Video to GIF converter
tools.video.to_gif.description = Crea un GIF a partir de un vídeo con los fotogramas por segundo, ancho y rango opcionales; usa paleta optimizada. | Creates a GIF from a video with optional frames per second, width and range; uses an optimized palette.
tools.video.to_gif.field.file = Archivo | File
tools.video.to_gif.field.fps = Fotogramas por segundo | Frames per second
tools.video.to_gif.field.fps.hint = Entre 1 y 50 (12 por defecto). | Between 1 and 50 (12 by default).
tools.video.to_gif.field.width = Ancho (px) | Width (px)
tools.video.to_gif.field.width.hint = Entre 16 y 1920 píxeles; el alto mantiene la proporción. | Between 16 and 1920 pixels; height keeps the aspect ratio.
tools.video.to_gif.field.start = Inicio | Start
tools.video.to_gif.field.start.placeholder = 00:00:00.000 | 00:00:00.000
tools.video.to_gif.field.start.hint = Opcional. Inicio del fragmento en HH:MM:SS.mmm o segundos. | Optional. Start of the clip as HH:MM:SS.mmm or seconds.
tools.video.to_gif.field.end = Fin | End
tools.video.to_gif.field.end.placeholder = 00:00:05.000 | 00:00:05.000
tools.video.to_gif.field.end.hint = Opcional. Fin del fragmento en HH:MM:SS.mmm o segundos. | Optional. End of the clip as HH:MM:SS.mmm or seconds.
tools.video.to_gif.field.output = Archivo de salida | Output file
tools.video.to_gif.field.output.hint = Opcional. Si se deja vacío se guarda junto al vídeo con extensión «.gif». | Optional. If left empty it is saved next to the video with a “.gif” extension.
tools.video.to_gif.progress = Creando GIF | Creating GIF
tools.video.to_gif.progress.palette = Generando paleta de color | Generating color palette

## Vídeo: Generador de GIF

tools.video.make_gif.title = Generador de GIF | GIF maker
tools.video.make_gif.description = Genera un GIF animado a partir de varias imágenes (una por línea) o de un vídeo, indicando la duración de cada fotograma. | Builds an animated GIF from several images (one per line) or a video, given the duration of each frame.
tools.video.make_gif.field.files = Imágenes o vídeo | Images or video
tools.video.make_gif.field.files.placeholder = C:\ruta\foto1.png\nC:\ruta\foto2.png | C:\path\photo1.png\nC:\path\photo2.png
tools.video.make_gif.field.files.hint = Un archivo por línea: varias imágenes o un único vídeo (MP4, MKV, WebM, MOV, AVI o GIF). | One file per line: several images or a single video (MP4, MKV, WebM, MOV, AVI or GIF).
tools.video.make_gif.field.frame_ms = Duración por fotograma (ms) | Frame duration (ms)
tools.video.make_gif.field.frame_ms.hint = Entre 20 y 10000 ms. En vídeo fija los fotogramas por segundo (1000 / ms). | Between 20 and 10000 ms. For video it sets the frame rate (1000 / ms).
tools.video.make_gif.field.width = Ancho (px) | Width (px)
tools.video.make_gif.field.width.hint = Entre 16 y 1920 píxeles; el alto mantiene la proporción. | Between 16 and 1920 pixels; height keeps the aspect ratio.
tools.video.make_gif.field.output = Archivo de salida | Output file
tools.video.make_gif.field.output.hint = Opcional. Si se deja vacío se guarda junto al primer archivo con extensión «.gif». | Optional. If left empty it is saved next to the first file with a “.gif” extension.
tools.video.make_gif.progress = Generando GIF | Building GIF

## Vídeo: Escalar por porcentaje

tools.video.scale.title = Redimensionador de vídeo por porcentaje | Video scaler by percentage
tools.video.scale.description = Escala el vídeo manteniendo la proporción según un porcentaje del tamaño original (por ejemplo 50 lo reduce a la mitad). Para tamaños exactos usa el cambiador de resolución. | Scales the video preserving the aspect ratio by a percentage of the original size (e.g. 50 halves it). For exact sizes use the resizer.
tools.video.scale.field.file = Archivo | File
tools.video.scale.field.percent = Porcentaje (%) | Percentage (%)
tools.video.scale.field.percent.placeholder = 50 | 50
tools.video.scale.field.percent.hint = Entre 1 y 400; el resultado se ajusta a píxeles pares. | Between 1 and 400; the result is adjusted to even pixels.
tools.video.scale.field.output = Archivo de salida | Output file
tools.video.scale.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-escalado». | Optional. If left empty it is saved next to the original with the “-escalado” suffix.
tools.video.scale.progress = Escalando vídeo | Scaling video

## Vídeo: Quitar audio

tools.video.remove_audio.title = Eliminador de audio de vídeos | Video audio remover
tools.video.remove_audio.description = Elimina la pista de audio del vídeo y conserva solo la imagen. | Removes the audio track from the video and keeps only the picture.
tools.video.remove_audio.field.file = Archivo | File
tools.video.remove_audio.field.output = Archivo de salida | Output file
tools.video.remove_audio.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-sin-audio». | Optional. If left empty it is saved next to the original with the “-sin-audio” suffix.
tools.video.remove_audio.progress = Quitando audio | Removing audio

## Vídeo: Añadir audio

tools.video.add_audio.title = Añadir audio a vídeo | Add audio to video
tools.video.add_audio.description = Añade o reemplaza la pista de audio de un vídeo con un archivo de audio; también puede mezclarla con el audio original. | Adds or replaces a video's audio track with an audio file; it can also mix it with the original audio.
tools.video.add_audio.field.video = Vídeo | Video
tools.video.add_audio.field.audio = Audio | Audio
tools.video.add_audio.field.mode = Modo | Mode
tools.video.add_audio.field.audio_codec = Códec de audio | Audio codec
tools.video.add_audio.field.audio_codec.hint = Automático recodifica al códec adecuado del contenedor; Copiar conserva la pista original si el contenedor la admite (solo en modo Reemplazar). | Auto re-encodes to the container's proper codec; Copy keeps the original track if the container supports it (Replace mode only).
tools.video.add_audio.field.output = Archivo de salida | Output file
tools.video.add_audio.field.output.hint = Opcional. Si se deja vacío se guarda junto al vídeo con el sufijo «-con-audio». | Optional. If left empty it is saved next to the video with the “-con-audio” suffix.
tools.video.add_audio.opt.replace = Reemplazar audio | Replace audio
tools.video.add_audio.opt.mix = Mezclar con el audio original | Mix with original audio
tools.video.add_audio.opt.auto = Recodificar (automático) | Re-encode (auto)
tools.video.add_audio.opt.copy = Copiar pista | Copy track
tools.video.add_audio.progress = Añadiendo audio | Adding audio

## Vídeo: Velocidad

tools.video.speed.title = Cambiador de velocidad de vídeo | Video speed changer
tools.video.speed.description = Acelera o ralentiza un vídeo entre 0.25x y 4x ajustando también el audio. | Speeds up or slows down a video between 0.25x and 4x, adjusting audio too.
tools.video.speed.field.file = Archivo | File
tools.video.speed.field.speed = Velocidad (factor) | Speed (factor)
tools.video.speed.field.speed.placeholder = 1.5 | 1.5
tools.video.speed.field.speed.hint = Entre 0.25 y 4 (2 = el doble de rápido, 0.5 = la mitad). | Between 0.25 and 4 (2 = twice as fast, 0.5 = half).
tools.video.speed.field.output = Archivo de salida | Output file
tools.video.speed.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-velocidad». | Optional. If left empty it is saved next to the original with the “-velocidad” suffix.
tools.video.speed.progress = Cambiando velocidad del vídeo | Changing video speed

## Vídeo: Detector de propiedades

tools.video.probe.title = Detector de duración, resolución y códec | Duration, resolution and codec detector
tools.video.probe.description = Analiza un archivo multimedia con ffprobe y muestra contenedor, duración, resolución, fotogramas por segundo, códecs y bitrates. | Analyzes a media file with ffprobe and shows container, duration, resolution, frames per second, codecs and bitrates.
tools.video.probe.field.file = Archivo | File
tools.video.probe.out.file = Archivo | File
tools.video.probe.out.container = Contenedor | Container
tools.video.probe.out.unknown = Desconocido | Unknown
tools.video.probe.out.duration = Duración | Duration
tools.video.probe.out.resolution = Resolución | Resolution
tools.video.probe.out.fps = Fotogramas por segundo | Frames per second
tools.video.probe.out.video_codec = Códec de vídeo | Video codec
tools.video.probe.out.audio_codec = Códec de audio | Audio codec
tools.video.probe.out.no_video = Sin pista de vídeo | No video track
tools.video.probe.out.no_audio = Sin pista de audio | No audio track
tools.video.probe.out.channels = Canales | Channels
tools.video.probe.out.sample_rate = Frecuencia de muestreo | Sample rate
tools.video.probe.out.bitrate = Bitrate total | Overall bitrate

## Audio: Convertir

tools.audio.convert.title = Convertidor de audio | Audio converter
tools.audio.convert.description = Convierte audio entre MP3, WAV, FLAC, AAC, M4A y OGG; el bitrate solo se aplica a los formatos con pérdida. | Converts audio between MP3, WAV, FLAC, AAC, M4A and OGG; bitrate only applies to lossy formats.
tools.audio.convert.field.file = Archivo | File
tools.audio.convert.field.format = Formato de destino | Target format
tools.audio.convert.field.bitrate = Bitrate | Bitrate
tools.audio.convert.field.bitrate.hint = Solo para MP3, AAC/M4A y OGG; WAV y FLAC van sin pérdida. | Only for MP3, AAC/M4A and OGG; WAV and FLAC are lossless.
tools.audio.convert.field.output = Archivo de salida | Output file
tools.audio.convert.field.output.hint = Opcional. Si se deja vacío se guarda junto al original; si el nombre coincide con la entrada se añade «-convertido». | Optional. If left empty it is saved next to the original; if the name matches the input, “-convertido” is appended.
tools.audio.convert.opt.mp3 = MP3 (.mp3) | MP3 (.mp3)
tools.audio.convert.opt.wav = WAV PCM (.wav) | WAV PCM (.wav)
tools.audio.convert.opt.flac = FLAC (.flac) | FLAC (.flac)
tools.audio.convert.opt.aac = AAC (.aac) | AAC (.aac)
tools.audio.convert.opt.m4a = M4A / AAC (.m4a) | M4A / AAC (.m4a)
tools.audio.convert.opt.ogg = OGG Vorbis (.ogg) | OGG Vorbis (.ogg)
tools.audio.convert.opt.128 = 128 kb/s | 128 kb/s
tools.audio.convert.opt.192 = 192 kb/s | 192 kb/s
tools.audio.convert.opt.256 = 256 kb/s | 256 kb/s
tools.audio.convert.opt.320 = 320 kb/s | 320 kb/s
tools.audio.convert.progress = Convirtiendo audio | Converting audio

## Audio: Recortar

tools.audio.trim.title = Recortador de audio | Audio trimmer
tools.audio.trim.description = Recorta un fragmento del audio indicando inicio y fin (HH:MM:SS.mmm o segundos). | Trims an audio fragment by start and end time (HH:MM:SS.mmm or seconds).
tools.audio.trim.field.file = Archivo | File
tools.audio.trim.field.start = Inicio | Start
tools.audio.trim.field.start.placeholder = 00:00:01.000 | 00:00:01.000
tools.audio.trim.field.start.hint = Opcional. Tiempo de inicio en HH:MM:SS.mmm o segundos; vacío desde el principio. | Optional. Start time as HH:MM:SS.mmm or seconds; empty means from the beginning.
tools.audio.trim.field.end = Fin | End
tools.audio.trim.field.end.placeholder = 00:00:05.000 | 00:00:05.000
tools.audio.trim.field.end.hint = Opcional. Tiempo final en HH:MM:SS.mmm o segundos; vacío hasta el final. | Optional. End time as HH:MM:SS.mmm or seconds; empty means to the end.
tools.audio.trim.field.output = Archivo de salida | Output file
tools.audio.trim.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-recortado». | Optional. If left empty it is saved next to the original with the “-recortado” suffix.
tools.audio.trim.progress = Recortando audio | Trimming audio

## Audio: Unir

tools.audio.concat.title = Unión de archivos de audio | Audio file joiner
tools.audio.concat.description = Une varios archivos de audio en orden. Si comparten formato y propiedades los copia sin recodificar; si no, los recodifica al formato de salida. | Joins several audio files in order. If they share format and properties it copies them without re-encoding; otherwise it re-encodes to the output format.
tools.audio.concat.field.files = Archivos a unir | Files to join
tools.audio.concat.field.files.placeholder = C:\ruta\uno.mp3\nC:\ruta\dos.mp3 | C:\path\one.mp3\nC:\path\two.mp3
tools.audio.concat.field.files.hint = Un archivo por línea, en el orden en que se unirán. | One file per line, in the order they will be joined.
tools.audio.concat.field.output = Archivo de salida | Output file
tools.audio.concat.field.output.hint = Opcional. Si se deja vacío se guarda junto al primer audio con el sufijo «-unido» y su formato. | Optional. If left empty it is saved next to the first audio with the “-unido” suffix and its format.
tools.audio.concat.progress = Uniendo audio | Joining audio

## Audio: Dividir

tools.audio.split.title = Divisor de audio | Audio splitter
tools.audio.split.description = Divide un audio en partes por duración fija o en los puntos de corte indicados. | Splits audio into parts by fixed duration or at the given cut points.
tools.audio.split.field.file = Archivo | File
tools.audio.split.field.mode = Modo | Mode
tools.audio.split.field.part_duration = Duración por parte | Duration per part
tools.audio.split.field.part_duration.placeholder = 00:00:10.000 | 00:00:10.000
tools.audio.split.field.part_duration.hint = Solo para el modo Duración. En HH:MM:SS.mmm o segundos. | Only for Duration mode. As HH:MM:SS.mmm or seconds.
tools.audio.split.field.cuts = Puntos de corte | Cut points
tools.audio.split.field.cuts.placeholder = 00:00:05.000\n00:00:12.000 | 00:00:05.000\n00:00:12.000
tools.audio.split.field.cuts.hint = Solo para el modo Cortes. Un tiempo por línea, en orden creciente y dentro de la duración. | Only for Cut mode. One time per line, in increasing order and within the duration.
tools.audio.split.field.copy = Copiar sin recodificar | Copy without re-encoding
tools.audio.split.field.copy.hint = Solo si el formato de salida coincide con el de entrada; puede cortar con imprecisión de fotogramas. | Only if the output format matches the input; cuts may be frame-inaccurate.
tools.audio.split.field.output_folder = Carpeta de salida | Output folder
tools.audio.split.field.output_folder.hint = Opcional. Si se deja vacía se crea una carpeta «-partes» junto al original. | Optional. If left empty a “-partes” folder is created next to the original.
tools.audio.split.opt.duration = Por duración | By duration
tools.audio.split.opt.cuts = Por puntos de corte | By cut points
tools.audio.split.progress = Dividiendo audio | Splitting audio
tools.audio.split.out.parts = Partes generadas | Generated parts

## Audio: Convertir a mono/estéreo

tools.audio.channels.title = Conversor de audio a mono/estéreo | Audio mono/stereo converter
tools.audio.channels.description = Cambia el número de canales del audio: lo convierte a mono (1 canal) o a estéreo (2 canales). Para elegir un canal concreto o intercambiarlos usa el conversor de canales. | Changes the number of audio channels: converts to mono (1 channel) or stereo (2 channels). To pick a single channel or swap them use the channel converter.
tools.audio.channels.field.file = Archivo | File
tools.audio.channels.field.channels = Canales | Channels
tools.audio.channels.field.output = Archivo de salida | Output file
tools.audio.channels.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-canales». | Optional. If left empty it is saved next to the original with the “-canales” suffix.
tools.audio.channels.opt.mono = Mono (1 canal) | Mono (1 channel)
tools.audio.channels.opt.stereo = Estéreo (2 canales) | Stereo (2 channels)
tools.audio.channels.progress = Convirtiendo canales | Converting channels

## Audio: Cambiar volumen

tools.audio.volume.title = Cambiador de volumen de audio | Audio volume changer
tools.audio.volume.description = Sube o baja el volumen de un audio indicando un porcentaje (100 = igual) o decibelios (0 dB = igual). | Raises or lowers audio volume given a percentage (100 = unchanged) or decibels (0 dB = unchanged).
tools.audio.volume.field.file = Archivo | File
tools.audio.volume.field.amount = Volumen | Volume
tools.audio.volume.field.amount.placeholder = 150 | 150
tools.audio.volume.field.amount.hint = Porcentaje entre 0 y 1000, o decibelios entre -60 y 60 según la unidad. | Percentage from 0 to 1000, or decibels from -60 to 60 depending on the unit.
tools.audio.volume.field.unit = Unidad | Unit
tools.audio.volume.field.output = Archivo de salida | Output file
tools.audio.volume.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-volumen». | Optional. If left empty it is saved next to the original with the “-volumen” suffix.
tools.audio.volume.opt.percent = Porcentaje (%) | Percentage (%)
tools.audio.volume.opt.db = Decibelios (dB) | Decibels (dB)
tools.audio.volume.progress = Cambiando volumen | Changing volume

## Audio: Normalizar

tools.audio.normalize.title = Normalizador de audio | Audio normalizer
tools.audio.normalize.description = Normaliza el volumen de un audio con el estándar de sonoridad EBU R128 (-16 LUFS) o llevando el pico a -1 dB. | Normalizes audio level using the EBU R128 loudness standard (-16 LUFS) or bringing the peak to -1 dB.
tools.audio.normalize.field.file = Archivo | File
tools.audio.normalize.field.mode = Modo | Mode
tools.audio.normalize.field.mode.hint = EBU R128 hace dos pasadas para ajustar la sonoridad media; Pico mide el máximo y lo sube o baja a -1 dB. | EBU R128 runs two passes to match average loudness; Peak measures the maximum and raises or lowers it to -1 dB.
tools.audio.normalize.field.output = Archivo de salida | Output file
tools.audio.normalize.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-normalizado». | Optional. If left empty it is saved next to the original with the “-normalizado” suffix.
tools.audio.normalize.opt.loudnorm = EBU R128 (sonoridad -16 LUFS) | EBU R128 (-16 LUFS loudness)
tools.audio.normalize.opt.peak = Pico (-1 dB) | Peak (-1 dB)
tools.audio.normalize.progress = Normalizando audio | Normalizing audio
tools.audio.normalize.progress.analyze = Analizando nivel de audio | Analyzing audio level

## Audio: Velocidad

tools.audio.speed.title = Cambiador de velocidad de audio | Audio speed changer
tools.audio.speed.description = Acelera o ralentiza un audio entre 0.25x y 4x sin cambiar el tono. | Speeds up or slows down audio between 0.25x and 4x without changing pitch.
tools.audio.speed.field.file = Archivo | File
tools.audio.speed.field.speed = Velocidad (factor) | Speed (factor)
tools.audio.speed.field.speed.placeholder = 1.5 | 1.5
tools.audio.speed.field.speed.hint = Entre 0.25 y 4 (2 = el doble de rápido, 0.5 = la mitad). | Between 0.25 and 4 (2 = twice as fast, 0.5 = half).
tools.audio.speed.field.output = Archivo de salida | Output file
tools.audio.speed.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-velocidad». | Optional. If left empty it is saved next to the original with the “-velocidad” suffix.
tools.audio.speed.progress = Cambiando velocidad del audio | Changing audio speed

## Audio: Conversor de canales

tools.audio.convert_channels.title = Conversor de canales de audio | Audio channel converter
tools.audio.convert_channels.description = Enruta los canales de un audio: extrae el izquierdo o el derecho como mono o intercambia izquierdo y derecho en un estéreo. Para cambiar entre mono y estéreo usa el conversor a mono/estéreo. | Routes audio channels: extracts left or right as mono, or swaps left and right on stereo. To switch between mono and stereo use the mono/stereo converter.
tools.audio.convert_channels.field.file = Archivo | File
tools.audio.convert_channels.field.mode = Modo | Mode
tools.audio.convert_channels.field.mode.hint = Izquierdo y Derecho requieren un archivo estéreo salvo Izquierdo en mono; Intercambiar solo admite estéreo. | Left and Right require a stereo file except Left on mono; Swap only supports stereo.
tools.audio.convert_channels.field.output = Archivo de salida | Output file
tools.audio.convert_channels.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-canales». | Optional. If left empty it is saved next to the original with the “-canales” suffix.
tools.audio.convert_channels.opt.left = Izquierdo como mono | Left as mono
tools.audio.convert_channels.opt.right = Derecho como mono | Right as mono
tools.audio.convert_channels.opt.swap = Intercambiar izquierdo y derecho | Swap left and right
tools.audio.convert_channels.progress = Convirtiendo canales | Converting channels
