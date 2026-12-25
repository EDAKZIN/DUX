# Claves i18n nuevas de Tools (tanda 2, imágenes)

Las añade el agente principal en `crates/core/locales/es.txt` y `en.txt`.
Formato de cada línea: clave, luego el texto en español, un separador `|` y el texto en inglés.

Notas:
- Todas las claves empiezan por `tools.image.` y no existían en `crates/core/locales`.
- Los mensajes de error de validación son texto directo en español en el código (igual que en la tanda 1).
- `image.heic_to_jpg` no se registra (no hay decodificador HEIC en Rust puro) y AVIF no se ofrece en los formatos de conversión; por eso no hay claves para ellos.
- Los valores de `Choice` usan el valor interno como sufijo de la clave (`opt.<valor>`).

## Filtros de archivo

tools.image.filter.images = Imágenes | Images
tools.image.filter.png = Imagen PNG | PNG image
tools.image.filter.svg = Archivos SVG | SVG files
tools.image.filter.pdf = Documentos PDF | PDF documents
tools.image.filter.ico = Iconos ICO | ICO icons

## Convertir

tools.image.convert.title = Convertidor de imágenes | Image converter
tools.image.convert.description = Convierte imágenes entre PNG, JPG, WebP, BMP, TIFF y GIF. En GIF animados solo se convierte el primer fotograma. | Converts images between PNG, JPG, WebP, BMP, TIFF and GIF. For animated GIFs only the first frame is converted.
tools.image.convert.field.file = Archivo | File
tools.image.convert.field.format = Formato de destino | Target format
tools.image.convert.field.quality = Calidad | Quality
tools.image.convert.field.quality.hint = Entre 1 y 100 para JPG y WebP; en los demás formatos se ignora. | Between 1 and 100 for JPG and WebP; ignored for other formats.
tools.image.convert.field.output = Archivo de salida | Output file
tools.image.convert.field.output.hint = Opcional. Si se deja vacío se guarda junto al original; si el nombre coincide con la entrada se añade «-convertido». | Optional. If left empty it is saved next to the original; if the name matches the input, “-convertido” is appended.
tools.image.convert.opt.png = PNG (.png) | PNG (.png)
tools.image.convert.opt.jpg = JPG (.jpg) | JPG (.jpg)
tools.image.convert.opt.webp = WebP (.webp) | WebP (.webp)
tools.image.convert.opt.bmp = BMP (.bmp) | BMP (.bmp)
tools.image.convert.opt.tiff = TIFF (.tiff) | TIFF (.tiff)
tools.image.convert.opt.gif = GIF (.gif) | GIF (.gif)

## Comprimir

tools.image.compress.title = Compresor de imágenes | Image compressor
tools.image.compress.description = Reduce el tamaño de una imagen: JPG y WebP con pérdida según la calidad, PNG sin pérdida con optimización y el resto re-codificando. Muestra el tamaño antes y después. En GIF animados solo se conserva el primer fotograma. | Reduces the size of an image: JPG and WebP lossy by quality, PNG lossless with optimization and the rest by re-encoding. Shows the size before and after. Animated GIFs keep only the first frame.
tools.image.compress.field.file = Archivo | File
tools.image.compress.field.quality = Calidad o nivel | Quality or level
tools.image.compress.field.quality.hint = JPG y WebP: calidad de 1 a 100 (80 por defecto). PNG: nivel de optimización sin pérdida de 0 a 6 (2 por defecto). En BMP, TIFF y GIF se ignora. | JPG and WebP: quality from 1 to 100 (80 by default). PNG: lossless optimization level from 0 to 6 (2 by default). Ignored for BMP, TIFF and GIF.
tools.image.compress.field.output = Archivo de salida | Output file
tools.image.compress.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-comprimido». | Optional. If left empty it is saved next to the original with the “-comprimido” suffix.
tools.image.compress.out.before = Tamaño original | Original size
tools.image.compress.out.after = Tamaño final | Final size
tools.image.compress.out.saved = Ahorro | Saved

## Redimensionar

tools.image.resize.title = Redimensionador de imágenes | Image resizer
tools.image.resize.description = Cambia el ancho y/o el alto de una imagen; si falta una dimensión se calcula manteniendo la proporción. | Changes the width and/or height of an image; if one dimension is missing it is computed preserving the aspect ratio.
tools.image.resize.field.file = Archivo | File
tools.image.resize.field.width = Ancho (px) | Width (px)
tools.image.resize.field.width.placeholder = 800 | 800
tools.image.resize.field.width.hint = Opcional. Si se deja vacío se calcula a partir del alto. | Optional. If left empty it is computed from the height.
tools.image.resize.field.height = Alto (px) | Height (px)
tools.image.resize.field.height.placeholder = 600 | 600
tools.image.resize.field.height.hint = Opcional. Si se deja vacío se calcula a partir del ancho. | Optional. If left empty it is computed from the width.
tools.image.resize.field.filter = Filtro de escala | Scaling filter
tools.image.resize.field.output = Archivo de salida | Output file
tools.image.resize.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-redimensionado». | Optional. If left empty it is saved next to the original with the “-redimensionado” suffix.
tools.image.resize.opt.lanczos3 = Lanczos3 (alta calidad) | Lanczos3 (high quality)
tools.image.resize.opt.catmullrom = CatmullRom | CatmullRom
tools.image.resize.opt.triangle = Triangle (bilineal) | Triangle (bilinear)
tools.image.resize.opt.gaussian = Gaussiano | Gaussian
tools.image.resize.opt.nearest = Vecino más cercano | Nearest neighbor

## Recortar

tools.image.crop.title = Recortador de imágenes | Image cropper
tools.image.crop.description = Recorta una región rectangular de la imagen indicando la esquina superior izquierda y el tamaño en píxeles. | Crops a rectangular region of the image given the top-left corner and size in pixels.
tools.image.crop.field.file = Archivo | File
tools.image.crop.field.x = X | X
tools.image.crop.field.x.placeholder = 0 | 0
tools.image.crop.field.x.hint = Coordenada horizontal de la esquina superior izquierda, desde 0. | Horizontal coordinate of the top-left corner, starting at 0.
tools.image.crop.field.y = Y | Y
tools.image.crop.field.y.placeholder = 0 | 0
tools.image.crop.field.y.hint = Coordenada vertical de la esquina superior izquierda, desde 0. | Vertical coordinate of the top-left corner, starting at 0.
tools.image.crop.field.width = Ancho (px) | Width (px)
tools.image.crop.field.width.placeholder = 100 | 100
tools.image.crop.field.height = Alto (px) | Height (px)
tools.image.crop.field.height.placeholder = 100 | 100
tools.image.crop.field.output = Archivo de salida | Output file
tools.image.crop.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-recortado». | Optional. If left empty it is saved next to the original with the “-recortado” suffix.

## Conversión por lotes

tools.image.batch_convert.title = Conversor de imágenes por lotes | Batch image converter
tools.image.batch_convert.description = Convierte varias imágenes a otro formato. Acepta una lista de archivos (uno por línea) o una carpeta, muestra el progreso y se puede cancelar. En GIF animados solo se convierte el primer fotograma. | Converts several images to another format. Accepts a list of files (one per line) or a folder, reports progress and can be cancelled. For animated GIFs only the first frame is converted.
tools.image.batch_convert.field.files = Archivos | Files
tools.image.batch_convert.field.files.hint = Un archivo por línea. No lo combines con una carpeta. | One file per line. Do not combine it with a folder.
tools.image.batch_convert.field.folder = Carpeta | Folder
tools.image.batch_convert.field.folder.hint = Convierte todas las imágenes compatibles de la carpeta, sin recorrer subcarpetas. | Converts every supported image in the folder, without recursing into subfolders.
tools.image.batch_convert.field.format = Formato de destino | Target format
tools.image.batch_convert.field.quality = Calidad | Quality
tools.image.batch_convert.field.quality.hint = Entre 1 y 100 para JPG y WebP; en los demás formatos se ignora. | Between 1 and 100 for JPG and WebP; ignored for other formats.
tools.image.batch_convert.field.output_folder = Carpeta de salida | Output folder
tools.image.batch_convert.field.output_folder.hint = Opcional. Si se deja vacía se usa la subcarpeta «convertidos» junto a cada imagen de origen. | Optional. If left empty, the “convertidos” subfolder next to each source image is used.
tools.image.batch_convert.opt.png = PNG (.png) | PNG (.png)
tools.image.batch_convert.opt.jpg = JPG (.jpg) | JPG (.jpg)
tools.image.batch_convert.opt.webp = WebP (.webp) | WebP (.webp)
tools.image.batch_convert.opt.bmp = BMP (.bmp) | BMP (.bmp)
tools.image.batch_convert.opt.tiff = TIFF (.tiff) | TIFF (.tiff)
tools.image.batch_convert.opt.gif = GIF (.gif) | GIF (.gif)
tools.image.batch_convert.progress = Convirtiendo imágenes… | Converting images…
tools.image.batch_convert.out.converted = Convertidas | Converted
tools.image.batch_convert.out.failed = Con error | Failed
tools.image.batch_convert.out.errors = Errores | Errors

## Eliminar fondo

tools.image.remove_background.title = Eliminador de fondo | Background remover
tools.image.remove_background.description = Hace transparente el fondo de una imagen por color: detecta el color dominante de los bordes o usa el color HEX indicado. Es una aproximación por color, no una segmentación por IA. | Makes the background of an image transparent by color: detects the dominant color of the borders or uses the given HEX color. This is a color-based approximation, not AI segmentation.
tools.image.remove_background.field.file = Archivo | File
tools.image.remove_background.field.color = Color de fondo (HEX) | Background color (HEX)
tools.image.remove_background.field.color.placeholder = #FFFFFF | #FFFFFF
tools.image.remove_background.field.color.hint = Opcional. Si se deja vacío se detecta a partir de las esquinas y el borde de la imagen. | Optional. If left empty it is detected from the corners and border of the image.
tools.image.remove_background.field.tolerance = Tolerancia | Tolerance
tools.image.remove_background.field.tolerance.hint = De 0 a 100. Cuanto mayor, más tonos cercanos al fondo se hacen transparentes. | From 0 to 100. Higher values make more shades close to the background transparent.
tools.image.remove_background.field.feather = Suavizar bordes | Feather edges
tools.image.remove_background.field.feather.hint = Aplica una transición gradual de transparencia dentro del margen de tolerancia. | Applies a gradual transparency transition within the tolerance range.
tools.image.remove_background.field.output = Archivo de salida | Output file
tools.image.remove_background.field.output.hint = Opcional, siempre PNG. Si se deja vacío se guarda junto al original con el sufijo «-sin-fondo». | Optional, always PNG. If left empty it is saved next to the original with the “-sin-fondo” suffix.
tools.image.remove_background.out.background = Color de fondo | Background color

## SVG a PNG

tools.image.svg_to_png.title = Conversor SVG a PNG | SVG to PNG converter
tools.image.svg_to_png.description = Convierte un archivo SVG a PNG con renderizado vectorial (resvg). | Converts an SVG file to PNG with vector rendering (resvg).
tools.image.svg_to_png.field.file = Archivo SVG | SVG file
tools.image.svg_to_png.field.width = Ancho (px) | Width (px)
tools.image.svg_to_png.field.width.placeholder = 512 | 512
tools.image.svg_to_png.field.width.hint = Opcional. Si solo indicas un lado se mantiene la proporción del SVG. | Optional. If only one side is given, the SVG aspect ratio is preserved.
tools.image.svg_to_png.field.height = Alto (px) | Height (px)
tools.image.svg_to_png.field.height.placeholder = 512 | 512
tools.image.svg_to_png.field.height.hint = Opcional. Si indicas ancho y alto se usa ese tamaño exacto. | Optional. If both width and height are given, that exact size is used.
tools.image.svg_to_png.field.background = Fondo (HEX) | Background (HEX)
tools.image.svg_to_png.field.background.placeholder = #FFFFFF o transparente | #FFFFFF or transparent
tools.image.svg_to_png.field.background.hint = Opcional. Vacío o «transparente» deja el fondo transparente. | Optional. Empty or “transparente” leaves the background transparent.
tools.image.svg_to_png.field.output = Archivo de salida | Output file
tools.image.svg_to_png.field.output.hint = Opcional. Si se deja vacío se guarda junto al SVG con extensión .png. | Optional. If left empty it is saved next to the SVG with a .png extension.

## PNG a ICO

tools.image.png_to_ico.title = Conversor PNG a ICO | PNG to ICO converter
tools.image.png_to_ico.description = Convierte una imagen a un icono ICO con los tamaños indicados; el origen se recorta a un cuadrado centrado. | Converts an image to an ICO icon with the given sizes; the source is center-cropped to a square.
tools.image.png_to_ico.field.file = Archivo | File
tools.image.png_to_ico.field.sizes = Tamaños (px) | Sizes (px)
tools.image.png_to_ico.field.sizes.hint = Tamaños separados por comas, entre 1 y 256 (ICO admite como máximo 256×256). Por defecto: 16,32,48,64,128,256. | Comma-separated sizes from 1 to 256 (ICO supports up to 256×256). Default: 16,32,48,64,128,256.
tools.image.png_to_ico.field.output = Archivo de salida | Output file
tools.image.png_to_ico.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con extensión .ico. | Optional. If left empty it is saved next to the original with a .ico extension.

## Imágenes a PDF

tools.image.to_pdf.title = Conversor de imágenes a PDF | Images to PDF converter
tools.image.to_pdf.description = Crea un PDF con una imagen por página; cada página mide lo que la imagen en puntos (1 px = 1 pt). Los JPEG se incrustan tal cual y el resto se comprime sin pérdida. | Creates a PDF with one image per page; each page is sized to the image in points (1 px = 1 pt). JPEGs are embedded as-is and the rest are compressed losslessly.
tools.image.to_pdf.field.files = Imágenes | Images
tools.image.to_pdf.field.files.hint = Un archivo por línea. También puedes indicar una carpeta. | One file per line. You can also specify a folder.
tools.image.to_pdf.field.folder = Carpeta | Folder
tools.image.to_pdf.field.folder.hint = Incluye todas las imágenes compatibles de la carpeta en orden alfabético, sin subcarpetas. | Includes every supported image in the folder in alphabetical order, without subfolders.
tools.image.to_pdf.field.output = Archivo PDF de salida | Output PDF file
tools.image.to_pdf.field.output.hint = Opcional. Si se deja vacío se guarda junto a la primera imagen; si hay varias se añade «-imagenes» al nombre. | Optional. If left empty it is saved next to the first image; with several images “-imagenes” is appended to the name.
tools.image.to_pdf.progress = Creando PDF… | Creating PDF…
tools.image.to_pdf.out.pages = Páginas | Pages
tools.image.to_pdf.out.output = Archivo de salida | Output file

## Extraer imágenes de PDF

tools.image.pdf_extract.title = Extractor de imágenes de PDF | PDF image extractor
tools.image.pdf_extract.description = Extrae las imágenes embebidas en un PDF: los JPEG se guardan tal cual y los flujos FlateDecode se convierten a PNG. Los formatos no admitidos (JPEG 2000, CCITT, JBIG2, etc.) se omiten y se cuentan. No se procesan imágenes en línea dentro del contenido de la página. | Extracts embedded images from a PDF: JPEGs are saved as-is and FlateDecode streams are converted to PNG. Unsupported formats (JPEG 2000, CCITT, JBIG2, etc.) are skipped and counted. Inline images inside page content are not processed.
tools.image.pdf_extract.field.file = Archivo PDF | PDF file
tools.image.pdf_extract.field.output_folder = Carpeta de salida | Output folder
tools.image.pdf_extract.field.output_folder.hint = Opcional. Si se deja vacía se guarda junto al PDF. | Optional. If left empty it is saved next to the PDF.
tools.image.pdf_extract.progress = Extrayendo imágenes… | Extracting images…
tools.image.pdf_extract.out.extracted = Imágenes extraídas | Images extracted
tools.image.pdf_extract.out.omitted = Imágenes omitidas | Images omitted
tools.image.pdf_extract.out.folder = Carpeta de salida | Output folder

## Selector de color desde imagen

tools.image.pick_color.title = Selector de color desde imagen | Image color picker
tools.image.pick_color.description = Muestra el color HEX y RGB del píxel indicado de una imagen. | Shows the HEX and RGB color of the given pixel in an image.
tools.image.pick_color.field.file = Archivo | File
tools.image.pick_color.field.x = X (px) | X (px)
tools.image.pick_color.field.x.placeholder = 0 | 0
tools.image.pick_color.field.x.hint = Coordenada horizontal en píxeles, desde 0. | Horizontal coordinate in pixels, starting at 0.
tools.image.pick_color.field.y = Y (px) | Y (px)
tools.image.pick_color.field.y.placeholder = 0 | 0
tools.image.pick_color.field.y.hint = Coordenada vertical en píxeles, desde 0. | Vertical coordinate in pixels, starting at 0.
tools.image.pick_color.out.hex = HEX | HEX
tools.image.pick_color.out.rgb = RGB | RGB

## Extractor de paletas

tools.image.palette.title = Extractor de paletas de colores | Color palette extractor
tools.image.palette.description = Extrae los colores dominantes de una imagen con cuantización median-cut y muestra cada color HEX con su proporción, ordenado por frecuencia. | Extracts the dominant colors of an image with median-cut quantization and shows each HEX color with its share, sorted by frequency.
tools.image.palette.field.file = Archivo | File
tools.image.palette.field.colors = Número de colores | Number of colors
tools.image.palette.field.colors.hint = Entre 2 y 32 colores. | Between 2 and 32 colors.

## Visor EXIF

tools.image.exif_view.title = Visor de metadatos EXIF | EXIF metadata viewer
tools.image.exif_view.description = Muestra el formato, las dimensiones y las etiquetas EXIF de una imagen. | Shows an image's format, dimensions and EXIF tags.
tools.image.exif_view.field.file = Archivo | File
tools.image.exif_view.out.format = Formato | Format
tools.image.exif_view.out.dimensions = Dimensiones | Dimensions
tools.image.exif_view.out.exif = Metadatos EXIF | EXIF metadata
tools.image.exif_view.out.no_exif = Sin metadatos EXIF | No EXIF metadata

## Eliminador de metadatos

tools.image.strip_metadata.title = Eliminador de metadatos de imágenes | Image metadata remover
tools.image.strip_metadata.description = Quita EXIF, ICC y XMP de la imagen. En JPEG, PNG y WebP se eliminan los fragmentos sin recomprimir la imagen; en el resto (y al cambiar de formato) se re-codifica. En GIF animados solo se conserva el primer fotograma. | Removes EXIF, ICC and XMP from the image. In JPEG, PNG and WebP the chunks are dropped without recompressing the image; for other formats (and when changing format) it is re-encoded. Animated GIFs keep only the first frame.
tools.image.strip_metadata.field.file = Archivo | File
tools.image.strip_metadata.field.output = Archivo de salida | Output file
tools.image.strip_metadata.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-sin-metadatos». Si indicas otra extensión se convierte a ese formato. | Optional. If left empty it is saved next to the original with the “-sin-metadatos” suffix. If you specify another extension it is converted to that format.

## Rotar

tools.image.rotate.title = Rotador de imágenes | Image rotator
tools.image.rotate.description = Gira una imagen 90°, 180° o 270° en el sentido de las agujas del reloj. | Rotates an image 90°, 180° or 270° clockwise.
tools.image.rotate.field.file = Archivo | File
tools.image.rotate.field.angle = Ángulo | Angle
tools.image.rotate.field.output = Archivo de salida | Output file
tools.image.rotate.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-rotado». | Optional. If left empty it is saved next to the original with the “-rotado” suffix.
tools.image.rotate.opt.90 = 90° (horario) | 90° (clockwise)
tools.image.rotate.opt.180 = 180° | 180°
tools.image.rotate.opt.270 = 270° (horario) | 270° (clockwise)

## Voltear

tools.image.flip.title = Volteador de imágenes | Image flipper
tools.image.flip.description = Voltea una imagen en horizontal, en vertical o en ambos ejes. | Flips an image horizontally, vertically or on both axes.
tools.image.flip.field.file = Archivo | File
tools.image.flip.field.direction = Dirección | Direction
tools.image.flip.field.output = Archivo de salida | Output file
tools.image.flip.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-volteado». | Optional. If left empty it is saved next to the original with the “-volteado” suffix.
tools.image.flip.opt.horizontal = Horizontal | Horizontal
tools.image.flip.opt.vertical = Vertical | Vertical
tools.image.flip.opt.both = Ambos ejes | Both axes

## Marca de agua

tools.image.watermark.title = Añadir marcas de agua | Add watermark
tools.image.watermark.description = Dibuja un texto semitransparente sobre la imagen con una fuente del sistema (Segoe UI o Arial). Usa un color HEX, opacidad y una de las nueve posiciones. | Draws semi-transparent text over the image using a system font (Segoe UI or Arial). Uses a HEX color, opacity and one of nine positions.
tools.image.watermark.field.file = Archivo | File
tools.image.watermark.field.text = Texto | Text
tools.image.watermark.field.text.placeholder = © DUX | © DUX
tools.image.watermark.field.position = Posición | Position
tools.image.watermark.field.size = Tamaño (px) | Size (px)
tools.image.watermark.field.size.hint = Opcional. Si se deja vacío se calcula según el tamaño de la imagen. | Optional. If left empty it is computed from the image size.
tools.image.watermark.field.opacity = Opacidad (%) | Opacity (%)
tools.image.watermark.field.opacity.hint = De 0 a 100. | From 0 to 100.
tools.image.watermark.field.color = Color (HEX) | Color (HEX)
tools.image.watermark.field.color.placeholder = #FFFFFF | #FFFFFF
tools.image.watermark.field.color.hint = Opcional. Por defecto blanco. | Optional. White by default.
tools.image.watermark.field.output = Archivo de salida | Output file
tools.image.watermark.field.output.hint = Opcional. Si se deja vacío se guarda junto al original con el sufijo «-marca». | Optional. If left empty it is saved next to the original with the “-marca” suffix.
tools.image.watermark.opt.top_left = Arriba a la izquierda | Top left
tools.image.watermark.opt.top_center = Arriba al centro | Top center
tools.image.watermark.opt.top_right = Arriba a la derecha | Top right
tools.image.watermark.opt.middle_left = Centro izquierda | Middle left
tools.image.watermark.opt.center = Centro | Center
tools.image.watermark.opt.middle_right = Centro derecha | Middle right
tools.image.watermark.opt.bottom_left = Abajo a la izquierda | Bottom left
tools.image.watermark.opt.bottom_center = Abajo al centro | Bottom center
tools.image.watermark.opt.bottom_right = Abajo a la derecha | Bottom right

## Favicon

tools.image.favicon.title = Generador de favicon | Favicon generator
tools.image.favicon.description = Genera favicon.ico (16, 32 y 48 px) y los PNG favicon-16x16.png, favicon-32x32.png y favicon-48x48.png a partir de un recorte cuadrado centrado. | Generates favicon.ico (16, 32 and 48 px) and the PNGs favicon-16x16.png, favicon-32x32.png and favicon-48x48.png from a centered square crop.
tools.image.favicon.field.file = Imagen de origen | Source image
tools.image.favicon.field.output_folder = Carpeta de salida | Output folder
tools.image.favicon.field.output_folder.hint = Opcional. Si se deja vacía se guardan junto a la imagen de origen. | Optional. If left empty they are saved next to the source image.

## Iconos de aplicación

tools.image.app_icons.title = Generador de iconos de aplicación | App icon generator
tools.image.app_icons.description = Genera iconos PNG de 16, 24, 32, 48, 64, 128 y 256 px y app.ico con todos los tamaños a partir de un recorte cuadrado centrado. | Generates 16, 24, 32, 48, 64, 128 and 256 px PNG icons and app.ico with all sizes from a centered square crop.
tools.image.app_icons.field.file = Imagen de origen | Source image
tools.image.app_icons.field.output_folder = Carpeta de salida | Output folder
tools.image.app_icons.field.output_folder.hint = Opcional. Si se deja vacía se guardan junto a la imagen de origen. | Optional. If left empty they are saved next to the source image.

## ASCII

tools.image.to_ascii.title = Conversor de imágenes a ASCII | Image to ASCII converter
tools.image.to_ascii.description = Convierte una imagen en arte ASCII ajustando la proporción de los caracteres (2:1) y permite invertir la luminancia o colorear con ANSI. | Converts an image to ASCII art compensating character aspect ratio (2:1), with optional inverted luminance or ANSI colors.
tools.image.to_ascii.field.file = Archivo | File
tools.image.to_ascii.field.width = Ancho en columnas | Width in columns
tools.image.to_ascii.field.width.hint = Entre 20 y 300 caracteres. | Between 20 and 300 characters.
tools.image.to_ascii.field.charset = Caracteres | Characters
tools.image.to_ascii.field.invert = Invertir | Invert
tools.image.to_ascii.field.invert.hint = Los píxeles oscuros se dibujan con caracteres claros y viceversa. | Dark pixels are drawn with light characters and vice versa.
tools.image.to_ascii.field.color = Color ANSI | ANSI color
tools.image.to_ascii.field.color.hint = Añade códigos de escape ANSI de 24 bits; se ven en terminales compatibles. | Adds 24-bit ANSI escape codes; visible in compatible terminals.
tools.image.to_ascii.opt.detailed = Detallado (10 niveles) | Detailed (10 levels)
tools.image.to_ascii.opt.compact = Compacto (5 niveles) | Compact (5 levels)
