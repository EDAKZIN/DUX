# Claves i18n nuevas de Ajustes (las añade el agente principal en crates/core/locales)

Formato: `clave = Texto español | English text`

Ya existen en `crates/core/locales` y se usan aquí: `settings.title`, `settings.language`.

Nuevas:
settings.general = General | General
settings.island = Isla | Island
settings.general.hint = Idioma, inicio con Windows y bandeja del sistema. | Language, start with Windows and system tray.
settings.clock_format = Formato de hora | Time format
settings.clock_24h = 24 horas | 24-hour
settings.clock_12h = 12 horas | 12-hour
settings.language.es = Español | Spanish
settings.language.en = English | English
settings.start_with_windows = Iniciar con Windows | Start with Windows
settings.start_with_windows.hint = Abre DUX al iniciar sesión. | Open DUX at sign-in.
settings.tray_icon = Icono en la bandeja | Tray icon
settings.tray_icon.hint = Muestra DUX junto al reloj del sistema. | Show DUX next to the system clock.
settings.island.hint = Aspecto y comportamiento de la isla. | Look and behavior of the island.
settings.show_clock = Mostrar reloj | Show clock
settings.hide_fullscreen = Ocultar en pantalla completa | Hide in full screen
settings.hide_fullscreen.hint = Oculta la isla cuando una app llena la pantalla. | Hide the island when an app fills the screen.
settings.shrink = Reducir con ventanas maximizadas | Shrink over maximized windows
settings.shrink.hint = Reduce la isla si una ventana tapa la parte superior. | Shrink the island when a window covers the top.
settings.saved_hint = Los cambios se guardan en config.toml | Changes are saved to config.toml

Notas:
- `settings.title` se usa como subtítulo de la barra lateral y `settings.language` como título de la fila de idioma.
- Los textos de descripción (`*.hint`) se dibujan en una sola línea con recorte; conviene mantenerlos cortos.
- El resto de claves de `locales` no se usa en esta vista.
