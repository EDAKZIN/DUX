# Claves i18n nuevas del panel — dux-taskmanager

Formato: `clave = Texto español | English text`. Integrar en `crates/core/locales/{es,en}.txt`.
Las claves `taskmanager.title` y `taskmanager.error.*` ya existen en los catálogos.

Nuevas:

taskmanager.subtitle = Procesos en ejecución | Running processes
taskmanager.search_hint = Buscar por nombre o PID | Search by name or PID
taskmanager.sort.cpu = CPU | CPU
taskmanager.sort.memory = Memoria | Memory
taskmanager.col.name = Proceso | Process
taskmanager.col.pid = PID | PID
taskmanager.col.cpu = CPU % | CPU %
taskmanager.col.memory = Memoria | Memory
taskmanager.kill = Terminar | End task
taskmanager.confirm_kill = ¿Terminar? | End task?
taskmanager.refresh = Actualizar | Refresh
taskmanager.processes = Procesos | Processes
taskmanager.empty = Sin procesos que coincidan | No matching processes

Notas:
- `taskmanager.error.*` se muestran tal cual las devuelve `ProcessSampler::terminate` (ya traducidas).
- `taskmanager.kill` es la etiqueta normal del botón por fila; `taskmanager.confirm_kill` la del
  primer clic (confirmación de dos clics).
- `taskmanager.sort.cpu` y `taskmanager.sort.memory` ya no se usan: la vista es única y el orden
  es fijo por CPU descendente (no hay claves nuevas que integrar).
