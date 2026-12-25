# Claves i18n nuevas de Tools (tanda 4, PDF y documentos)

Las añade el agente principal en `crates/core/locales/es.txt` y `en.txt`.
Formato de cada línea: clave, texto en español, separador ` | ` y texto en inglés.

Notas:
- Todas las claves empiezan por `tools.pdf.` o `tools.doc.`.
- Los mensajes de error de validación son texto directo en español (como en el resto de tandas).
- `pdf.sign` no está registrada (PKCS#7 sin dependencia fiable; spike S4); por eso no tiene claves.
- Los formatos de página (p. ej. "Página 1 de N") usan `tools.pdf.page_numbers.label.page` y `.label.of`.

## Filtros de archivo

tools.pdf.filter.pdf = Documento PDF | PDF document
tools.pdf.filter.docx = Documento Word (.docx) | Word document (.docx)
tools.pdf.filter.txt = Archivo de texto (.txt) | Text file (.txt)
tools.pdf.filter.md = Documento Markdown (.md) | Markdown document (.md)

## Unir PDF

tools.pdf.merge.title = Unir PDF | Merge PDF
tools.pdf.merge.description = Combina varios documentos PDF en uno solo, en el orden indicado. | Combines several PDF documents into one, in the given order.
tools.pdf.merge.field.files = Archivos PDF | PDF files
tools.pdf.merge.field.files.hint = Un archivo por línea, en el orden en que se unirán. | One file per line, in the order they will be merged.
tools.pdf.merge.field.output = PDF de salida | Output PDF
tools.pdf.merge.field.output.hint = Si se deja vacío, se guarda junto al primer archivo como <nombre>-unido.pdf. | If left empty, it is saved next to the first file as <name>-unido.pdf.
tools.pdf.merge.progress = Uniendo PDF… | Merging PDF…
tools.pdf.merge.out.files = Archivos unidos | Files merged
tools.pdf.merge.out.pages = Páginas totales | Total pages
tools.pdf.merge.out.output = Archivo | File

## Dividir PDF

tools.pdf.split.title = Dividir PDF | Split PDF
tools.pdf.split.description = Divide un PDF en varios archivos por rangos de páginas o cada N páginas. | Splits a PDF into several files by page ranges or every N pages.
tools.pdf.split.field.file = Archivo PDF | PDF file
tools.pdf.split.field.ranges = Rangos o páginas | Ranges or pages
tools.pdf.split.field.ranges.placeholder = 1-3,5,7- | 1-3,5,7-
tools.pdf.split.field.ranges.hint = Separa varios archivos con comas; déjalo vacío para usar «cada N páginas». | Separate several files with commas; leave empty to use "every N pages".
tools.pdf.split.field.every = Cada N páginas | Every N pages
tools.pdf.split.field.every.placeholder = 2 | 2
tools.pdf.split.field.every.hint = Crea un archivo cada N páginas; déjalo vacío para usar rangos. | Creates one file every N pages; leave empty to use ranges.
tools.pdf.split.field.output_folder = Carpeta de salida | Output folder
tools.pdf.split.field.output_folder.hint = Si se deja vacía, se crea una carpeta junto al PDF. | If left empty, a folder is created next to the PDF.
tools.pdf.split.progress = Dividiendo PDF… | Splitting PDF…
tools.pdf.split.out.parts = Partes creadas | Parts created
tools.pdf.split.out.folder = Carpeta | Folder

## Comprimir PDF

tools.pdf.compress.title = Comprimir PDF | Compress PDF
tools.pdf.compress.description = Reescribe el PDF eliminando objetos no usados y recomprimiendo sus datos; no garantiza una gran reducción. | Rewrites the PDF by removing unused objects and recompressing its data; a large reduction is not guaranteed.
tools.pdf.compress.field.file = Archivo PDF | PDF file
tools.pdf.compress.field.output = PDF de salida | Output PDF
tools.pdf.compress.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-comprimido.pdf. | If left empty, it is saved next to the original as <name>-comprimido.pdf.
tools.pdf.compress.progress = Comprimiendo PDF… | Compressing PDF…
tools.pdf.compress.out.before = Tamaño original | Original size
tools.pdf.compress.out.after = Tamaño final | Final size
tools.pdf.compress.out.saved = Ahorro | Saved
tools.pdf.compress.out.output = Archivo | File

## Convertir PDF a Word

tools.pdf.pdf_to_word.title = Convertir PDF a Word | Convert PDF to Word
tools.pdf.pdf_to_word.description = Extrae el texto del PDF y lo guarda en un DOCX básico, un párrafo por línea; no conserva la maquetación. | Extracts PDF text into a basic DOCX, one paragraph per line; layout is not preserved.
tools.pdf.pdf_to_word.field.file = Archivo PDF | PDF file
tools.pdf.pdf_to_word.field.pages = Páginas | Pages
tools.pdf.pdf_to_word.field.pages.placeholder = todas | todas
tools.pdf.pdf_to_word.field.pages.hint = Ej. 1-3,5; vacío para todas. | E.g. 1-3,5; empty for all.
tools.pdf.pdf_to_word.field.output = DOCX de salida | Output DOCX
tools.pdf.pdf_to_word.field.output.hint = Si se deja vacío, se guarda junto al PDF como <nombre>.docx. | If left empty, it is saved next to the PDF as <name>.docx.
tools.pdf.pdf_to_word.progress = Extrayendo texto y creando DOCX… | Extracting text and creating DOCX…
tools.pdf.pdf_to_word.out.pages = Páginas | Pages
tools.pdf.pdf_to_word.out.paragraphs = Párrafos | Paragraphs
tools.pdf.pdf_to_word.out.output = Archivo | File

## Convertir Word a PDF

tools.doc.word_to_pdf.title = Convertir Word a PDF | Convert Word to PDF
tools.doc.word_to_pdf.description = Convierte un DOCX a PDF con texto, negrita, cursiva y tamaños básicos; sin imágenes ni maquetación avanzada. | Converts a DOCX to PDF with text, bold, italic and basic sizes; no images or advanced layout.
tools.doc.word_to_pdf.field.file = Documento Word (.docx) | Word document (.docx)
tools.doc.word_to_pdf.field.file.hint = Usa fuentes estándar Helvetica y WinAnsi; los caracteres fuera de Latin-1 se sustituyen por «?». | Uses standard Helvetica and WinAnsi fonts; characters outside Latin-1 are replaced with "?".
tools.doc.word_to_pdf.field.output = PDF de salida | Output PDF
tools.doc.word_to_pdf.field.output.hint = Si se deja vacío, se guarda junto al DOCX como <nombre>.pdf. | If left empty, it is saved next to the DOCX as <name>.pdf.
tools.doc.word_to_pdf.progress = Convirtiendo Word a PDF… | Converting Word to PDF…
tools.doc.word_to_pdf.out.paragraphs = Párrafos | Paragraphs
tools.doc.word_to_pdf.out.pages = Páginas | Pages
tools.doc.word_to_pdf.out.output = Archivo | File

## Convertir PDF a imágenes

tools.pdf.pdf_to_images.title = Convertir PDF a imágenes | Convert PDF to images
tools.pdf.pdf_to_images.description = Rasteriza las páginas del PDF a PNG o JPG usando PDFium, el sidecar propio del proyecto. | Rasterizes PDF pages to PNG or JPG using PDFium, the project's own sidecar.
tools.pdf.pdf_to_images.field.file = Archivo PDF | PDF file
tools.pdf.pdf_to_images.field.format = Formato | Format
tools.pdf.pdf_to_images.field.dpi = Resolución | Resolution
tools.pdf.pdf_to_images.field.quality = Calidad JPG | JPG quality
tools.pdf.pdf_to_images.field.quality.hint = Entre 1 y 100; solo se aplica al formato JPG. | Between 1 and 100; only applies to JPG.
tools.pdf.pdf_to_images.field.pages = Páginas | Pages
tools.pdf.pdf_to_images.field.pages.placeholder = todas | todas
tools.pdf.pdf_to_images.field.pages.hint = Ej. 1-3,5; vacío para todas. | E.g. 1-3,5; empty for all.
tools.pdf.pdf_to_images.field.output_folder = Carpeta de salida | Output folder
tools.pdf.pdf_to_images.field.output_folder.hint = Si se deja vacía, se crea una carpeta junto al PDF como <nombre>-paginas. | If left empty, a folder is created next to the PDF as <name>-paginas.
tools.pdf.pdf_to_images.opt.png = PNG | PNG
tools.pdf.pdf_to_images.opt.jpg = JPG | JPG
tools.pdf.pdf_to_images.opt.72 = 72 ppp (pantalla) | 72 dpi (screen)
tools.pdf.pdf_to_images.opt.150 = 150 ppp (equilibrado) | 150 dpi (balanced)
tools.pdf.pdf_to_images.opt.300 = 300 ppp (alta calidad) | 300 dpi (high quality)
tools.pdf.pdf_to_images.progress = Rasterizando páginas… | Rasterizing pages…
tools.pdf.pdf_to_images.out.pages = Páginas generadas | Pages generated
tools.pdf.pdf_to_images.out.dpi = Resolución | Resolution
tools.pdf.pdf_to_images.out.folder = Carpeta | Folder

## Extraer páginas

tools.pdf.extract_pages.title = Extraer páginas de PDF | Extract PDF pages
tools.pdf.extract_pages.description = Crea un PDF nuevo con las páginas indicadas, en el orden escrito. | Creates a new PDF with the selected pages, in the written order.
tools.pdf.extract_pages.field.file = Archivo PDF | PDF file
tools.pdf.extract_pages.field.pages = Páginas | Pages
tools.pdf.extract_pages.field.pages.placeholder = 1,3,5-7 | 1,3,5-7
tools.pdf.extract_pages.field.pages.hint = Separa páginas o rangos con comas. | Separate pages or ranges with commas.
tools.pdf.extract_pages.field.output = PDF de salida | Output PDF
tools.pdf.extract_pages.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-paginas.pdf. | If left empty, it is saved next to the original as <name>-paginas.pdf.
tools.pdf.extract_pages.progress = Extrayendo páginas… | Extracting pages…
tools.pdf.extract_pages.out.pages = Páginas extraídas | Extracted pages
tools.pdf.extract_pages.out.output = Archivo | File

## Eliminar páginas

tools.pdf.remove_pages.title = Eliminar páginas de PDF | Remove PDF pages
tools.pdf.remove_pages.description = Quita las páginas indicadas y guarda el resto en un PDF nuevo. | Removes the selected pages and saves the rest in a new PDF.
tools.pdf.remove_pages.field.file = Archivo PDF | PDF file
tools.pdf.remove_pages.field.pages = Páginas a eliminar | Pages to remove
tools.pdf.remove_pages.field.pages.placeholder = 1,3,5-7 | 1,3,5-7
tools.pdf.remove_pages.field.pages.hint = Separa páginas o rangos con comas; no se pueden quitar todas. | Separate pages or ranges with commas; not all pages can be removed.
tools.pdf.remove_pages.field.output = PDF de salida | Output PDF
tools.pdf.remove_pages.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-sin-paginas.pdf. | If left empty, it is saved next to the original as <name>-sin-paginas.pdf.
tools.pdf.remove_pages.out.removed = Páginas eliminadas | Pages removed
tools.pdf.remove_pages.out.pages = Páginas restantes | Remaining pages
tools.pdf.remove_pages.out.output = Archivo | File

## Reordenar páginas

tools.pdf.reorder_pages.title = Reordenar páginas de PDF | Reorder PDF pages
tools.pdf.reorder_pages.description = Cambia el orden de las páginas indicando la secuencia completa. | Changes page order by specifying the complete sequence.
tools.pdf.reorder_pages.field.file = Archivo PDF | PDF file
tools.pdf.reorder_pages.field.order = Orden nuevo | New order
tools.pdf.reorder_pages.field.order.placeholder = 3,1,2 | 3,1,2
tools.pdf.reorder_pages.field.order.hint = Escribe todas las páginas una sola vez, separadas por comas. | Write every page once, separated by commas.
tools.pdf.reorder_pages.field.output = PDF de salida | Output PDF
tools.pdf.reorder_pages.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-reordenado.pdf. | If left empty, it is saved next to the original as <name>-reordenado.pdf.
tools.pdf.reorder_pages.out.pages = Páginas | Pages
tools.pdf.reorder_pages.out.output = Archivo | File

## Rotar páginas

tools.pdf.rotate_pages.title = Rotar páginas de PDF | Rotate PDF pages
tools.pdf.rotate_pages.description = Gira las páginas indicadas 90, 180 o 270 grados. | Rotates the selected pages by 90, 180 or 270 degrees.
tools.pdf.rotate_pages.field.file = Archivo PDF | PDF file
tools.pdf.rotate_pages.field.angle = Ángulo | Angle
tools.pdf.rotate_pages.field.pages = Páginas | Pages
tools.pdf.rotate_pages.field.pages.placeholder = todas | todas
tools.pdf.rotate_pages.field.pages.hint = Ej. 1-3,5; vacío para todas. | E.g. 1-3,5; empty for all.
tools.pdf.rotate_pages.field.output = PDF de salida | Output PDF
tools.pdf.rotate_pages.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-rotado.pdf. | If left empty, it is saved next to the original as <name>-rotado.pdf.
tools.pdf.rotate_pages.opt.90 = 90° (horario) | 90° (clockwise)
tools.pdf.rotate_pages.opt.180 = 180° | 180°
tools.pdf.rotate_pages.opt.270 = 270° (antihorario) | 270° (counterclockwise)
tools.pdf.rotate_pages.progress = Rotando páginas… | Rotating pages…
tools.pdf.rotate_pages.out.pages = Páginas rotadas | Rotated pages
tools.pdf.rotate_pages.out.angle = Ángulo | Angle
tools.pdf.rotate_pages.out.output = Archivo | File

## Marca de agua

tools.pdf.watermark.title = Añadir marca de agua | Add watermark
tools.pdf.watermark.description = Superpone un texto semitransparente en diagonal o en una esquina; usa Helvetica con caracteres Latin-1. | Overlays semi-transparent text diagonally or in a corner; uses Helvetica with Latin-1 characters.
tools.pdf.watermark.field.file = Archivo PDF | PDF file
tools.pdf.watermark.field.text = Texto | Text
tools.pdf.watermark.field.text.placeholder = CONFIDENCIAL | CONFIDENCIAL
tools.pdf.watermark.field.position = Posición | Position
tools.pdf.watermark.field.size = Tamaño (pt) | Size (pt)
tools.pdf.watermark.field.size.hint = Entre 8 y 200 puntos. | Between 8 and 200 points.
tools.pdf.watermark.field.opacity = Opacidad (%) | Opacity (%)
tools.pdf.watermark.field.opacity.hint = Entre 0 y 100. | Between 0 and 100.
tools.pdf.watermark.field.color = Color | Color
tools.pdf.watermark.field.color.placeholder = #808080 | #808080
tools.pdf.watermark.field.pages = Páginas | Pages
tools.pdf.watermark.field.pages.placeholder = todas | todas
tools.pdf.watermark.field.pages.hint = Ej. 1-3,5; vacío para todas. | E.g. 1-3,5; empty for all.
tools.pdf.watermark.field.output = PDF de salida | Output PDF
tools.pdf.watermark.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-marca.pdf. | If left empty, it is saved next to the original as <name>-marca.pdf.
tools.pdf.watermark.opt.center = Centro (diagonal) | Center (diagonal)
tools.pdf.watermark.opt.top_left = Superior izquierda | Top left
tools.pdf.watermark.opt.top_right = Superior derecha | Top right
tools.pdf.watermark.opt.bottom_left = Inferior izquierda | Bottom left
tools.pdf.watermark.opt.bottom_right = Inferior derecha | Bottom right
tools.pdf.watermark.progress = Añadiendo marca de agua… | Adding watermark…
tools.pdf.watermark.out.pages = Páginas marcadas | Marked pages
tools.pdf.watermark.out.output = Archivo | File

## Numeración de páginas

tools.pdf.page_numbers.title = Añadir numeración de páginas | Add page numbers
tools.pdf.page_numbers.description = Inserta números de página con formato, posición y tamaño configurables. | Inserts page numbers with configurable format, position and size.
tools.pdf.page_numbers.field.file = Archivo PDF | PDF file
tools.pdf.page_numbers.field.format = Formato | Format
tools.pdf.page_numbers.field.position = Posición | Position
tools.pdf.page_numbers.field.size = Tamaño (pt) | Size (pt)
tools.pdf.page_numbers.field.size.hint = Entre 6 y 72 puntos. | Between 6 and 72 points.
tools.pdf.page_numbers.field.pages = Páginas a numerar | Pages to number
tools.pdf.page_numbers.field.pages.placeholder = todas | todas
tools.pdf.page_numbers.field.pages.hint = Ej. 2- para saltar la portada; vacío para todas. | E.g. 2- to skip the cover; empty for all.
tools.pdf.page_numbers.field.start = Número inicial | Starting number
tools.pdf.page_numbers.field.start.hint = Primer número que mostrará la primera página numerada. | First number shown on the first numbered page.
tools.pdf.page_numbers.field.output = PDF de salida | Output PDF
tools.pdf.page_numbers.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-numerado.pdf. | If left empty, it is saved next to the original as <name>-numerado.pdf.
tools.pdf.page_numbers.opt.number = 1 | 1
tools.pdf.page_numbers.opt.number_total = 1/N | 1/N
tools.pdf.page_numbers.opt.page_of = Página 1 de N | Page 1 of N
tools.pdf.page_numbers.opt.bottom_center = Inferior centro | Bottom center
tools.pdf.page_numbers.opt.bottom_right = Inferior derecha | Bottom right
tools.pdf.page_numbers.opt.bottom_left = Inferior izquierda | Bottom left
tools.pdf.page_numbers.label.page = Página | Page
tools.pdf.page_numbers.label.of = de | of
tools.pdf.page_numbers.progress = Numerando páginas… | Numbering pages…
tools.pdf.page_numbers.out.pages = Páginas numeradas | Numbered pages
tools.pdf.page_numbers.out.output = Archivo | File

## Proteger PDF con contraseña

tools.pdf.protect.title = Proteger PDF con contraseña | Protect PDF with password
tools.pdf.protect.description = Cifra el PDF con contraseña de apertura usando AES-128; el archivo original no se modifica. | Encrypts the PDF with an open password using AES-128; the original file is not modified.
tools.pdf.protect.field.file = Archivo PDF | PDF file
tools.pdf.protect.field.password = Contraseña | Password
tools.pdf.protect.field.password.placeholder = Contraseña para abrir el PDF | Password to open the PDF
tools.pdf.protect.field.password.hint = Se pedirá al abrir el documento; no se guarda en ningún sitio. | Required to open the document; it is not stored anywhere.
tools.pdf.protect.field.owner_password = Contraseña de propietario | Owner password
tools.pdf.protect.field.owner_password.hint = Opcional; si se deja vacía se usa la misma que la de apertura. | Optional; if left empty the open password is used.
tools.pdf.protect.field.output = PDF de salida | Output PDF
tools.pdf.protect.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-protegido.pdf. | If left empty, it is saved next to the original as <name>-protegido.pdf.
tools.pdf.protect.progress = Cifrando PDF… | Encrypting PDF…
tools.pdf.protect.out.encrypted = PDF cifrado con contraseña (AES-128) | PDF encrypted with password (AES-128)
tools.pdf.protect.out.output = Archivo | File

## Extraer texto de PDF

tools.pdf.extract_text.title = Extraer texto de PDF | Extract PDF text
tools.pdf.extract_text.description = Obtiene el texto seleccionable del PDF por páginas; el resultado depende de las fuentes del documento. | Extracts selectable PDF text per page; results depend on the document fonts.
tools.pdf.extract_text.field.file = Archivo PDF | PDF file
tools.pdf.extract_text.field.pages = Páginas | Pages
tools.pdf.extract_text.field.pages.placeholder = todas | todas
tools.pdf.extract_text.field.pages.hint = Ej. 1-3,5; vacío para todas. | E.g. 1-3,5; empty for all.
tools.pdf.extract_text.field.page_breaks = Separar páginas | Separate pages
tools.pdf.extract_text.field.page_breaks.hint = Añade una marca con el número antes de cada página. | Adds a labelled mark before each page.
tools.pdf.extract_text.progress = Extrayendo texto… | Extracting text…
tools.pdf.extract_text.out.page = Página | Page
tools.pdf.extract_text.out.empty = No se encontró texto extraíble en las páginas seleccionadas. | No extractable text was found in the selected pages.

## Editar metadatos PDF

tools.pdf.metadata.title = Editar metadatos PDF | Edit PDF metadata
tools.pdf.metadata.description = Muestra y actualiza título, autor, asunto, palabras clave y creador del PDF. | Shows and updates the PDF title, author, subject, keywords and creator.
tools.pdf.metadata.field.file = Archivo PDF | PDF file
tools.pdf.metadata.field.title = Título | Title
tools.pdf.metadata.field.title.placeholder = Nuevo título | New title
tools.pdf.metadata.field.title.hint = Déjalo vacío para conservar el valor actual. | Leave empty to keep the current value.
tools.pdf.metadata.field.author = Autor | Author
tools.pdf.metadata.field.author.placeholder = Nuevo autor | New author
tools.pdf.metadata.field.author.hint = Déjalo vacío para conservar el valor actual. | Leave empty to keep the current value.
tools.pdf.metadata.field.subject = Asunto | Subject
tools.pdf.metadata.field.subject.placeholder = Nuevo asunto | New subject
tools.pdf.metadata.field.keywords = Palabras clave | Keywords
tools.pdf.metadata.field.keywords.placeholder = palabra1, palabra2 | palabra1, palabra2
tools.pdf.metadata.field.creator = Creador | Creator
tools.pdf.metadata.field.creator.placeholder = Aplicación creadora | Authoring application
tools.pdf.metadata.field.output = PDF de salida | Output PDF
tools.pdf.metadata.field.output.hint = Si se deja vacío, se guarda junto al original como <nombre>-metadatos.pdf. | If left empty, it is saved next to the original as <name>-metadatos.pdf.
tools.pdf.metadata.out.updated = Campos actualizados | Fields updated
tools.pdf.metadata.out.title = Título | Title
tools.pdf.metadata.out.author = Autor | Author
tools.pdf.metadata.out.subject = Asunto | Subject
tools.pdf.metadata.out.keywords = Palabras clave | Keywords
tools.pdf.metadata.out.creator = Creador | Creator
tools.pdf.metadata.out.empty = (vacío) | (empty)
tools.pdf.metadata.out.output = Archivo | File

## Convertir DOCX a TXT

tools.doc.docx_to_txt.title = Convertir DOCX a TXT | Convert DOCX to TXT
tools.doc.docx_to_txt.description = Extrae párrafos y tablas básicas de un DOCX a texto plano UTF-8. | Extracts paragraphs and basic tables from a DOCX into UTF-8 plain text.
tools.doc.docx_to_txt.field.file = Documento Word (.docx) | Word document (.docx)
tools.doc.docx_to_txt.field.output = TXT de salida | Output TXT
tools.doc.docx_to_txt.field.output.hint = Si se deja vacío, se guarda junto al DOCX como <nombre>.txt. | If left empty, it is saved next to the DOCX as <name>.txt.
tools.doc.docx_to_txt.progress = Extrayendo texto del DOCX… | Extracting DOCX text…
tools.doc.docx_to_txt.out.paragraphs = Párrafos | Paragraphs
tools.doc.docx_to_txt.out.output = Archivo | File

## Convertir TXT a PDF

tools.doc.txt_to_pdf.title = Convertir TXT a PDF | Convert TXT to PDF
tools.doc.txt_to_pdf.description = Convierte texto plano UTF-8 o Latin-1 en un PDF A4 con fuente Helvetica y ajuste de líneas. | Converts UTF-8 or Latin-1 plain text into an A4 PDF with Helvetica and line wrapping.
tools.doc.txt_to_pdf.field.file = Archivo de texto (.txt) | Text file (.txt)
tools.doc.txt_to_pdf.field.file.hint = Se detecta UTF-8 automáticamente; si no es válido se interpreta como Latin-1. | UTF-8 is detected automatically; otherwise it is read as Latin-1.
tools.doc.txt_to_pdf.field.output = PDF de salida | Output PDF
tools.doc.txt_to_pdf.field.output.hint = Si se deja vacío, se guarda junto al TXT como <nombre>.pdf. | If left empty, it is saved next to the TXT as <name>.pdf.
tools.doc.txt_to_pdf.progress = Convirtiendo texto a PDF… | Converting text to PDF…
tools.doc.txt_to_pdf.out.pages = Páginas | Pages
tools.doc.txt_to_pdf.out.output = Archivo | File

## Convertir Markdown a PDF

tools.doc.markdown_to_pdf.title = Convertir Markdown a PDF | Convert Markdown to PDF
tools.doc.markdown_to_pdf.description = Genera un PDF con el subconjunto básico de Markdown: títulos, énfasis, listas, citas, código y párrafos. | Generates a PDF from a basic Markdown subset: headings, emphasis, lists, quotes, code and paragraphs.
tools.doc.markdown_to_pdf.field.file = Documento Markdown (.md) | Markdown document (.md)
tools.doc.markdown_to_pdf.field.file.hint = Soporta títulos # a ###, **negrita**, *cursiva*, `código`, listas - y 1., citas > y bloques ```. | Supports # to ### headings, **bold**, *italic*, `code`, - and 1. lists, > quotes and ``` blocks.
tools.doc.markdown_to_pdf.field.output = PDF de salida | Output PDF
tools.doc.markdown_to_pdf.field.output.hint = Si se deja vacío, se guarda junto al Markdown como <nombre>.pdf. | If left empty, it is saved next to the Markdown as <name>.pdf.
tools.doc.markdown_to_pdf.progress = Convirtiendo Markdown a PDF… | Converting Markdown to PDF…
tools.doc.markdown_to_pdf.out.pages = Páginas | Pages
tools.doc.markdown_to_pdf.out.output = Archivo | File
