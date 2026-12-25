# Claves i18n de Downloads (carril E)

Formato: `clave = español | english`. Prefijo `downloads.`. No se han editado los locales del
núcleo; el agente principal debe integrar estas claves en `crates/core/locales/{es,en}.txt`.

## Estados de descarga (`DownloadState::as_str` como sufijo)

- `downloads.state.queued = En cola | Queued`
- `downloads.state.running = Descargando | Downloading`
- `downloads.state.paused = En pausa | Paused`
- `downloads.state.completed = Completada | Completed`
- `downloads.state.failed = Fallida | Failed`
- `downloads.state.cancelled = Cancelada | Cancelled`

## Etiquetas fijas de formatos y títulos

- `downloads.format.file = Archivo | File`
- `downloads.format.gallery = Galería de imágenes | Image gallery`
- `downloads.format.hls = Vídeo HLS | HLS video`
- `downloads.format.video = Vídeo | Video`
- `downloads.untitled = Descarga | Download`

Notas:

- `downloads.format.file` es la etiqueta del formato que devuelve el backend directo.
- `downloads.format.gallery` es la etiqueta del formato de gallery-dl.
- `downloads.format.hls` es la etiqueta del formato único de una lista de medios HLS; las
  variantes de una lista maestra usan etiquetas invariantes como `1080p` o `4500 kbps`.
- `downloads.format.video` es la etiqueta de un formato de vídeo de yt-dlp sin altura conocida.
- `downloads.untitled` es el título de reserva cuando la URL no aporta nombre.
- Los mensajes de error de los backends (`downloads.error.*` si se desean traducir más adelante)
  son textos técnicos en español devueltos en `DownloadError`/`DownloadEntry.error`.
