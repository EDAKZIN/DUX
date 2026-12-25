# Claves i18n nuevas de Tools (tanda 1)

Las añade el agente principal en `crates/core/locales/es.txt` y `en.txt`.
Formato: `clave = Texto en español | English text`.

Notas:
- Todas las claves de esta tanda empiezan por `tools.` y no existían en `crates/core/locales`.
- Los errores de validación de las herramientas son mensajes directos en español en esta fase (igual que
  `ToolInput::number` en `dux-contracts`), por eso no tienen claves `.error.*`.
- Los símbolos de unidad (°C, km/h, MB…) y los nombres propios (Lorem Ipsum, nombres aleatorios) no se traducen.

## Categorías

tools.category.text = Texto | Text
tools.category.dev = Desarrollo | Developer
tools.category.calc = Cálculo | Calculation
tools.category.files = Archivos | Files
tools.category.image = Imagen | Image
tools.category.audio = Audio | Audio
tools.category.video = Vídeo | Video
tools.category.pdf = PDF | PDF
tools.category.network = Red | Network
tools.category.misc = Otros | Other

## Texto

tools.text.word_count.title = Contador de palabras | Word counter
tools.text.word_count.description = Cuenta las palabras de un texto separadas por espacios o saltos de línea. | Counts the words in a text separated by spaces or line breaks.
tools.text.word_count.field.text = Texto | Text
tools.text.word_count.field.text.placeholder = Escribe o pega un texto aquí… | Type or paste a text here…
tools.text.word_count.field.text.hint = Se cuentan las palabras separadas por espacios, tabuladores o saltos de línea. | Words separated by spaces, tabs or line breaks are counted.
tools.text.word_count.out.words = Palabras | Words

tools.text.char_count.title = Contador de caracteres | Character counter
tools.text.char_count.description = Cuenta los caracteres de un texto con y sin espacios ni saltos de línea. | Counts the characters in a text with and without spaces or line breaks.
tools.text.char_count.field.text = Texto | Text
tools.text.char_count.field.text.placeholder = Escribe o pega un texto aquí… | Type or paste a text here…
tools.text.char_count.out.with_spaces = Con espacios | With spaces
tools.text.char_count.out.without_spaces = Sin espacios | Without spaces

tools.text.line_count.title = Contador de líneas | Line counter
tools.text.line_count.description = Cuenta las líneas de un texto. | Counts the lines in a text.
tools.text.line_count.field.text = Texto | Text
tools.text.line_count.field.text.placeholder = Escribe o pega un texto aquí… | Type or paste a text here…
tools.text.line_count.out.lines = Líneas | Lines

tools.text.paragraph_count.title = Contador de párrafos | Paragraph counter
tools.text.paragraph_count.description = Cuenta los párrafos separados por líneas en blanco. | Counts paragraphs separated by blank lines.
tools.text.paragraph_count.field.text = Texto | Text
tools.text.paragraph_count.field.text.placeholder = Escribe o pega un texto aquí… | Type or paste a text here…
tools.text.paragraph_count.out.paragraphs = Párrafos | Paragraphs

tools.text.uppercase.title = Conversor a mayúsculas | Uppercase converter
tools.text.uppercase.description = Convierte todo el texto a mayúsculas. | Converts all text to uppercase.
tools.text.uppercase.field.text = Texto | Text
tools.text.uppercase.field.text.placeholder = Escribe o pega un texto aquí… | Type or paste a text here…

tools.text.lowercase.title = Conversor a minúsculas | Lowercase converter
tools.text.lowercase.description = Convierte todo el texto a minúsculas. | Converts all text to lowercase.
tools.text.lowercase.field.text = Texto | Text
tools.text.lowercase.field.text.placeholder = Escribe o pega un texto aquí… | Type or paste a text here…

tools.text.find_replace.title = Buscar y reemplazar | Find and replace
tools.text.find_replace.description = Busca un texto y lo sustituye por otro; indica cuántos reemplazos hizo. | Finds a text and replaces it with another one; reports how many replacements were made.
tools.text.find_replace.field.text = Texto | Text
tools.text.find_replace.field.text.placeholder = Escribe o pega el texto original… | Type or paste the original text…
tools.text.find_replace.field.find = Buscar | Find
tools.text.find_replace.field.find.placeholder = Texto a buscar | Text to find
tools.text.find_replace.field.replace = Reemplazar por | Replace with
tools.text.find_replace.field.replace.placeholder = Déjalo vacío para borrar lo encontrado | Leave empty to delete matches
tools.text.find_replace.field.case_sensitive = Distinguir mayúsculas y minúsculas | Match case
tools.text.find_replace.field.whole_word = Solo palabras completas | Whole words only
tools.text.find_replace.field.whole_word.hint = No reemplaza coincidencias dentro de palabras más largas (por ejemplo, «gato» en «gatos»). | Does not replace matches inside longer words (for example, “cat” in “cats”).
tools.text.find_replace.out.replacements = Reemplazos | Replacements

tools.text.diff.title = Comparador de textos | Text diff
tools.text.diff.description = Compara dos textos por líneas y muestra las diferencias con los prefijos -, + e =. | Compares two texts line by line and shows differences prefixed with -, + and =.
tools.text.diff.field.left = Texto original | Original text
tools.text.diff.field.left.placeholder = Primer texto | First text
tools.text.diff.field.right = Texto modificado | Modified text
tools.text.diff.field.right.placeholder = Segundo texto | Second text
tools.text.diff.out.no_diff = Sin diferencias | No differences

tools.text.lorem_ipsum.title = Generador de Lorem Ipsum | Lorem Ipsum generator
tools.text.lorem_ipsum.description = Genera texto de relleno Lorem Ipsum con entre 2 y 4 frases por párrafo. | Generates Lorem Ipsum placeholder text with 2 to 4 sentences per paragraph.
tools.text.lorem_ipsum.field.paragraphs = Párrafos | Paragraphs
tools.text.lorem_ipsum.field.paragraphs.hint = Entre 1 y 50 párrafos. | Between 1 and 50 paragraphs.

## Desarrollo

tools.dev.json.format.title = Formateador JSON | JSON formatter
tools.dev.json.format.description = Ordena y sangra un JSON. Con indentación 0 se muestra compacto. | Formats and indents JSON. Indentation 0 produces compact output.
tools.dev.json.format.field.json = JSON | JSON
tools.dev.json.format.field.json.placeholder = {"nombre":"DUX","activo":true} | {"nombre":"DUX","activo":true}
tools.dev.json.format.field.indent = Indentación (espacios) | Indentation (spaces)
tools.dev.json.format.field.indent.hint = Entre 0 y 8. Usa 0 para quitar espacios y saltos de línea. | Between 0 and 8. Use 0 to remove spaces and line breaks.

tools.dev.json.to_yaml.title = Conversor JSON a YAML | JSON to YAML converter
tools.dev.json.to_yaml.description = Convierte un JSON válido a YAML. | Converts valid JSON to YAML.
tools.dev.json.to_yaml.field.json = JSON | JSON
tools.dev.json.to_yaml.field.json.placeholder = {"nombre":"DUX","version":1} | {"nombre":"DUX","version":1}

tools.dev.yaml.to_json.title = Conversor YAML a JSON | YAML to JSON converter
tools.dev.yaml.to_json.description = Convierte un YAML válido a JSON con sangría de dos espacios. | Converts valid YAML to JSON with two-space indentation.
tools.dev.yaml.to_json.field.yaml = YAML | YAML
tools.dev.yaml.to_json.field.yaml.placeholder = nombre: DUX | nombre: DUX

tools.dev.json.to_csv.title = Conversor JSON a CSV | JSON to CSV converter
tools.dev.json.to_csv.description = Convierte un array de objetos planos en CSV; la cabecera reúne todas las claves. | Converts an array of flat objects to CSV; the header includes every key.
tools.dev.json.to_csv.field.json = JSON | JSON
tools.dev.json.to_csv.field.json.placeholder = [{"nombre":"Ana","edad":30},{"nombre":"Luis","edad":25}] | [{"nombre":"Ana","edad":30},{"nombre":"Luis","edad":25}]

tools.dev.csv.to_json.title = Conversor CSV a JSON | CSV to JSON converter
tools.dev.csv.to_json.description = Convierte un CSV con cabecera en un array de objetos JSON; los valores quedan como texto. | Converts a CSV with a header row into a JSON array of objects; values are kept as text.
tools.dev.csv.to_json.field.csv = CSV | CSV
tools.dev.csv.to_json.field.csv.placeholder = nombre,edad | nombre,edad

tools.dev.xml.format.title = Formateador XML | XML formatter
tools.dev.xml.format.description = Sangra y ordena un XML con 2 espacios por nivel. | Formats and indents XML with 2 spaces per level.
tools.dev.xml.format.field.xml = XML | XML
tools.dev.xml.format.field.xml.placeholder = <raiz><elemento>valor</elemento></raiz> | <raiz><elemento>valor</elemento></raiz>

tools.dev.base64.encode.title = Codificador Base64 | Base64 encoder
tools.dev.base64.encode.description = Codifica texto UTF-8 en Base64 estándar. | Encodes UTF-8 text to standard Base64.
tools.dev.base64.encode.field.text = Texto | Text
tools.dev.base64.encode.field.text.placeholder = Hola DUX | Hola DUX

tools.dev.base64.decode.title = Decodificador Base64 | Base64 decoder
tools.dev.base64.decode.description = Decodifica Base64 estándar a texto UTF-8. Ignora espacios y saltos de línea. | Decodes standard Base64 to UTF-8 text. Ignores spaces and line breaks.
tools.dev.base64.decode.field.text = Texto en Base64 | Base64 text
tools.dev.base64.decode.field.text.placeholder = SG9sYSBEVVg= | SG9sYSBEVVg=

tools.dev.uuid.generate.title = Generador de UUID | UUID generator
tools.dev.uuid.generate.description = Genera identificadores únicos UUID versión 4. | Generates version 4 UUID identifiers.
tools.dev.uuid.generate.field.count = Cantidad | Count
tools.dev.uuid.generate.field.count.hint = Entre 1 y 100 identificadores. | Between 1 and 100 identifiers.
tools.dev.uuid.generate.field.uppercase = En mayúsculas | Uppercase

tools.dev.sha1.title = Generador de SHA-1 | SHA-1 generator
tools.dev.sha1.description = Calcula el hash SHA-1 del texto introducido en hexadecimal. | Computes the SHA-1 hash of the input text as hexadecimal.
tools.dev.sha1.field.text = Texto | Text
tools.dev.sha1.field.text.placeholder = Escribe un texto… | Type a text…

tools.dev.sha256.title = Generador de SHA-256 | SHA-256 generator
tools.dev.sha256.description = Calcula el hash SHA-256 del texto introducido en hexadecimal. | Computes the SHA-256 hash of the input text as hexadecimal.
tools.dev.sha256.field.text = Texto | Text
tools.dev.sha256.field.text.placeholder = Escribe un texto… | Type a text…

tools.dev.color.convert.title = Conversor HEX, RGB y HSL | HEX, RGB and HSL converter
tools.dev.color.convert.description = Convierte un color entre HEX, rgb() y hsl() y muestra los tres formatos. | Converts a color between HEX, rgb() and hsl() and shows all three formats.
tools.dev.color.convert.field.color = Color | Color
tools.dev.color.convert.field.color.placeholder = #3b82f6, rgb(59, 130, 246) o hsl(217, 91%, 60%) | #3b82f6, rgb(59, 130, 246) or hsl(217, 91%, 60%)
tools.dev.color.convert.field.color.hint = Admite #RGB, #RRGGBB, rgb(r, g, b) y hsl(h, s%, l%). | Accepts #RGB, #RRGGBB, rgb(r, g, b) and hsl(h, s%, l%).
tools.dev.color.convert.out.hex = HEX | HEX
tools.dev.color.convert.out.rgb = RGB | RGB
tools.dev.color.convert.out.hsl = HSL | HSL

tools.dev.qr.generate.title = Generador de códigos QR | QR code generator
tools.dev.qr.generate.description = Genera un código QR en formato SVG a partir de un texto. | Generates an SVG QR code from a text.
tools.dev.qr.generate.field.text = Texto o URL | Text or URL
tools.dev.qr.generate.field.text.placeholder = https://example.com | https://example.com
tools.dev.qr.generate.field.level = Corrección de errores | Error correction
tools.dev.qr.generate.field.level.hint = Más corrección permite leer el código aunque esté dañado, pero admite menos texto. | Higher correction reads better when damaged, but holds less data.
tools.dev.qr.generate.opt.l = Baja (L) | Low (L)
tools.dev.qr.generate.opt.m = Media (M) | Medium (M)
tools.dev.qr.generate.opt.q = Alta (Q) | High (Q)
tools.dev.qr.generate.opt.h = Máxima (H) | Maximum (H)

tools.dev.barcode.generate.title = Generador de códigos de barras | Barcode generator
tools.dev.barcode.generate.description = Genera un código de barras Code 128 (juego B) en formato SVG. | Generates a Code 128 (character set B) barcode as SVG.
tools.dev.barcode.generate.field.text = Texto | Text
tools.dev.barcode.generate.field.text.hint = Solo caracteres ASCII imprimibles: letras, dígitos y signos habituales. | Printable ASCII characters only: letters, digits and common symbols.
tools.dev.barcode.generate.field.text.placeholder = DUX-2026 | DUX-2026

## Cálculo y conversiones

tools.calc.basic.title = Calculadora básica | Basic calculator
tools.calc.basic.description = Evalúa expresiones con sumas, restas, multiplicaciones, divisiones, módulo, potencias y paréntesis. | Evaluates expressions with addition, subtraction, multiplication, division, modulo, powers and parentheses.
tools.calc.basic.field.expression = Expresión | Expression
tools.calc.basic.field.expression.placeholder = 2 + 3 * 4 | 2 + 3 * 4
tools.calc.basic.field.expression.hint = Operadores: + - * / % ^ y paréntesis. Admite decimales con punto o coma. | Operators: + - * / % ^ and parentheses. Decimals with dot or comma are accepted.

tools.calc.scientific.title = Calculadora científica | Scientific calculator
tools.calc.scientific.description = Evalúa expresiones con funciones trigonométricas, logaritmos, raíces y constantes. | Evaluates expressions with trigonometric functions, logarithms, roots and constants.
tools.calc.scientific.field.expression = Expresión | Expression
tools.calc.scientific.field.expression.placeholder = sqrt(16) + 2^3 | sqrt(16) + 2^3
tools.calc.scientific.field.expression.hint = Funciones: sin, cos, tan, asin, acos, atan, sqrt, cbrt, ln, log, log2, exp, abs. Constantes: pi y e. | Functions: sin, cos, tan, asin, acos, atan, sqrt, cbrt, ln, log, log2, exp, abs. Constants: pi and e.
tools.calc.scientific.field.angle = Ángulo | Angle
tools.calc.scientific.field.angle.hint = Unidad de las funciones trigonométricas. | Unit for trigonometric functions.
tools.calc.scientific.opt.deg = Grados | Degrees
tools.calc.scientific.opt.rad = Radianes | Radians

tools.calc.percentage.title = Calculadora de porcentajes | Percentage calculator
tools.calc.percentage.description = Calcula el porcentaje de un número, qué porcentaje es un valor de otro o el total a partir de un porcentaje. | Calculates a percentage of a number, what percentage one value is of another, or the total from a percentage.
tools.calc.percentage.field.mode = Caso | Case
tools.calc.percentage.field.x = X | X
tools.calc.percentage.field.x.hint = En «X % de Y», el porcentaje. En «qué % es X de Y», la parte. En «Y es X % de qué», el porcentaje. | In “X% of Y”, the percentage. In “what % is X of Y”, the part. In “Y is X% of what”, the percentage.
tools.calc.percentage.field.y = Y | Y
tools.calc.percentage.field.y.hint = En «X % de Y», el total. En «qué % es X de Y», el total. En «Y es X % de qué», la parte conocida. | In “X% of Y”, the total. In “what % is X of Y”, the total. In “Y is X% of what”, the known part.
tools.calc.percentage.opt.of = X % de Y | X% of Y
tools.calc.percentage.opt.is = Qué % es X de Y | What % is X of Y
tools.calc.percentage.opt.base = Y es X % de qué | Y is X% of what

tools.calc.discount.title = Calculadora de descuentos | Discount calculator
tools.calc.discount.description = Aplica un descuento a un precio y, si lo indicas, añade un impuesto; muestra el precio final, el ahorro y el impuesto. | Applies a discount to a price and, optionally, adds tax; shows the final price, savings and tax.
tools.calc.discount.field.price = Precio | Price
tools.calc.discount.field.price.placeholder = 100 | 100
tools.calc.discount.field.discount = Descuento (%) | Discount (%)
tools.calc.discount.field.discount.placeholder = 20 | 20
tools.calc.discount.field.tax = Impuesto (%) | Tax (%)
tools.calc.discount.field.tax.hint = Opcional. Se aplica sobre el precio ya rebajado. | Optional. Applied to the discounted price.
tools.calc.discount.out.final = Precio final | Final price
tools.calc.discount.out.saving = Ahorro | Savings
tools.calc.discount.out.tax = Impuesto | Tax

tools.calc.rule_of_three.title = Regla de tres | Rule of three
tools.calc.rule_of_three.description = Resuelve la proporción A / B = C / X y devuelve X. | Solves the proportion A / B = C / X and returns X.
tools.calc.rule_of_three.field.a = A | A
tools.calc.rule_of_three.field.a.placeholder = 2 | 2
tools.calc.rule_of_three.field.b = B | B
tools.calc.rule_of_three.field.b.placeholder = 3 | 3
tools.calc.rule_of_three.field.c = C | C
tools.calc.rule_of_three.field.c.placeholder = 4 | 4

tools.calc.dates.title = Calculadora de fechas | Date calculator
tools.calc.dates.description = Suma o resta días, semanas, meses o años a una fecha y muestra el día de la semana. | Adds or subtracts days, weeks, months or years from a date and shows the weekday.
tools.calc.dates.field.date = Fecha | Date
tools.calc.dates.field.date.placeholder = 2026-12-24 | 2026-12-24
tools.calc.dates.field.operation = Operación | Operation
tools.calc.dates.field.amount = Cantidad | Amount
tools.calc.dates.field.amount.hint = Entre 0 y 100000. | Between 0 and 100000.
tools.calc.dates.field.unit = Unidad | Unit
tools.calc.dates.opt.add = Sumar | Add
tools.calc.dates.opt.sub = Restar | Subtract
tools.calc.dates.opt.days = Días | Days
tools.calc.dates.opt.weeks = Semanas | Weeks
tools.calc.dates.opt.months = Meses | Months
tools.calc.dates.opt.years = Años | Years
tools.calc.dates.out.date = Fecha resultado | Resulting date
tools.calc.dates.out.weekday = Día de la semana | Weekday
tools.calc.dates.out.weekday.monday = Lunes | Monday
tools.calc.dates.out.weekday.tuesday = Martes | Tuesday
tools.calc.dates.out.weekday.wednesday = Miércoles | Wednesday
tools.calc.dates.out.weekday.thursday = Jueves | Thursday
tools.calc.dates.out.weekday.friday = Viernes | Friday
tools.calc.dates.out.weekday.saturday = Sábado | Saturday
tools.calc.dates.out.weekday.sunday = Domingo | Sunday

tools.calc.age.title = Calculadora de edad | Age calculator
tools.calc.age.description = Calcula los años, meses y días cumplidos desde una fecha de nacimiento. | Calculates elapsed years, months and days since a birth date.
tools.calc.age.field.birth_date = Fecha de nacimiento | Birth date
tools.calc.age.field.birth_date.placeholder = 1990-05-15 | 1990-05-15
tools.calc.age.field.today = Fecha de referencia | Reference date
tools.calc.age.field.today.placeholder = 2026-12-24 | 2026-12-24
tools.calc.age.field.today.hint = Opcional. Si se deja vacía se usa la fecha actual. | Optional. If left empty, today's date is used.
tools.calc.age.out.years = Años | Years
tools.calc.age.out.months = Meses | Months
tools.calc.age.out.days = Días | Days

tools.calc.date_diff.title = Diferencia entre fechas | Date difference
tools.calc.date_diff.description = Calcula los días totales, las semanas, los días restantes y los meses aproximados entre dos fechas. Si la fecha final es anterior a la inicial, el resultado es negativo. | Calculates total days, weeks, remaining days and approximate months between two dates. If the end date is earlier than the start date, the result is negative.
tools.calc.date_diff.field.start = Fecha de inicio | Start date
tools.calc.date_diff.field.start.placeholder = 2026-12-01 | 2026-12-01
tools.calc.date_diff.field.end = Fecha de fin | End date
tools.calc.date_diff.field.end.placeholder = 2026-12-31 | 2026-12-31
tools.calc.date_diff.out.total_days = Días totales | Total days
tools.calc.date_diff.out.weeks = Semanas | Weeks
tools.calc.date_diff.out.extra_days = Días adicionales | Additional days
tools.calc.date_diff.out.approx_months = Meses aproximados | Approximate months

tools.calc.time.title = Calculadora de tiempo | Time calculator
tools.calc.time.description = Suma o resta dos duraciones (HH:MM:SS o H:MM) y muestra el total, los minutos y los segundos. | Adds or subtracts two durations (HH:MM:SS or H:MM) and shows the total, minutes and seconds.
tools.calc.time.field.a = Duración A | Duration A
tools.calc.time.field.a.placeholder = 1:30:00 | 1:30:00
tools.calc.time.field.b = Duración B | Duration B
tools.calc.time.field.b.placeholder = 0:45:30 | 0:45:30
tools.calc.time.field.operation = Operación | Operation
tools.calc.time.opt.add = Sumar | Add
tools.calc.time.opt.sub = Restar | Subtract
tools.calc.time.out.total = Total | Total
tools.calc.time.out.minutes = Minutos | Minutes
tools.calc.time.out.seconds = Segundos | Seconds

tools.calc.unit_convert.title = Conversor de unidades | Unit converter
tools.calc.unit_convert.description = Convierte longitud, peso, velocidad y almacenamiento (base 1024). Elige la categoría y las unidades correspondientes. | Converts length, weight, speed and storage (base 1024). Choose the category and matching units.
tools.calc.unit_convert.field.category = Categoría | Category
tools.calc.unit_convert.field.value = Valor | Value
tools.calc.unit_convert.field.from = De | From
tools.calc.unit_convert.field.from.hint = Debe pertenecer a la categoría elegida. | Must belong to the selected category.
tools.calc.unit_convert.field.to = A | To
tools.calc.unit_convert.opt.length = Longitud | Length
tools.calc.unit_convert.opt.weight = Peso | Weight
tools.calc.unit_convert.opt.speed = Velocidad | Speed
tools.calc.unit_convert.opt.storage = Almacenamiento | Storage
tools.calc.unit_convert.opt.mm = Milímetros (mm) | Millimeters (mm)
tools.calc.unit_convert.opt.cm = Centímetros (cm) | Centimeters (cm)
tools.calc.unit_convert.opt.m = Metros (m) | Meters (m)
tools.calc.unit_convert.opt.km = Kilómetros (km) | Kilometers (km)
tools.calc.unit_convert.opt.in = Pulgadas (in) | Inches (in)
tools.calc.unit_convert.opt.ft = Pies (ft) | Feet (ft)
tools.calc.unit_convert.opt.yd = Yardas (yd) | Yards (yd)
tools.calc.unit_convert.opt.mi = Millas (mi) | Miles (mi)
tools.calc.unit_convert.opt.mg = Miligramos (mg) | Milligrams (mg)
tools.calc.unit_convert.opt.g = Gramos (g) | Grams (g)
tools.calc.unit_convert.opt.kg = Kilogramos (kg) | Kilograms (kg)
tools.calc.unit_convert.opt.t = Toneladas (t) | Metric tons (t)
tools.calc.unit_convert.opt.oz = Onzas (oz) | Ounces (oz)
tools.calc.unit_convert.opt.lb = Libras (lb) | Pounds (lb)
tools.calc.unit_convert.opt.mps = Metros por segundo (m/s) | Meters per second (m/s)
tools.calc.unit_convert.opt.kmh = Kilómetros por hora (km/h) | Kilometers per hour (km/h)
tools.calc.unit_convert.opt.mph = Millas por hora (mph) | Miles per hour (mph)
tools.calc.unit_convert.opt.kn = Nudos (kn) | Knots (kn)
tools.calc.unit_convert.opt.b = Bytes (B) | Bytes (B)
tools.calc.unit_convert.opt.kb = Kilobytes (KB) | Kilobytes (KB)
tools.calc.unit_convert.opt.mb = Megabytes (MB) | Megabytes (MB)
tools.calc.unit_convert.opt.gb = Gigabytes (GB) | Gigabytes (GB)
tools.calc.unit_convert.opt.tb = Terabytes (TB) | Terabytes (TB)

tools.calc.temperature.title = Conversor de temperatura | Temperature converter
tools.calc.temperature.description = Convierte temperaturas entre grados Celsius, grados Fahrenheit y kelvin. | Converts temperatures between Celsius, Fahrenheit and kelvin.
tools.calc.temperature.field.value = Valor | Value
tools.calc.temperature.field.from = De | From
tools.calc.temperature.field.to = A | To
tools.calc.temperature.opt.c = Grados Celsius (°C) | Degrees Celsius (°C)
tools.calc.temperature.opt.f = Grados Fahrenheit (°F) | Degrees Fahrenheit (°F)
tools.calc.temperature.opt.k = Kelvin (K) | Kelvin (K)

tools.calc.weight.title = Conversor de peso | Weight converter
tools.calc.weight.description = Convierte entre miligramos, gramos, kilogramos, toneladas, onzas y libras. | Converts between milligrams, grams, kilograms, metric tons, ounces and pounds.
tools.calc.weight.field.value = Valor | Value
tools.calc.weight.field.from = De | From
tools.calc.weight.field.to = A | To
tools.calc.weight.opt.mg = Miligramos (mg) | Milligrams (mg)
tools.calc.weight.opt.g = Gramos (g) | Grams (g)
tools.calc.weight.opt.kg = Kilogramos (kg) | Kilograms (kg)
tools.calc.weight.opt.t = Toneladas (t) | Metric tons (t)
tools.calc.weight.opt.oz = Onzas (oz) | Ounces (oz)
tools.calc.weight.opt.lb = Libras (lb) | Pounds (lb)

tools.calc.length.title = Conversor de longitud | Length converter
tools.calc.length.description = Convierte entre milímetros, centímetros, metros, kilómetros, pulgadas, pies, yardas y millas. | Converts between millimeters, centimeters, meters, kilometers, inches, feet, yards and miles.
tools.calc.length.field.value = Valor | Value
tools.calc.length.field.from = De | From
tools.calc.length.field.to = A | To
tools.calc.length.opt.mm = Milímetros (mm) | Millimeters (mm)
tools.calc.length.opt.cm = Centímetros (cm) | Centimeters (cm)
tools.calc.length.opt.m = Metros (m) | Meters (m)
tools.calc.length.opt.km = Kilómetros (km) | Kilometers (km)
tools.calc.length.opt.in = Pulgadas (in) | Inches (in)
tools.calc.length.opt.ft = Pies (ft) | Feet (ft)
tools.calc.length.opt.yd = Yardas (yd) | Yards (yd)
tools.calc.length.opt.mi = Millas (mi) | Miles (mi)

tools.calc.speed.title = Conversor de velocidad | Speed converter
tools.calc.speed.description = Convierte entre metros por segundo, kilómetros por hora, millas por hora y nudos. | Converts between meters per second, kilometers per hour, miles per hour and knots.
tools.calc.speed.field.value = Valor | Value
tools.calc.speed.field.from = De | From
tools.calc.speed.field.to = A | To
tools.calc.speed.opt.mps = Metros por segundo (m/s) | Meters per second (m/s)
tools.calc.speed.opt.kmh = Kilómetros por hora (km/h) | Kilometers per hour (km/h)
tools.calc.speed.opt.mph = Millas por hora (mph) | Miles per hour (mph)
tools.calc.speed.opt.kn = Nudos (kn) | Knots (kn)

tools.calc.storage.title = Conversor de almacenamiento | Storage converter
tools.calc.storage.description = Convierte bytes, kilobytes, megabytes, gigabytes y terabytes en base 1024 o 1000. | Converts bytes, kilobytes, megabytes, gigabytes and terabytes using base 1024 or 1000.
tools.calc.storage.field.value = Valor | Value
tools.calc.storage.field.from = De | From
tools.calc.storage.field.to = A | To
tools.calc.storage.field.base = Base | Base
tools.calc.storage.field.base.hint = 1024 es la habitual en sistemas operativos; 1000 es la decimal. | 1024 is the usual base in operating systems; 1000 is decimal.
tools.calc.storage.opt.b = Bytes (B) | Bytes (B)
tools.calc.storage.opt.kb = Kilobytes (KB) | Kilobytes (KB)
tools.calc.storage.opt.mb = Megabytes (MB) | Megabytes (MB)
tools.calc.storage.opt.gb = Gigabytes (GB) | Gigabytes (GB)
tools.calc.storage.opt.tb = Terabytes (TB) | Terabytes (TB)
tools.calc.storage.opt.1024 = 1024 (binario) | 1024 (binary)
tools.calc.storage.opt.1000 = 1000 (decimal) | 1000 (decimal)

tools.calc.frequency.title = Conversor de frecuencia | Frequency converter
tools.calc.frequency.description = Convierte entre hercios, kilohercios, megahercios y gigahercios. | Converts between hertz, kilohertz, megahertz and gigahertz.
tools.calc.frequency.field.value = Valor | Value
tools.calc.frequency.field.from = De | From
tools.calc.frequency.field.to = A | To
tools.calc.frequency.opt.hz = Hercios (Hz) | Hertz (Hz)
tools.calc.frequency.opt.khz = Kilohercios (kHz) | Kilohertz (kHz)
tools.calc.frequency.opt.mhz = Megahercios (MHz) | Megahertz (MHz)
tools.calc.frequency.opt.ghz = Gigahercios (GHz) | Gigahertz (GHz)

tools.calc.energy.title = Conversor de energía | Energy converter
tools.calc.energy.description = Convierte entre julios, kilojulios, calorías, kilocalorías, vatios hora y kilovatios hora. | Converts between joules, kilojoules, calories, kilocalories, watt-hours and kilowatt-hours.
tools.calc.energy.field.value = Valor | Value
tools.calc.energy.field.from = De | From
tools.calc.energy.field.to = A | To
tools.calc.energy.opt.j = Julios (J) | Joules (J)
tools.calc.energy.opt.kj = Kilojulios (kJ) | Kilojoules (kJ)
tools.calc.energy.opt.cal = Calorías (cal) | Calories (cal)
tools.calc.energy.opt.kcal = Kilocalorías (kcal) | Kilocalories (kcal)
tools.calc.energy.opt.wh = Vatios hora (Wh) | Watt-hours (Wh)
tools.calc.energy.opt.kwh = Kilovatios hora (kWh) | Kilowatt-hours (kWh)

tools.calc.timezone.title = Conversor de zonas horarias | Time zone converter
tools.calc.timezone.description = Convierte una fecha y hora local entre dos zonas horarias IANA (por ejemplo, Europe/Madrid y America/New_York). | Converts a local date and time between two IANA time zones (for example, Europe/Madrid and America/New_York).
tools.calc.timezone.field.datetime = Fecha y hora local | Local date and time
tools.calc.timezone.field.datetime.placeholder = 2026-12-24 18:30 | 2026-12-24 18:30
tools.calc.timezone.field.from_tz = Zona de origen | From time zone
tools.calc.timezone.field.from_tz.placeholder = Europe/Madrid | Europe/Madrid
tools.calc.timezone.field.to_tz = Zona de destino | To time zone
tools.calc.timezone.field.to_tz.placeholder = America/New_York | America/New_York
tools.calc.timezone.out.from = Origen | Origin
tools.calc.timezone.out.to = Destino | Destination
tools.calc.timezone.out.to_iso = Destino (ISO 8601) | Destination (ISO 8601)

tools.calc.time_format.title = Conversor de formatos de hora | Time format converter
tools.calc.time_format.description = Convierte una hora entre el formato de 24 horas y el de 12 horas con AM/PM. | Converts a time between 24-hour and 12-hour AM/PM formats.
tools.calc.time_format.field.time = Hora | Time
tools.calc.time_format.field.time.placeholder = 18:30 o 6:30 PM | 18:30 or 6:30 PM
tools.calc.time_format.field.time.hint = Formatos: HH:MM (24 h) o h:MM AM/PM. | Formats: HH:MM (24 h) or h:MM AM/PM.

tools.calc.roman.title = Conversor de números romanos | Roman numeral converter
tools.calc.roman.description = Convierte números entre 1 y 3999 a números romanos y viceversa automáticamente. | Converts numbers between 1 and 3999 to Roman numerals and vice versa automatically.
tools.calc.roman.field.value = Número o número romano | Number or Roman numeral
tools.calc.roman.field.value.placeholder = 2026 o MMXXVI | 2026 or MMXXVI
tools.calc.roman.field.value.hint = Números del 1 al 3999 o su forma romana canónica. | Numbers from 1 to 3999 or their canonical Roman form.

## Archivos

tools.files.split.title = Dividir archivos grandes en partes | Split large files into parts
tools.files.split.description = Parte un archivo en trozos de tamaño fijo llamados <nombre>.part001, .part002… | Splits a file into fixed-size chunks named <name>.part001, .part002…
tools.files.split.field.file = Archivo | File
tools.files.split.field.part_size = Tamaño de cada parte | Size of each part
tools.files.split.field.part_size.placeholder = 100 | 100
tools.files.split.field.part_size.hint = Debe ser mayor que 0. | Must be greater than 0.
tools.files.split.field.unit = Unidad | Unit
tools.files.split.opt.kb = KB (1024 bytes) | KB (1024 bytes)
tools.files.split.opt.mb = MB (1024 KB) | MB (1024 KB)
tools.files.split.field.output_folder = Carpeta de salida | Output folder
tools.files.split.field.output_folder.hint = Opcional. Si se deja vacía, se usa la carpeta del archivo original. | Optional. If left empty, the original file's folder is used.
tools.files.split.progress = Dividiendo archivo… | Splitting file…

tools.files.join.title = Unir archivos divididos | Join split files
tools.files.join.description = Une archivos en orden (o las partes .partNNN de una carpeta) en un único archivo. | Joins files in order (or the .partNNN parts of a folder) into a single file.
tools.files.join.field.files = Archivos | Files
tools.files.join.field.files.hint = Un archivo por línea. No lo combines con una carpeta. | One file per line. Do not combine it with a folder.
tools.files.join.field.folder = Carpeta con partes | Folder with parts
tools.files.join.field.folder.hint = Une todos los archivos .partNNN de la carpeta ordenados por número. | Joins every .partNNN file in the folder sorted by number.
tools.files.join.field.output = Archivo de salida | Output file
tools.files.join.out.output = Archivo de salida | Output file
tools.files.join.out.files = Archivos unidos | Files joined
tools.files.join.progress = Uniendo archivos… | Joining files…

tools.files.bulk_rename.title = Renombrador masivo | Bulk renamer
tools.files.bulk_rename.description = Renombra todos los archivos de una carpeta con un patrón; muestra la vista previa y no sobrescribe nada si hay conflictos. | Renames every file in a folder using a pattern; shows a preview and never overwrites if there are conflicts.
tools.files.bulk_rename.field.folder = Carpeta | Folder
tools.files.bulk_rename.field.pattern = Patrón | Pattern
tools.files.bulk_rename.field.pattern.placeholder = foto_{n} | photo_{n}
tools.files.bulk_rename.field.pattern.hint = Usa {n} para el número correlativo y {name} para el nombre original sin extensión. | Use {n} for the sequential number and {name} for the original name without extension.
tools.files.bulk_rename.field.start = Número inicial | Start number
tools.files.bulk_rename.field.start.hint = Número para el primer archivo; los demás siguen en orden. | Number for the first file; the rest continue in order.
tools.files.bulk_rename.field.extension = Extensión destino | Target extension
tools.files.bulk_rename.field.extension.placeholder = jpg | jpg
tools.files.bulk_rename.field.extension.hint = Opcional y sin punto. Si se deja vacía se conserva la extensión original. | Optional, without a dot. If left empty the original extension is kept.
tools.files.bulk_rename.out.no_changes = No hay cambios que aplicar | No changes to apply

tools.files.change_extension.title = Cambiar extensiones en masa | Bulk change extensions
tools.files.change_extension.description = Cambia la extensión de todos los archivos de una carpeta que coincidan con la extensión de origen. | Changes the extension of every file in a folder matching the source extension.
tools.files.change_extension.field.folder = Carpeta | Folder
tools.files.change_extension.field.from_ext = Extensión de origen | Source extension
tools.files.change_extension.field.from_ext.placeholder = jpeg | jpeg
tools.files.change_extension.field.to_ext = Extensión de destino | Target extension
tools.files.change_extension.field.to_ext.placeholder = jpg | jpg
tools.files.change_extension.field.to_ext.hint = Sin punto. Déjala vacía para quitar la extensión. | Without a dot. Leave empty to remove the extension.
tools.files.change_extension.out.renamed = Archivos renombrados | Files renamed

## Otros

tools.misc.random_names.title = Generador de nombres aleatorios | Random name generator
tools.misc.random_names.description = Genera nombres completos aleatorios con nombre y dos apellidos en español. | Generates random full Spanish names with a first name and two surnames.
tools.misc.random_names.field.count = Cantidad | Count
tools.misc.random_names.field.count.hint = Entre 1 y 500 nombres. | Between 1 and 500 names.
