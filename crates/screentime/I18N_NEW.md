# Claves i18n nuevas — dux-screentime

Integrar en `crates/core/locales/es.txt` y `en.txt`.

| Clave | es | en |
|---|---|---|
| `screentime.unknown_app` | Desconocida | Unknown |

Notas:
- `screentime.unknown_app` es para la UI cuando la app en primer plano no tiene nombre (el servicio no la usa).
- La lógica no requiere más textos; los resúmenes usan la clave de proceso normalizada (minúsculas, sin `.exe`).
