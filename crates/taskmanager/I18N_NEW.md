# Claves i18n nuevas — dux-taskmanager

Integrar en `crates/core/locales/es.txt` y `en.txt`.

| Clave | es | en |
|---|---|---|
| `taskmanager.title` | Administrador de tareas | Task Manager |
| `taskmanager.error.protected_process` | No se puede terminar un proceso del sistema | Cannot terminate a system process |
| `taskmanager.error.self_process` | No se puede terminar el propio proceso de DUX | Cannot terminate DUX's own process |
| `taskmanager.error.access_denied` | Acceso denegado al terminar el proceso | Access denied while terminating the process |
| `taskmanager.error.not_found` | El proceso ya no existe | The process no longer exists |
| `taskmanager.error.terminate_failed` | No se pudo terminar el proceso | Could not terminate the process |

Notas:
- `ProcessSampler::terminate` usa las claves `taskmanager.error.*`; si aún no están en los catálogos usa el texto en español como respaldo y añade `(PID n)`.
- `taskmanager.title` es para la ventana/panel de la UI.
