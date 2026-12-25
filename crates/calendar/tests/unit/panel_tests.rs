use super::*;
use chrono::Weekday;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dux-calendar-panel-{name}-{nanos}-{seq}"));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn panel(name: &str) -> (CalendarPanel, TempDir) {
    let dir = TempDir::new(name);
    let store = CalendarStore::open(dir.file("calendar.json"));
    (CalendarPanel::new(store), dir)
}

fn dt(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(year, month, day)
        .unwrap()
        .and_hms_opt(hour, minute, 0)
        .unwrap()
}

fn ms(datetime: NaiveDateTime) -> i64 {
    local_to_ms(datetime)
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).unwrap()
}

#[test]
fn febrero_bisiesto_2028_tiene_29_dias() {
    let grid = month_grid(2028, 2);
    assert_eq!(grid.len(), 35);
    assert!(date(2028, 2, 1).weekday() == Weekday::Tue);
    assert_eq!(grid[0].date, date(2028, 1, 31));
    assert!(!grid[0].in_month);
    assert_eq!(grid[1].date, date(2028, 2, 1));
    assert!(grid[1].in_month);
    assert_eq!(grid[29].date, date(2028, 2, 29));
    assert!(grid[29].in_month);
    assert_eq!(grid[30].date, date(2028, 3, 1));
    assert!(!grid[30].in_month);
    assert_eq!(grid[34].date, date(2028, 3, 5));
    let in_month: Vec<NaiveDate> = grid
        .iter()
        .filter(|day| day.in_month)
        .map(|day| day.date)
        .collect();
    assert_eq!(in_month.len(), 29);
    assert_eq!(in_month.first(), Some(&date(2028, 2, 1)));
    assert_eq!(in_month.last(), Some(&date(2028, 2, 29)));
}

#[test]
fn febrero_no_bisiesto_de_2026_empieza_en_domingo() {
    let grid = month_grid(2026, 2);
    assert_eq!(grid.len(), 35);
    assert!(date(2026, 2, 1).weekday() == Weekday::Sun);
    // La primera fila arranca el lunes 26 de enero y el domingo 1 abre la última columna.
    assert_eq!(grid[0].date, date(2026, 1, 26));
    assert_eq!(grid[6].date, date(2026, 2, 1));
    assert!(grid[6].in_month);
    assert_eq!(grid[6].date.weekday(), Weekday::Sun);
    assert_eq!(grid.iter().filter(|day| day.in_month).count(), 28);
}

#[test]
fn mes_que_empieza_en_domingo_ocupa_seis_filas() {
    // Noviembre de 2026 empieza en domingo y tiene 30 días.
    let grid = month_grid(2026, 11);
    assert_eq!(grid.len(), 42);
    assert_eq!(grid[0].date, date(2026, 10, 26));
    assert!(!grid[0].in_month);
    assert_eq!(grid[6].date, date(2026, 11, 1));
    assert!(grid[6].in_month);
    assert_eq!(grid[6].date.weekday(), Weekday::Sun);
    assert_eq!(grid[41].date, date(2026, 12, 6));
    assert!(!grid[41].in_month);
    let in_month: Vec<NaiveDate> = grid
        .iter()
        .filter(|day| day.in_month)
        .map(|day| day.date)
        .collect();
    assert_eq!(in_month.len(), 30);
    assert_eq!(in_month[0], date(2026, 11, 1));
    assert_eq!(in_month[29], date(2026, 11, 30));
}

#[test]
fn mes_que_empieza_en_lunes_no_baja_de_cinco_filas() {
    // Febrero de 2027 empieza en lunes y tiene 28 días: 4 semanas reales, 5 filas mínimas.
    let grid = month_grid(2027, 2);
    assert_eq!(grid.len(), 35);
    assert_eq!(grid[0].date, date(2027, 2, 1));
    assert!(grid[0].in_month);
    assert_eq!(grid[27].date, date(2027, 2, 28));
    assert_eq!(grid[28].date, date(2027, 3, 1));
    assert!(!grid[28].in_month);
    assert_eq!(grid.iter().filter(|day| day.in_month).count(), 28);
    // Diciembre de 2026 empieza en martes: 35 celdas. Agosto de 2026 (sábado): 42.
    assert_eq!(month_grid(2026, 12).len(), 35);
    assert_eq!(month_grid(2026, 8).len(), 42);
}

#[test]
fn month_grid_invalido_devuelve_vacio() {
    assert!(month_grid(2026, 0).is_empty());
    assert!(month_grid(2026, 13).is_empty());
    assert_eq!(month_grid(2026, 4).len(), 35);
}

#[test]
fn shift_month_cruza_anios() {
    assert_eq!(shift_month(2026, 12, 1), (2027, 1));
    assert_eq!(shift_month(2026, 1, -1), (2025, 12));
    assert_eq!(shift_month(2026, 6, -6), (2025, 12));
    assert_eq!(shift_month(2026, 6, -18), (2024, 12));
    assert_eq!(shift_month(2026, 3, 0), (2026, 3));
    assert_eq!(shift_month(2026, 12, 13), (2028, 1));
    assert_eq!(shift_month(2026, 5, -17), (2024, 12));
}

#[test]
fn formato_y_parseo_de_fecha_del_editor() {
    let value = dt(2026, 12, 24, 17, 5);
    assert_eq!(format_local_datetime(value), "2026-12-24 17:05");
    assert_eq!(parse_local_datetime("2026-12-24 17:05"), Some(value));
    assert_eq!(
        parse_local_datetime("  2026-01-05 09:00  "),
        Some(dt(2026, 1, 5, 9, 0))
    );
    assert_eq!(parse_local_datetime("2026-12-24"), None);
    assert_eq!(parse_local_datetime("24/12/2026 17:05"), None);
    assert_eq!(parse_local_datetime("2026-02-30 10:00"), None);
    assert_eq!(parse_local_datetime("2026-12-24 25:00"), None);
    assert_eq!(parse_local_datetime(""), None);
}

#[test]
fn seleccion_cambia_de_mes_y_ajusta_el_dia() {
    let (mut panel, _dir) = panel("seleccion");
    panel.select_day(date(2027, 1, 15));
    assert_eq!(panel.selected_day(), date(2027, 1, 15));
    assert_eq!(panel.view_month(), (2027, 1));
    panel.move_month(-1);
    assert_eq!(panel.view_month(), (2026, 12));
    assert_eq!(panel.selected_day(), date(2026, 12, 15));
    panel.move_month(1);
    assert_eq!(panel.view_month(), (2027, 1));
    assert_eq!(panel.selected_day(), date(2027, 1, 15));

    panel.select_day(date(2027, 1, 31));
    panel.move_month(1);
    assert_eq!(panel.view_month(), (2027, 2));
    assert_eq!(panel.selected_day(), date(2027, 2, 28));
    panel.move_month(1);
    assert_eq!(panel.selected_day(), date(2027, 3, 28));
}

#[test]
fn alta_natural_con_titulo_y_hora() {
    let (mut panel, _dir) = panel("alta-hora");
    let now = dt(2026, 12, 24, 15, 30);
    let event = panel
        .add_from_input_with_now("Cita dentista mañana 17:00", now)
        .unwrap();
    assert_eq!(event.title, "Cita dentista");
    assert!(!event.all_day);
    assert_eq!(event.start, ms(dt(2026, 12, 25, 17, 0)));
    assert_eq!(event.end, ms(dt(2026, 12, 25, 18, 0)));
    assert_eq!(event.description, "");
    assert_eq!(event.reminder_minutes_before, None);
    assert_eq!(panel.store().len(), 1);
    assert_eq!(panel.selected_day(), date(2026, 12, 25));
    assert_eq!(panel.view_month(), (2026, 12));
}

#[test]
fn alta_natural_variantes_de_titulo() {
    let (mut panel, _dir) = panel("alta-variantes");
    let now = dt(2026, 12, 24, 15, 30);

    let meeting = panel
        .add_from_input_with_now("reunión 25/12 10:00", now)
        .unwrap();
    assert_eq!(meeting.title, "reunión");
    assert!(!meeting.all_day);
    assert_eq!(meeting.start, ms(dt(2026, 12, 25, 10, 0)));
    assert_eq!(meeting.end, ms(dt(2026, 12, 25, 11, 0)));

    let long = panel
        .add_from_input_with_now("Dentista 25 de diciembre a las 9:00", now)
        .unwrap();
    assert_eq!(long.title, "Dentista");
    assert_eq!(long.start, ms(dt(2026, 12, 25, 9, 0)));

    // Hora sin fecha: hoy si aún no ha pasado.
    let today = panel
        .add_from_input_with_now("Cita a las 17:00", now)
        .unwrap();
    assert_eq!(today.title, "Cita");
    assert_eq!(today.start, ms(dt(2026, 12, 24, 17, 0)));

    let soon = panel
        .add_from_input_with_now("Reunión en 2 horas", now)
        .unwrap();
    assert_eq!(soon.title, "Reunión");
    assert_eq!(soon.start, ms(dt(2026, 12, 24, 17, 30)));
    assert_eq!(soon.end, ms(dt(2026, 12, 24, 18, 30)));

    let spaced = panel
        .add_from_input_with_now("Cita   dentista   mañana   17:00", now)
        .unwrap();
    assert_eq!(spaced.title, "Cita   dentista");
    assert_eq!(panel.store().len(), 5);
}

#[test]
fn alta_natural_sin_hora_es_todo_el_dia() {
    let (mut panel, _dir) = panel("alta-dia");
    let now = dt(2026, 12, 24, 15, 30);
    let event = panel
        .add_from_input_with_now("Dentista 25 de diciembre", now)
        .unwrap();
    assert_eq!(event.title, "Dentista");
    assert!(event.all_day);
    assert_eq!(event.start, ms(dt(2026, 12, 25, 0, 0)));
    assert_eq!(event.end, ms(dt(2026, 12, 26, 0, 0)));
    assert_eq!(panel.selected_day(), date(2026, 12, 25));

    // Texto que es solo fecha: el título es el texto completo.
    let only = panel.add_from_input_with_now("mañana", now).unwrap();
    assert_eq!(only.title, "mañana");
    assert!(only.all_day);
    assert_eq!(only.start, ms(dt(2026, 12, 25, 0, 0)));
    assert_eq!(only.end, ms(dt(2026, 12, 26, 0, 0)));

    // "medianoche" también resuelve a medianoche: todo el día.
    let midnight = panel
        .add_from_input_with_now("Cierre mañana medianoche", now)
        .unwrap();
    assert_eq!(midnight.title, "Cierre");
    assert!(midnight.all_day);
    assert_eq!(midnight.start, ms(dt(2026, 12, 25, 0, 0)));
}

#[test]
fn alta_natural_errores_suaves() {
    let (mut panel, _dir) = panel("alta-errores");
    let now = dt(2026, 12, 24, 15, 30);
    assert_eq!(panel.add_from_input_with_now("", now), Err(AddError::Empty));
    assert_eq!(
        panel.add_from_input_with_now("   ", now),
        Err(AddError::Empty)
    );
    assert_eq!(
        panel.add_from_input_with_now("hola", now),
        Err(AddError::NotUnderstood)
    );
    assert_eq!(
        panel.add_from_input_with_now("Comprar pan 2", now),
        Err(AddError::NotUnderstood)
    );
    assert_eq!(
        panel.add_from_input_with_now("31/02 10:00", now),
        Err(AddError::NotUnderstood)
    );
    assert_eq!(AddError::Empty.message_key(), "calendar.empty_input");
    assert_eq!(
        AddError::NotUnderstood.message_key(),
        "calendar.parse_error"
    );
    assert_eq!(
        AddError::Save("x".into()).message_key(),
        "calendar.save_error"
    );
    assert!(panel.store().is_empty());
}

#[test]
fn alta_navega_al_mes_del_evento() {
    let (mut panel, _dir) = panel("alta-mes");
    panel.select_day(date(2026, 12, 24));
    let now = dt(2026, 12, 24, 15, 30);
    let event = panel
        .add_from_input_with_now("Entrega 15/03/2027 09:00", now)
        .unwrap();
    assert_eq!(event.start, ms(dt(2027, 3, 15, 9, 0)));
    assert_eq!(panel.selected_day(), date(2027, 3, 15));
    assert_eq!(panel.view_month(), (2027, 3));
}

#[test]
fn alta_con_guardado_fallido_devuelve_error() {
    let dir = TempDir::new("alta-fallo");
    // El archivo es un directorio: la carga falla y guardar también.
    let path = dir.file("calendar.json");
    fs::create_dir(&path).unwrap();
    let mut panel = CalendarPanel::new(CalendarStore::open(&path));
    assert!(matches!(
        panel.add_from_input_with_now("Cita mañana 17:00", dt(2026, 12, 24, 15, 30)),
        Err(AddError::Save(_))
    ));
    assert!(panel.store().is_empty());
}

#[test]
fn teclado_en_caja_rapida_crea_y_limpia() {
    let (mut panel, _dir) = panel("teclado-rapida");
    assert!(panel.focus_quick());
    assert!(!panel.focus_quick());
    assert!(panel.paste("Cita mañana 17:00"));
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.store().len(), 1);
    let event = panel.store().list()[0].clone();
    assert_eq!(event.title, "Cita");
    assert!(!event.all_day);
    assert_eq!(panel.selected_day(), ms_to_local(event.start).date());
    assert!(panel.quick.edit.is_empty());
    assert_eq!(panel.quick_error, None);
    assert_eq!(panel.copy(), None);

    // Texto no entendido: error suave, se conserva el texto y no se crea nada.
    assert!(panel.paste("hola"));
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.store().len(), 1);
    assert_eq!(panel.quick_error, Some("calendar.parse_error"));
    assert_eq!(panel.quick.edit.text(), "hola");
    // Editar limpia el error; Escape quita el foco.
    assert!(panel.key(VK_BACK, false, false));
    assert_eq!(panel.quick_error, None);
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.focus, None);
    assert!(!panel.char_input('x'));
}

#[test]
fn teclas_sin_foco_navegan_por_dias_y_meses() {
    let (mut panel, _dir) = panel("teclado-idle");
    panel.select_day(date(2026, 12, 24));
    assert!(panel.key(VK_RIGHT, false, false));
    assert_eq!(panel.selected_day(), date(2026, 12, 25));
    assert!(panel.key(VK_DOWN, false, false));
    assert_eq!(panel.selected_day(), date(2027, 1, 1));
    assert_eq!(panel.view_month(), (2027, 1));
    assert!(panel.key(VK_LEFT, false, false));
    assert!(panel.key(VK_UP, false, false));
    assert_eq!(panel.selected_day(), date(2026, 12, 24));
    assert!(panel.key(VK_NEXT, false, false));
    assert_eq!(panel.view_month(), (2027, 1));
    assert_eq!(panel.selected_day(), date(2027, 1, 24));
    assert!(panel.key(VK_PRIOR, false, false));
    assert_eq!(panel.view_month(), (2026, 12));
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, Some(Focus::Quick));
    // Con foco en un campo, las flechas no cambian el día.
    assert!(!panel.key(VK_RIGHT, false, false));
    assert_eq!(panel.selected_day(), date(2026, 12, 24));
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, None);
    // Home vuelve a hoy.
    panel.select_day(date(2020, 1, 1));
    assert!(panel.key(VK_HOME, false, false));
    assert_eq!(panel.selected_day(), Local::now().date_naive());
}

#[test]
fn editar_evento_y_guardar() {
    let (mut panel, _dir) = panel("editar");
    let original = panel
        .store
        .add({
            let mut event = CalendarEvent::new(
                "Viejo",
                ms(dt(2026, 12, 24, 10, 0)),
                ms(dt(2026, 12, 24, 11, 0)),
            );
            event.rrule = Some("FREQ=WEEKLY;COUNT=3".into());
            event
        })
        .unwrap();
    assert!(!panel.edit_event("no-existe"));
    assert!(panel.editing().is_none());
    assert!(panel.edit_event(&original.id));
    assert_eq!(panel.editing(), Some(original.id.as_str()));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));

    panel.set_edit_field(EditField::Title, "Nuevo título");
    panel.set_edit_field(EditField::Start, "2026-12-24 09:30");
    panel.set_edit_field(EditField::End, "2026-12-24 10:45");
    panel.set_edit_field(EditField::Location, "Sala 1");
    panel.set_edit_field(EditField::Description, "Traer notas");
    panel.set_edit_field(EditField::Reminder, "15");
    assert!(panel.save_edit());
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.focus, None);

    let saved = panel.store().get(&original.id).unwrap();
    assert_eq!(saved.title, "Nuevo título");
    assert_eq!(saved.location, "Sala 1");
    assert_eq!(saved.description, "Traer notas");
    assert_eq!(saved.start, ms(dt(2026, 12, 24, 9, 30)));
    assert_eq!(saved.end, ms(dt(2026, 12, 24, 10, 45)));
    assert_eq!(saved.reminder_minutes_before, Some(15));
    assert!(!saved.all_day);
    // La recurrencia y el origen se conservan.
    assert_eq!(saved.rrule, original.rrule);
    assert_eq!(saved.source, original.source);
    assert_eq!(panel.store().len(), 1);

    // Recordatorio vacío lo quita.
    assert!(panel.edit_event(&original.id));
    panel.set_edit_field(EditField::Reminder, "");
    assert!(panel.save_edit());
    assert_eq!(
        panel
            .store()
            .get(&original.id)
            .unwrap()
            .reminder_minutes_before,
        None
    );
}

#[test]
fn editar_todo_el_dia_normaliza_a_medianoche() {
    let (mut panel, _dir) = panel("editar-dia");
    let event = panel
        .store
        .add(CalendarEvent::new(
            "Cita",
            ms(dt(2026, 12, 24, 10, 0)),
            ms(dt(2026, 12, 24, 11, 0)),
        ))
        .unwrap();
    assert!(panel.edit_event(&event.id));
    assert!(!panel.edit.as_ref().unwrap().all_day);
    panel.toggle_edit_all_day();
    assert!(panel.edit.as_ref().unwrap().all_day);
    // Mismo día: un día completo.
    panel.set_edit_field(EditField::Start, "2026-12-24 09:30");
    panel.set_edit_field(EditField::End, "2026-12-24 12:00");
    assert!(panel.save_edit());
    let saved = panel.store().get(&event.id).unwrap().clone();
    assert!(saved.all_day);
    assert_eq!(saved.start, ms(dt(2026, 12, 24, 0, 0)));
    assert_eq!(saved.end, ms(dt(2026, 12, 25, 0, 0)));

    // Varios días: el fin exclusivo cae a medianoche de la fecha de fin.
    assert!(panel.edit_event(&event.id));
    panel.set_edit_field(EditField::Start, "2026-12-24 08:00");
    panel.set_edit_field(EditField::End, "2026-12-26 08:00");
    assert!(panel.save_edit());
    let saved = panel.store().get(&event.id).unwrap().clone();
    assert_eq!(saved.start, ms(dt(2026, 12, 24, 0, 0)));
    assert_eq!(saved.end, ms(dt(2026, 12, 26, 0, 0)));

    // Volver a desactivarlo conserva las horas escritas.
    assert!(panel.edit_event(&event.id));
    panel.toggle_edit_all_day();
    panel.set_edit_field(EditField::Start, "2026-12-24 09:00");
    panel.set_edit_field(EditField::End, "2026-12-24 10:00");
    assert!(panel.save_edit());
    let saved = panel.store().get(&event.id).unwrap().clone();
    assert!(!saved.all_day);
    assert_eq!(saved.start, ms(dt(2026, 12, 24, 9, 0)));
    assert_eq!(saved.end, ms(dt(2026, 12, 24, 10, 0)));
}

#[test]
fn editor_valida_campos_y_no_guarda_si_falla() {
    let (mut panel, _dir) = panel("editar-validacion");
    let event = panel
        .store
        .add(CalendarEvent::new(
            "Original",
            ms(dt(2026, 12, 24, 10, 0)),
            ms(dt(2026, 12, 24, 11, 0)),
        ))
        .unwrap();
    assert!(panel.edit_event(&event.id));

    panel.set_edit_field(EditField::Title, "   ");
    assert!(!panel.save_edit());
    assert_eq!(panel.editing(), Some(event.id.as_str()));
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.title").as_str())
    );

    panel.set_edit_field(EditField::Title, "Válido");
    panel.set_edit_field(EditField::Start, "24/12/2026 10:00");
    assert!(!panel.save_edit());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.datetime").as_str())
    );

    panel.set_edit_field(EditField::Start, "2026-12-24 10:00");
    panel.set_edit_field(EditField::End, "2026-12-24 09:00");
    assert!(!panel.save_edit());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.range").as_str())
    );

    panel.set_edit_field(EditField::End, "2026-12-24 11:00");
    panel.set_edit_field(EditField::Reminder, "-5");
    assert!(!panel.save_edit());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.reminder").as_str())
    );

    // El almacén sigue intacto tras los intentos fallidos.
    let stored = panel.store().get(&event.id).unwrap();
    assert_eq!(stored.title, "Original");
    assert_eq!(stored.start, ms(dt(2026, 12, 24, 10, 0)));

    // Corregir y guardar limpia el error.
    panel.set_edit_field(EditField::Reminder, "0");
    assert!(panel.save_edit());
    let stored = panel.store().get(&event.id).unwrap();
    assert_eq!(stored.title, "Válido");
    assert_eq!(stored.reminder_minutes_before, Some(0));
}

#[test]
fn eliminar_desde_edicion_pide_dos_clics() {
    let (mut panel, _dir) = panel("eliminar-edicion");
    let event = panel
        .store
        .add(CalendarEvent::new(
            "Borrar",
            ms(dt(2026, 12, 24, 10, 0)),
            ms(dt(2026, 12, 24, 11, 0)),
        ))
        .unwrap();
    assert!(!panel.request_delete_edit());
    assert!(panel.edit_event(&event.id));
    assert!(!panel.request_delete_edit());
    assert_eq!(panel.store().len(), 1);
    assert!(panel.edit.as_ref().unwrap().confirm_delete);
    assert_eq!(panel.editing(), Some(event.id.as_str()));

    // Editar un campo invalida la confirmación pendiente.
    panel.set_edit_field(EditField::Title, "Borrar ya");
    assert!(!panel.edit.as_ref().unwrap().confirm_delete);
    assert!(!panel.request_delete_edit());
    assert_eq!(panel.store().len(), 1);

    assert!(panel.request_delete_edit());
    assert_eq!(panel.store().len(), 0);
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.focus, None);
}

#[test]
fn edicion_teclado_tab_y_atajos() {
    let (mut panel, _dir) = panel("editar-teclado");
    let event = panel
        .store
        .add(CalendarEvent::new(
            "Hola",
            ms(dt(2026, 12, 24, 10, 0)),
            ms(dt(2026, 12, 24, 11, 0)),
        ))
        .unwrap();
    assert!(panel.edit_event(&event.id));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert!(panel.char_input('!'));
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Hola!");
    assert!(panel.key(VK_LEFT, false, false));
    assert!(panel.char_input(' '));
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Hola !");

    // Ctrl+A + copiar + pegar sobre la selección.
    assert!(panel.key(VK_A, true, false));
    assert_eq!(panel.copy().as_deref(), Some("Hola !"));
    assert!(panel.paste("Cita"));
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cita");
    // Deshacer y rehacer.
    assert!(panel.key(VK_Z, true, false));
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Hola !");
    assert!(panel.key(VK_Z, true, true));
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cita");
    // Sin nada que rehacer, Ctrl+Y no cambia el texto.
    assert!(!panel.key(VK_Y, true, false));
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cita");

    // Tab recorre los campos y Mayús+Tab vuelve atrás.
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Start)));
    assert!(panel.key(VK_TAB, false, true));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert!(panel.key(VK_TAB, false, true));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Description)));

    // Enter guarda.
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.store().get(&event.id).unwrap().title, "Cita");

    // Escape descarta los cambios.
    assert!(panel.edit_event(&event.id));
    assert!(panel.char_input('x'));
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.store().get(&event.id).unwrap().title, "Cita");
}

#[test]
fn ocurrencias_del_dia_incluyen_recurrentes() {
    let (mut panel, _dir) = panel("ocurrencias");
    let weekly = panel
        .store
        .add({
            let mut event = CalendarEvent::new(
                "Semanal",
                ms(dt(2026, 3, 2, 8, 0)),
                ms(dt(2026, 3, 2, 9, 0)),
            );
            event.rrule = Some("FREQ=WEEKLY;COUNT=3".into());
            event
        })
        .unwrap();
    let start = ms(dt(2026, 12, 24, 0, 0));
    let mut trip = CalendarEvent::new("Viaje", start, ms(dt(2026, 12, 26, 0, 0)));
    trip.all_day = true;
    let trip = panel.store.add(trip).unwrap();

    // Lunes 9 de marzo: segunda ocurrencia semanal.
    let monday = panel.occurrences_on_day(date(2026, 3, 9));
    assert_eq!(monday.len(), 1);
    assert_eq!(monday[0].event_id, weekly.id);
    assert_eq!(monday[0].start, ms(dt(2026, 3, 9, 8, 0)));
    assert!(panel.occurrences_on_day(date(2026, 3, 10)).is_empty());

    // El viaje de todo el día toca 24 y 25, pero no 26 (fin exclusivo).
    let day24 = panel.occurrences_on_day(date(2026, 12, 24));
    assert_eq!(day24.len(), 1);
    assert_eq!(day24[0].event_id, trip.id);
    assert!(day24[0].all_day);
    assert_eq!(panel.occurrences_on_day(date(2026, 12, 25)).len(), 1);
    assert!(panel.occurrences_on_day(date(2026, 12, 26)).is_empty());
}

#[test]
fn resumen_para_copiar() {
    let (mut panel, _dir) = panel("resumen");
    let timed = CalendarEvent::new(
        "Cita",
        ms(dt(2026, 12, 24, 17, 0)),
        ms(dt(2026, 12, 24, 18, 0)),
    );
    let mut all_day = CalendarEvent::new(
        "Festivo",
        ms(dt(2026, 12, 25, 0, 0)),
        ms(dt(2026, 12, 26, 0, 0)),
    );
    all_day.all_day = true;
    panel.store.add(timed.clone()).unwrap();
    panel.store.add(all_day.clone()).unwrap();
    let timed_occ = Occurrence {
        event_id: timed.id.clone(),
        start: timed.start,
        end: timed.end,
        all_day: false,
    };
    assert_eq!(panel.event_summary(&timed_occ), "2026-12-24 17:00 - Cita");
    let all_day_occ = Occurrence {
        event_id: all_day.id.clone(),
        start: all_day.start,
        end: all_day.end,
        all_day: true,
    };
    assert_eq!(
        panel.event_summary(&all_day_occ),
        format!("2026-12-25 {} - Festivo", i18n::t("calendar.all_day"))
    );
}

#[test]
fn is_typing_y_editor_cabe_en_la_isla() {
    let (mut panel, _dir) = panel("typing");
    // Sin foco no hay campo de texto activo.
    assert!(!panel.is_typing());
    assert!(panel.focus_quick());
    assert!(panel.is_typing());
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(!panel.is_typing());

    // La tarjeta de edicion compacta cabe en el area de la isla (676x318).
    for has_error in [false, true] {
        let metrics = EditMetrics::for_height(true, 318.0, has_error);
        assert!(metrics.card_height(has_error) <= 318.0 - 8.0);
    }
    // En ventana se conservan las medidas originales.
    assert_eq!(EditMetrics::full().card_height(false), 377.0);
    assert_eq!(EditMetrics::full().card_height(true), 395.0);

    // Abrir la edicion enfoca un campo de texto; Escape cierra y suelta el foco.
    let event = panel
        .store
        .add(CalendarEvent::new(
            "Cita",
            ms(dt(2026, 12, 24, 10, 0)),
            ms(dt(2026, 12, 24, 11, 0)),
        ))
        .unwrap();
    assert!(panel.edit_event(&event.id));
    assert!(panel.is_typing());
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(!panel.is_typing());
}
