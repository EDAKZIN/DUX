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
| onnxruntime | 1.31.0 | MIT | `vendor/bin/onnxruntime.dll`, `vendor/bin/onnxruntime_providers_shared.dll` | [microsoft/onnxruntime](https://github.com/microsoft/onnxruntime/releases/tag/v1.31.0) (asset `onnxruntime-win-x64-1.31.0.zip`, ruta interna `lib/onnxruntime.dll`) |
| isnet-general-use | rembg v0.0.0 | MIT (rembg) / Apache-2.0 (IS-Net) | `vendor/models/isnet-general-use.onnx` | [danielgatis/rembg](https://github.com/danielgatis/rembg/releases/tag/v0.0.0) (asset `isnet-general-use.onnx`, MD5 `fc16ebd8b0c10d971d3513d564d01e29`) |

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
- **onnxruntime**: `onnxruntime-win-x64-1.31.0.zip` oficial (SHA-256 del zip
  `3958d8a44984160692c1b4ffd0de3cb48f8c39f9d34bb31e433db06e30b82195`). Se extraen
  `lib/onnxruntime.dll` (17 253 176 bytes, SHA-256
  `0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c`),
  `lib/onnxruntime_providers_shared.dll` (SHA-256
  `e45d471ea2a842b268c51291b96d53568b0dae10807f43d1fb7dc0eb84e83723`), `LICENSE` y
  `ThirdPartyNotices.txt` (copiados como `onnxruntime.LICENSE.txt` y
  `onnxruntime.ThirdPartyNotices.txt`). La licencia de ONNX Runtime es MIT; el binario
  incluye componentes de terceros que se detallan en `ThirdPartyNotices.txt`. Se carga en
  tiempo de ejecucion con `ort` (`load-dynamic`) desde `vendor/bin/onnxruntime.dll`
  resuelto con `dux_core::sidecars`; el build no descarga ni enlaza el runtime. El crate
  `ort = 2.0.0-rc.15` es MIT OR Apache-2.0 y solo anade dependencias nuevas al lock
  (`ndarray`, `ort-sys`, `portable-atomic`, `portable-atomic-util`, `tracing`,
  `tracing-core`); no actualiza ninguna existente. El ejecutable no embebe el runtime ni el
  modelo: el build no descarga nada y el peso queda en `vendor/`.
- **isnet-general-use**: modelo IS-Net de uso general (entrada 1024x1024) de la release
  `v0.0.0` de rembg. SHA-256 `60920e99c45464f2ba57bee2ad08c919a52bbf852739e96947fbb4358c0d964a`,
  MD5 `fc16ebd8b0c10d971d3513d564d01e29` (coincide con el de rembg), 178 648 008 bytes.
  La licencia de rembg es MIT (Copyright (c) 2020 Daniel Gatis); los pesos IS-Net vienen
  del repositorio `xuebinqin/DIS` (Apache-2.0). Se guarda en `vendor/models` (en
  desarrollo) o en `models` junto al ejecutable instalado, carpeta hermana de la de
  sidecars. Ver `vendor/models/LEEME.md`. El modelo y el runtime estan dados de alta en
  `resources/sidecars.json` y los descarga `scripts/fetch-deps.ps1` en `vendor/models` y
  `vendor/bin`.
- Los comprimidos grandes se borran de `vendor/cache` tras instalarlos; `-KeepCache` los
  conserva y `-Force` fuerza una nueva descarga.
