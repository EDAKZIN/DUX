# Claves i18n nuevas del panel de Calendar

Formato: `clave = Texto español | English text`

Las añade el agente principal en `crates/core/locales/{es,en}.txt`. No se usa ninguna clave
`calendar.*` preexistente: todas las de esta vista son nuevas.

## Textos generales

calendar.title = Calendario | Calendar
calendar.subtitle = Vista mensual de tus eventos | Monthly view of your events
calendar.today = Hoy | Today
calendar.new_event = Nuevo evento | New event
calendar.quick_hint = Ej.: Cita dentista mañana 17:00 | E.g. Dentist appointment tomorrow 17:00
calendar.no_events = Sin eventos | No events
calendar.all_day = Todo el día | All day
calendar.edit = Editar evento | Edit event
calendar.save = Guardar | Save
calendar.delete = Eliminar | Delete
calendar.delete_confirm = ¿Eliminar? | Delete?
calendar.field_title = Título | Title
calendar.start = Inicio | Start
calendar.end = Fin | End
calendar.location = Ubicación | Location
calendar.description = Descripción | Description
calendar.reminder = Recordatorio (min) | Reminder (min)

## Errores y avisos

calendar.parse_error = No se entiende la fecha | Could not understand the date
calendar.empty_input = Escribe un evento con fecha u hora | Type an event with a date or time
calendar.save_error = No se pudo guardar el evento | Could not save the event
calendar.error.title = El título no puede estar vacío | The title cannot be empty
calendar.error.datetime = Fecha no válida (AAAA-MM-DD HH:MM) | Invalid date (YYYY-MM-DD HH:MM)
calendar.error.range = El fin no puede ser anterior al inicio | End cannot be before start
calendar.error.reminder = Recordatorio no válido (minutos) | Invalid reminder (minutes)

## Meses (título del mes y etiqueta del día seleccionado)

calendar.month.1 = enero | January
calendar.month.2 = febrero | February
calendar.month.3 = marzo | March
calendar.month.4 = abril | April
calendar.month.5 = mayo | May
calendar.month.6 = junio | June
calendar.month.7 = julio | July
calendar.month.8 = agosto | August
calendar.month.9 = septiembre | September
calendar.month.10 = octubre | October
calendar.month.11 = noviembre | November
calendar.month.12 = diciembre | December

## Días de la semana (cabecera de la cuadrícula y etiqueta del día seleccionado; 0 = lunes)

calendar.weekday.0 = lun | Mon
calendar.weekday.1 = mar | Tue
calendar.weekday.2 = mié | Wed
calendar.weekday.3 = jue | Thu
calendar.weekday.4 = vie | Fri
calendar.weekday.5 = sáb | Sat
calendar.weekday.6 = dom | Sun

## Notas de uso

- `calendar.month.N` se muestra en el título del mes (`diciembre 2026`) y en la cabecera de la
  tarjeta del día seleccionado (`jue 24 diciembre 2026`), en minúscula en español.
- `calendar.quick_hint` y los mensajes de error se dibujan en una sola línea con recorte;
  conviene que no sean largos.
- Los botones `‹`, `›`, `×`, `+` y el botón de abrir ubicación son glifos o iconos Segoe
  MDL2/Fluent (`\u{E787}`, `\u{E76B}`, `\u{E76C}`, `\u{E8C8}`, `\u{E8A7}`): no llevan clave.
- El resumen que copia el botón de copiar de una fila es
  `YYYY-MM-DD HH:MM - Título` o `YYYY-MM-DD <calendar.all_day> - Título`.
- Las claves de las regiones (`calendar.day`, `calendar.event`, `calendar.event.copy`,
  `calendar.event.remove`, `calendar.quick`, `calendar.quick.add`, `calendar.prev`,
  `calendar.next`, `calendar.edit.card`, `calendar.edit.close`, `calendar.edit.field`,
  `calendar.edit.allday`, `calendar.edit.open`, `calendar.edit.delete`, `calendar.edit.save`)
  no son claves i18n.
