# DUX

<p align="center">
  <img src="docs/capturas/es/isla-inicio.png" alt="Isla de DUX abierta en Inicio" width="640">
</p>

DUX es una isla dinámica para Windows 10 y 11 con herramientas y módulos de productividad alrededor. Está escrita en Rust y dibuja todo con Win32, Direct2D y Windows.UI.Composition: no hay webview ni nada parecido a un navegador dentro.

La hice porque quería tener en un solo sitio lo que uso todo el rato y que normalmente acaba repartido entre diez programas: la isla arriba para ver la hora y lo que esté pasando, el buscador, las descargas, el rendimiento, la música, las notas, el calendario y un montón de utilidades sueltas. No es un proyecto cerrado y tiene sus limitaciones (las cuento abajo), pero es exactamente lo que yo quería tener instalado en mi equipo.

English version: [docs/README.en.md](docs/README.en.md)

## Qué puedes hacer

- **Isla dinámica de verdad:** vive en la franja superior (como muesca o como pill), se expande con un clic o con el atajo global y se repliega sola cuando tocas fuera, cambias de aplicación o una ventana tapa esa zona. En pantalla completa se aparta, no roba el foco y se pone por encima de otras ventanas topmost sin pelearse con ellas.
- **Inicio:** saludo, reloj y fecha, un resumen del sistema (CPU, RAM, GPU, disco y red), el clima, los próximos eventos del calendario y las tareas en marcha, en bloques que se activan o desactivan en Ajustes.
- **Apartados a tu gusto:** Inicio siempre está; el resto (Tareas, Herramientas, Notas, Calendario, Buscar, Música, Rendimiento, Descargas, Tiempo de pantalla, Puertos y Varios) se muestra o se oculta desde Ajustes → Apartados.
- **Más de 120 herramientas** repartidas en diez categorías: imagen, vídeo, audio, PDF y documentos, archivos, texto, desarrollo, red, cálculos y utilidades. Algunas abren una vista previa en ventana aparte (imágenes, PDF, vídeo y audio).
- **Descargas:** enlaces directos, HLS, yt-dlp, gallery-dl y recursos detectados en páginas; selector de formato y calidad, cola con pausa y reanudación, historial y carpeta de destino configurable.
- **Rendimiento:** CPU, frecuencia, RAM, GPU (NVIDIA por NVML, con PDH/DXGI de respaldo), VRAM, swap, disco, red, batería, procesos, ping y FPS; pestañas de Resumen, Procesos y Almacenamiento, además de un HUD flotante con las métricas que elijas, su orden, tamaño y transparencia.
- **FPS:** con NVIDIA App y su FrameView SDK se leen sin permisos de administrador; si no está, se usa PresentMon como respaldo.
- **Música:** portada, título, artista y progreso suavizado de la sesión de medios del sistema (Spotify, Opera, etc.), con controles de reproducción.
- **Buscador:** apps del menú Inicio, archivos, ajustes y herramientas; en cada resultado puedes elegir qué hacer (abrir, mostrar en el explorador, copiar la ruta...).
- **Notas y calendario:** notas con búsqueda y calendario con eventos, ICS y recurrencias.
- **Tiempo de pantalla:** cuánto usas cada app (también las que suenan en segundo plano), apps ocultas, los últimos 7 días e iconos reales.
- **Puertos:** qué proceso tiene abierto cada puerto TCP en escucha y cada endpoint UDP, con filtros y opción de cerrar el proceso.
- **Varios:** clima, cronómetro, accesos directos, recordatorios y apagado.
- **Ajustes:** idioma (español/inglés), inicio con Windows, icono en la bandeja, comportamiento de la isla, atajos, apartados visibles, widgets de Varios, Tiempo de pantalla y Acerca de (con enlace al repositorio y las licencias de terceros).

## Capturas

<details>
<summary>Ver capturas de la isla (clic para abrir)</summary>

| Tareas en curso | Herramientas |
| --- | --- |
| ![Tareas en curso](docs/capturas/es/isla-tareas.png) | ![Herramientas](docs/capturas/es/isla-herramientas.png) |

| Notas | Calendario |
| --- | --- |
| ![Notas](docs/capturas/es/isla-notas.png) | ![Calendario](docs/capturas/es/isla-calendario.png) |

| Descargas | Buscar |
| --- | --- |
| ![Descargas](docs/capturas/es/isla-descargas.png) | ![Buscar](docs/capturas/es/isla-buscar.png) |

</details>

Hay más capturas de la isla (pill, reducida, muesca...) en `docs/capturas/es/`.

## Aviso sobre Herramientas (léeme, esto importa)

La sección de **Herramientas** todavía no está terminada ni probada a fondo. Es la parte que más está creciendo: algunas herramientas pueden fallar de forma imprevista, dar resultados raros con ciertos archivos o tener vistas que aún no se adaptan bien a la isla. Si vas a usarlas con algo importante, guarda una copia antes.

## Tus datos (léeme, esto importa)

Todo lo que guarda DUX se queda en tu equipo. La configuración, los datos de los módulos y los registros viven en `%LOCALAPPDATA%\DUX`:

| Qué              | Dónde            | Notas                                                         |
| ---------------- | ---------------- | ------------------------------------------------------------- |
| Configuración    | `config.toml`    | Se puede editar a mano y se recarga en caliente               |
| Datos de módulos | `data\`          | Notas, calendario, historial, descargas, tiempo de pantalla... |
| Registros        | `logs\dux.log`   | Diagnóstico de la app                                         |

La variable `DUX_DATA_DIR` permite usar otra carpeta (útil en pruebas). El instalador pone el programa en `%LOCALAPPDATA%\Programs\DUX` y no toca esta carpeta de datos; al desinstalar te pregunta si quieres conservarlos (en modo silencioso los conserva siempre). La red solo se usa en las funciones que la necesitan: descargas, clima, prueba de velocidad, ping y comprobaciones de red.

## Instalación

1. Descarga el instalador desde [GitHub Releases](https://github.com/EDAKZIN/DUX/releases) (`DUX-<versión>-x64-setup.exe`; el `.sha256` está al lado si quieres comprobar la descarga).
2. Ejecútalo. Se instala solo para tu usuario, sin pedir administrador, y te deja elegir acceso directo en el escritorio, inicio con Windows y la casilla opcional «Permitir captura de FPS sin administrador» (añade tu usuario al grupo Usuarios de registro de rendimiento; pide UAC una vez y el desinstalador lo revierte si lo añadió).
3. Si ya tenías una versión anterior, el instalador compara las versiones y te ofrece actualizar sin desinstalar, conservando los datos.
4. Al desinstalar desde Aplicaciones instaladas puedes conservar tus datos o borrarlos.

Necesitas Windows 10 u 11 de 64 bits; no hay versión de 32 bits. Ni el instalador ni el ejecutable van firmados con un certificado, así que SmartScreen puede avisar de «editor desconocido»; es normal y puedes continuar (o comprobar el SHA-256).

## Desarrollo

Necesitas Rust 1.94 o superior (edition 2024, toolchain MSVC) y Windows 10 u 11 de 64 bits. Para el instalador no hace falta instalar NSIS: el script se baja su propia copia portable si falta.

```powershell
git clone https://github.com/EDAKZIN/DUX.git
cd DUX
powershell -ExecutionPolicy Bypass -File scripts\fetch-deps.ps1
powershell -ExecutionPolicy Bypass -File scripts\fetch-presentmon.ps1
powershell -ExecutionPolicy Bypass -File scripts\build-fps-helper.ps1
cargo run -p dux
```

- `fetch-deps.ps1` descarga y verifica en `vendor\bin` ffmpeg/ffprobe, yt-dlp, gallery-dl y PDFium (el manifiesto está en `resources\sidecars.json`).
- `fetch-presentmon.ps1` descarga PresentMon, el respaldo de FPS.
- `build-fps-helper.ps1` compila el sidecar propio `fv-fps.exe` (necesita las herramientas de compilación de MSVC y el FrameView SDK que instala NVIDIA App; si lo omites, los FPS solo funcionan con PresentMon).

Nada se toma de una instalación global del sistema: en desarrollo la app busca en `vendor\bin`, en la versión instalada en `bin` junto al ejecutable, y `DUX_SIDECARS` permite forzar otra carpeta.

| Comando                                                        | Para qué                                                     |
| -------------------------------------------------------------- | ------------------------------------------------------------ |
| `cargo run -p dux`                                             | La app en desarrollo                                         |
| `cargo build -p dux`                                           | Compila en depuración (`target\debug\dux.exe`)               |
| `cargo build --release -p dux`                                 | Compila el ejecutable en release (`target\release\dux.exe`) |
| `cargo test --workspace`                                       | Todas las pruebas                                            |
| `cargo run -p dux -- --smoke`                                  | Comprobación rápida de arranque y cierre (modo smoke)        |
| `powershell -ExecutionPolicy Bypass -File scripts\package.ps1` | Compila en release y genera el instalador en `dist\` (`-SkipBuild` reutiliza el ejecutable, `-KeepStage` conserva el staging) |

## Cómo está organizado

```
DUX/
├── crates/
│   ├── app/            # Punto de entrada, isla y coordinación de los módulos
│   ├── platform/       # Overlay Win32/Composition, ventanas, bandeja, atajos, portapapeles, diálogos
│   ├── ui/             # Pintor Direct2D, widgets, temas y la isla
│   ├── core/           # Configuración, almacenamiento, i18n, tareas, sidecars y logging
│   ├── contracts/      # Traits y tipos de dominio
│   ├── settings/       # Ventana de Ajustes
│   ├── tools/          # Herramientas y su panel
│   ├── downloads/      # Motor de descargas y backends
│   ├── sensors/        # Sensores del sistema (CPU, GPU/NVML, disco, red, ping y FPS)
│   ├── performance/    # Monitor, panel y HUD de rendimiento
│   ├── search/         # Buscador de apps, archivos, ajustes y herramientas
│   ├── music/          # Sesión de medios del sistema (GSMTC)
│   ├── calendar/       # Eventos, ICS y recurrencias
│   ├── notes/          # Notas
│   ├── taskmanager/    # Procesos y servicios
│   ├── screentime/     # Tiempo de pantalla
│   ├── ports/          # Puertos y endpoints por proceso
│   ├── utilities/      # Varios: clima, cronómetro, accesos, recordatorios y apagado
│   └── preview/        # Vista previa de imagen, PDF, vídeo y audio
├── resources/          # Iconos, plantilla NSIS, licencias y THIRD_PARTY.md
├── scripts/            # Descarga de sidecars, compilación del de FPS y empaquetado
├── docs/               # Guía de idiomas (es/en) y README en inglés
└── vendor/             # Sidecars y NSIS descargados (no versionado)
```

Cada módulo vive en su crate; `platform` y `ui` concentran lo que toca Win32 y el dibujo.

## Idiomas

La interfaz está en español e inglés y se cambia en caliente desde Ajustes → General. Todos los textos viven en `crates/core/locales/es.txt` y `en.txt`, con exactamente las mismas claves (un test lo comprueba). La guía para cambiar textos o añadir un idioma nuevo está en [docs/idiomas.md](docs/idiomas.md); en inglés, [docs/languages.md](docs/languages.md).

## Licencias

DUX es software libre con licencia [MIT](LICENSE). Los binarios de terceros que usa (FFmpeg/FFprobe LGPL-3.0, yt-dlp Unlicense, gallery-dl GPL-2.0, PDFium BSD-3-Clause y PresentMon MIT) se ejecutan como programas aparte y conservan su licencia; los avisos, versiones y enlaces a sus fuentes están en [resources/THIRD_PARTY.md](resources/THIRD_PARTY.md) y los textos completos en `resources/licenses/`. El instalador los copia a `docs\licenses\` junto con una lista de las crates de Rust que van dentro del ejecutable. `fv-fps.exe` es un sidecar propio (MIT) que usa el SDK de NVIDIA FrameView si está instalado; no se redistribuye nada de NVIDIA.

## Notas

- Solo Windows 10/11 de 64 bits; no hay versión de 32 bits ni ARM64 nativa.
- No hay temperatura de CPU: Windows no la expone sin un driver de kernel y preferí no meter uno. El resto de métricas (incluida la GPU NVIDIA por NVML) son reales y caen a «N/D» cuando el equipo no las da.
- Los FPS con FrameView necesitan NVIDIA App con su SDK; sin eso se usa PresentMon, que necesita el grupo Usuarios de registro de rendimiento o ejecutar como administrador.
- El instalador no va firmado: SmartScreen avisará de «editor desconocido».
- Probado principalmente en Windows 11 de 64 bits con una GPU NVIDIA; en AMD/Intel el uso de GPU cae a lo que den PDH/DXGI.
- No hay actualizaciones automáticas: las versiones nuevas se descargan de Releases y se instalan encima.
- La idea de DUX llegó al ver PixelPerch: conceptualmente me llamó la atención y me basé en eso para hacer el mío desde cero, pero con otros enfoques.
