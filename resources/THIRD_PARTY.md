# Dependencias externas de DUX

Los binarios se descargan con `scripts/fetch-deps.ps1` a partir de `resources/sidecars.json`
y se instalan en `vendor/bin` (carpeta no versionada). Nunca se usa una instalacion global
del sistema: el script fija rutas explicitas a `vendor/bin` tanto para descargar como para
verificar. Cada archivo se comprueba contra su SHA-256 antes de extraerlo.

| Sidecar | Version | Licencia | Archivo destino | Origen |
| --- | --- | --- | --- | --- |
| ffmpeg | n9.1-58-gdc3fa0e87b | LGPL-3.0 | `ffmpeg.exe`, `ffprobe.exe` | [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-12-24-14-01) (win64 x64, LGPL estatico, sin componentes GPL) |
| yt-dlp | 2026.12.12 | Unlicense | `yt-dlp.exe` | [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12) |
| gallery-dl | 1.32.23 | GPL-2.0 | `gallery-dl.exe` | [Codeberg: mikf/gallery-dl](https://codeberg.org/mikf/gallery-dl/releases/tag/v1.32.23) |
| pdfium | 162.0.8230.0 | BSD-3-Clause | `pdfium.dll` | [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F8230) (asset `pdfium-win-x64.tgz`, ruta interna `bin/pdfium.dll`) |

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
- Los comprimidos grandes se borran de `vendor/cache` tras instalarlos; `-KeepCache` los
  conserva y `-Force` fuerza una nueva descarga.
