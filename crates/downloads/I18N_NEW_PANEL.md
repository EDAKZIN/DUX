# Claves i18n nuevas del panel — dux-downloads

Formato: `clave = Texto español | English text`. Integrar en `crates/core/locales/{es,en}.txt`.
Las claves `downloads.state.*`, `downloads.format.*` y `downloads.untitled` ya existen en los
catálogos (ver `I18N_NEW.md`).

Nuevas:

downloads.title = Descargas | Downloads
downloads.subtitle = Analiza enlaces y gestiona tus descargas | Analyze links and manage your downloads
downloads.url_hint = Pega o escribe una URL (https://...) | Paste or type a URL (https://...)
downloads.analyze = Analizar | Analyze
downloads.probing = Analizando… | Analyzing…
downloads.error.empty_url = Escribe una URL para analizar | Enter a URL to analyze
downloads.error.no_formats = No se encontraron formatos para este enlace | No formats found for this link
downloads.probe_failed = No se pudo analizar el enlace | Could not analyze the link
downloads.formats_title = Formatos | Formats
downloads.formats_found = Formatos encontrados | Formats found
downloads.download = Descargar | Download
downloads.list_title = Descargas e historial | Downloads and history
downloads.clear_history = Limpiar historial | Clear history
downloads.empty = Sin descargas todavía | No downloads yet
downloads.section.history = Historial | History
downloads.action.pause = Pausar | Pause
downloads.action.resume = Reanudar | Resume
downloads.action.cancel = Cancelar | Cancel
downloads.action.retry = Reintentar | Retry
downloads.action.remove = Eliminar | Remove
downloads.action.open = Abrir carpeta | Open folder

Notas:
- `downloads.probe_failed` se concatena con el mensaje de error del motor (`probe_cancellable`).
- El chip de estado de cada descarga usa `downloads.state.<estado>`; la etiqueta del formato
  viene del propio `DownloadFormat::label` y los errores de backend de `DownloadEntry::error`.
