# Claves i18n nuevas - música (panel)

Integrar en `crates/core/locales/es.txt` y `en.txt`.

## Panel

music.title = Música | Music
music.subtitle = Controla la reproducción del sistema | Control system playback
music.nothing = No hay nada reproduciéndose | Nothing playing
music.nothing_hint = Reproduce algo en cualquier app y aparecerá aquí | Play something in any app and it will show here
music.unknown_title = Sin título | Untitled
music.unknown_artist = Artista desconocido | Unknown artist
music.unknown_album = Álbum desconocido | Unknown album

## Etiquetas de botones (no se dibujan; los botones son iconos)

music.previous = Anterior | Previous
music.play = Reproducir | Play
music.pause = Pausar | Pause
music.next = Siguiente | Next

Notas:
- `music.subtitle` es el subtítulo muted de la cabecera.
- `music.unknown_title`, `music.unknown_artist` y `music.unknown_album` se usan cuando hay sesión pero el campo correspondiente viene vacío.
- `music.previous/play/pause/next` quedan reservadas para accesibilidad o tooltips de la app; el panel no las dibuja.
- `--:--` (duración desconocida) y los tiempos `m:ss` / `h:mm:ss` no usan claves.
