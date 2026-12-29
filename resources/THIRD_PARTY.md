# Dependencias externas de DUX

Los binarios propios de DUX se instalan en `vendor/bin` (carpeta no versionada):
`scripts/fetch-deps.ps1` descarga los de `resources/sidecars.json` y comprueba cada archivo
contra su SHA-256 antes de extraerlo; `scripts/fetch-presentmon.ps1` descarga PresentMon y
`scripts/build-fps-helper.ps1` compila el sidecar de FrameView. Nunca se usa una instalacion
global del sistema: los scripts fijan rutas explicitas a `vendor/bin` tanto para descargar
como para verificar.

| Sidecar | Version | Licencia | Archivo destino | Origen |
| --- | --- | --- | --- | --- |
| ffmpeg | n9.1-58-gdc3fa0e87b | LGPL-3.0 | `ffmpeg.exe`, `ffprobe.exe` | [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-12-24-14-01) (win64 x64, LGPL estatico, sin componentes GPL) |
| yt-dlp | 2026.12.12 | Unlicense | `yt-dlp.exe` | [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12) |
| gallery-dl | 1.32.23 | GPL-2.0 | `gallery-dl.exe` | [Codeberg: mikf/gallery-dl](https://codeberg.org/mikf/gallery-dl/releases/tag/v1.32.23) |
| pdfium | 162.0.8230.0 | BSD-3-Clause | `pdfium.dll` | [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8230) (asset `pdfium-win-x64.tgz`, ruta interna `bin/pdfium.dll`) |
| presentmon | 2.6.1 | MIT | `presentmon\PresentMon.exe` | [GameTechDev/PresentMon](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) (consola portable x64, renombrada a `PresentMon.exe`) |
| frameview | propio (2026-12-25) | MIT (codigo del sidecar); SDK de NVIDIA aparte | `frameview\fv-fps.exe` | `scripts/fps-helper/fv_fps.cpp`; enlaza con NVIDIA FrameView SDK si NVIDIA App esta instalado |

## Notas

- **ffmpeg**: build `ffmpeg-n9.1-58-gdc3fa0e87b-win64-lgpl-9.1.zip` de la release fechada
  `autobuild-2026-12-24-14-01`. Es estatico (no necesita DLLs aparte) y su configuracion
  usa `--enable-version3` sin `--enable-gpl`, por lo que es LGPL v3. Solo se extraen
  `ffmpeg.exe` y `ffprobe.exe` (no `ffplay.exe`).
- **yt-dlp**: `yt-dlp.exe` oficial. SHA-256 coincide con el digest publicado por la API de
  GitHub.
- **gallery-dl**: la release oficial de GitHub (`v1.32.23`) ya no adjunta binarios porque el
  proyecto se mudo a Codeberg; el ejecutable oficial se descarga de Codeberg y su SHA-256
  coincide con el archivo `SHA256SUMS` de la propia release. `gallery-dl` es GPL-2.0, por
  lo que se distribuye como ejecutable separado invocado por la app.
- **pdfium**: `pdfium-win-x64.tgz` incluye `bin/pdfium.dll`. La licencia del binario PDFium
  es BSD-3-Clause (el empaquetado de `pdfium-binaries` es MIT y el DLL incluye ademas
  componentes con licencias Apache-2.0, BSD y similares; el texto completo esta dentro del
  propio `.tgz` en `LICENSE` y `licenses/`).
- **presentmon**: lo descarga `scripts/fetch-presentmon.ps1` (`PresentMon-2.6.1-x64.exe`),
  que no pasa por `sidecars.json`. Es el respaldo opcional de FPS; iniciar su sesion ETW
  requiere administrador o pertenecer al grupo "Usuarios de registro de rendimiento".
  Licencia MIT en `vendor/bin/presentmon/LICENSE.txt`.
- **frameview**: `fv-fps.exe` es un sidecar propio compilado con
  `scripts/build-fps-helper.ps1`. No redistribuye ningun binario de NVIDIA: al compilar
  enlaza `FvSDK_x64.lib` del SDK que instala NVIDIA App y en ejecucion usa `FvSDK_x64.dll`
  del sistema. Si NVIDIA App no esta instalado, DUX usa PresentMon como respaldo. Detalle
  en `vendor/bin/frameview/LEEME.md` y `ORIGEN.txt`.
- **gallery-dl** es GPL-2.0. Se distribuye como ejecutable aparte y DUX lo lanza como
  proceso hijo, sin enlazar su codigo; su licencia no cambia la de DUX (MIT).
- Los textos completos de las licencias de los sidecars estan en `resources/licenses/`
  (`GPL-2.0.txt`, `LGPL-3.0.txt`, `BSD-3-Clause-PDFium.txt`, `MIT-PresentMon.txt`,
  `Unlicense.txt`). `scripts/package.ps1` los copia a `docs/licenses/` del instalador junto
  con una lista de las crates de Rust distribuidas dentro de `dux.exe`.
- Los comprimidos grandes se borran de `vendor/cache` tras instalarlos; `-KeepCache` los
  conserva y `-Force` fuerza una nueva descarga.
