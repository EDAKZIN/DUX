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
    assert_eq!(
        format_local_datetime(value, ClockFormat::H24),
        "2026-12-24 17:05"
    );
    assert_eq!(
        format_local_datetime(value, ClockFormat::H12),
        "2026-12-24 5:05 PM"
    );
    assert_eq!(
        format_local_datetime(dt(2026, 12, 24, 0, 5), ClockFormat::H12),
        "2026-12-24 12:05 AM"
    );
    assert_eq!(
        format_local_datetime(dt(2026, 12, 24, 12, 30), ClockFormat::H12),
        "2026-12-24 12:30 PM"
    );
    assert_eq!(parse_local_datetime("2026-12-24 17:05"), Some(value));
    assert_eq!(parse_local_datetime("2026-12-24 5:05 PM"), Some(value));
    assert_eq!(parse_local_datetime("2026-12-24 5:05 pm"), Some(value));
    assert_eq!(
        parse_local_datetime("2026-12-24 12:00 AM"),
        Some(dt(2026, 12, 24, 0, 0))
    );
    assert_eq!(
        parse_local_datetime("2026-12-24 12:30 PM"),
        Some(dt(2026, 12, 24, 12, 30))
    );
    assert_eq!(
        parse_local_datetime("  2026-01-05 09:00  "),
        Some(dt(2026, 1, 5, 9, 0))
    );
    assert_eq!(parse_local_datetime("2026-12-24"), None);
    assert_eq!(parse_local_datetime("24/12/2026 17:05"), None);
    assert_eq!(parse_local_datetime("2026-02-30 10:00"), None);
    assert_eq!(parse_local_datetime("2026-12-24 25:00"), None);
    assert_eq!(parse_local_datetime("2026-12-24 13:00 PM"), None);
    assert_eq!(parse_local_datetime("2026-12-24 5:05 XM"), None);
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
fn nuevo_evento_abre_editor_en_modo_creacion() {
    let (mut panel, _dir) = panel("nuevo-editor");
    panel.select_day(date(2026, 12, 24));
    let now = dt(2026, 12, 24, 15, 30);
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 24), now));
    // Con el editor abierto no se abre otro encima.
    assert!(!panel.new_event_for_day_with_now(date(2026, 12, 25), now));

    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert!(panel.is_typing());
    assert_eq!(panel.editing(), None);
    let edit = panel.edit.as_ref().expect("editor abierto");
    assert!(edit.is_creating());
    assert!(edit.title.edit.is_empty());
    assert_eq!(edit.start.edit.text(), "2026-12-24 16:00");
    assert_eq!(edit.end.edit.text(), "2026-12-24 17:00");
    assert_eq!(edit.reminder.edit.text(), "10");
    assert!(!edit.all_day);
    assert_eq!(edit.rrule, None);
    assert!(edit.location.edit.is_empty());
    assert!(edit.description.edit.is_empty());
    assert!(edit.error.is_none());
    // Sin evento todavía no se puede eliminar y el almacén sigue vacío.
    assert!(!panel.request_delete_edit());
    assert!(!panel.delete_editing());
    assert!(panel.edit.is_some());
    assert!(panel.store().is_empty());
}

#[test]
fn hora_propuesta_al_crear_evento() {
    let (mut panel, _dir) = panel("hora-nuevo");
    // Hoy: siguiente hora en punto.
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 24), dt(2026, 12, 24, 15, 30)));
    let edit = panel.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-24 16:00");
    assert_eq!(edit.end.edit.text(), "2026-12-24 17:00");
    assert!(panel.key(VK_ESCAPE, false, false));

    // Medianoche exacta: siguiente hora en punto.
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 24), dt(2026, 12, 24, 0, 0)));
    let edit = panel.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-24 01:00");
    assert!(panel.key(VK_ESCAPE, false, false));

    // Última hora del día: se queda en las 23:00 del mismo día y el fin pasa al siguiente.
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 24), dt(2026, 12, 24, 23, 10)));
    let edit = panel.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-24 23:00");
    assert_eq!(edit.end.edit.text(), "2026-12-25 00:00");
    assert!(panel.key(VK_ESCAPE, false, false));

    // Otro día: 10:00.
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 25), dt(2026, 12, 24, 23, 10)));
    let edit = panel.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-25 10:00");
    assert_eq!(edit.end.edit.text(), "2026-12-25 11:00");
}

#[test]
fn guardar_nuevo_evento_lo_crea_y_selecciona_su_dia() {
    let (mut panel, _dir) = panel("crear-guardar");
    panel.select_day(date(2026, 12, 10));
    assert!(panel.new_event_for_day_with_now(date(2031, 3, 15), dt(2026, 12, 24, 15, 30)));
    assert!(panel.paste("Cena con Ana"));
    panel.set_edit_field(EditField::Location, "Casa");
    panel.set_edit_field(EditField::Description, "Llevar vino");
    assert!(panel.save_edit());
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.focus, None);
    assert!(panel.edit.is_none());
    assert_eq!(panel.store().len(), 1);
    let saved = panel.store().list()[0].clone();
    assert_eq!(saved.title, "Cena con Ana");
    assert_eq!(saved.location, "Casa");
    assert_eq!(saved.description, "Llevar vino");
    assert_eq!(saved.start, ms(dt(2031, 3, 15, 10, 0)));
    assert_eq!(saved.end, ms(dt(2031, 3, 15, 11, 0)));
    assert_eq!(saved.reminder_minutes_before, Some(10));
    assert!(!saved.all_day);
    assert_eq!(saved.rrule, None);
    assert_eq!(saved.color, None);
    // Se selecciona el día del evento y la vista salta a su mes.
    assert_eq!(panel.selected_day(), date(2031, 3, 15));
    assert_eq!(panel.view_month(), (2031, 3));
    assert_eq!(panel.occurrences_on_day(date(2031, 3, 15)).len(), 1);

    // Si el inicio se cambia a otro mes, se selecciona el día indicado.
    panel.select_day(date(2026, 12, 10));
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 10), dt(2026, 12, 10, 8, 0)));
    assert!(panel.paste("Viaje"));
    panel.set_edit_field(EditField::Start, "2027-02-03 07:30");
    panel.set_edit_field(EditField::End, "2027-02-03 08:30");
    assert!(panel.save_edit());
    assert_eq!(panel.store().len(), 2);
    assert_eq!(panel.selected_day(), date(2027, 2, 3));
    assert_eq!(panel.view_month(), (2027, 2));
    let trip = panel
        .store()
        .list()
        .into_iter()
        .find(|event| event.title == "Viaje")
        .cloned()
        .expect("evento Viaje");
    assert_eq!(trip.start, ms(dt(2027, 2, 3, 7, 30)));
    assert_eq!(trip.end, ms(dt(2027, 2, 3, 8, 30)));
}

#[test]
fn crear_evento_todo_el_dia_y_repeticion() {
    let (mut panel, _dir) = panel("crear-dia-rep");
    assert!(panel.new_event_for_day_with_now(date(2031, 3, 15), dt(2031, 3, 15, 9, 0)));
    assert!(panel.paste("Festivo"));
    panel.toggle_edit_all_day();
    panel.cycle_edit_repeat();
    panel.set_edit_field(EditField::Reminder, "");
    assert!(panel.save_edit());
    let saved = panel.store().list()[0].clone();
    assert!(saved.all_day);
    assert_eq!(saved.start, ms(dt(2031, 3, 15, 0, 0)));
    assert_eq!(saved.end, ms(dt(2031, 3, 16, 0, 0)));
    assert_eq!(saved.rrule.as_deref(), Some("FREQ=DAILY"));
    assert_eq!(saved.reminder_minutes_before, None);
}

#[test]
fn crear_evento_valida_campos_en_linea() {
    let (mut panel, _dir) = panel("crear-validacion");
    assert!(panel.new_event_for_day_with_now(date(2031, 3, 15), dt(2031, 3, 15, 9, 0)));

    // Título vacío.
    assert!(!panel.save_edit());
    assert_eq!(panel.editing(), None);
    assert!(panel.edit.is_some());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.title").as_str())
    );

    // Fecha no válida.
    assert!(panel.paste("Cita"));
    panel.set_edit_field(EditField::Start, "15/03/2031 10:00");
    assert!(!panel.save_edit());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.datetime").as_str())
    );

    // Rango inválido.
    panel.set_edit_field(EditField::Start, "2031-03-15 10:00");
    panel.set_edit_field(EditField::End, "2031-03-15 09:00");
    assert!(!panel.save_edit());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.range").as_str())
    );

    // Aviso no numérico.
    panel.set_edit_field(EditField::End, "2031-03-15 11:00");
    panel.set_edit_field(EditField::Reminder, "-5");
    assert!(!panel.save_edit());
    assert_eq!(
        panel.edit.as_ref().unwrap().error.as_deref(),
        Some(i18n::t("calendar.error.reminder").as_str())
    );
    assert!(panel.store().is_empty());

    // Editar un campo limpia el error; corregir y guardar crea el evento.
    panel.set_edit_field(EditField::Reminder, "10");
    assert!(panel.edit.as_ref().unwrap().error.is_none());
    assert!(panel.save_edit());
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.store().len(), 1);
    assert_eq!(panel.store().list()[0].title, "Cita");
    assert_eq!(panel.store().list()[0].start, ms(dt(2031, 3, 15, 10, 0)));
}

#[test]
fn cancelar_nuevo_evento_no_crea_nada() {
    let (mut panel, _dir) = panel("crear-cancelar");
    panel.select_day(date(2031, 3, 15));
    assert!(panel.new_event_for_day_with_now(date(2031, 3, 15), dt(2031, 3, 15, 9, 0)));
    assert!(panel.paste("Borrador"));
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(panel.edit.is_none());
    assert_eq!(panel.focus, None);
    assert!(panel.store().is_empty());

    // Clic fuera de la tarjeta cancela sin crear.
    assert!(panel.new_event_for_day_with_now(date(2031, 3, 15), dt(2031, 3, 15, 9, 0)));
    assert!(panel.paste("Otro borrador"));
    assert_eq!(panel.click(0.0, 0.0), None);
    assert!(panel.edit.is_none());
    assert_eq!(panel.focus, None);
    assert!(panel.store().is_empty());

    // Escape sin editor abierto no se consume.
    assert!(!panel.key(VK_ESCAPE, false, false));
}

#[test]
fn crear_evento_con_guardado_fallido_muestra_error() {
    let dir = TempDir::new("crear-fallo");
    // El archivo es un directorio: la carga falla y guardar también.
    let path = dir.file("calendar.json");
    fs::create_dir(&path).unwrap();
    let mut panel = CalendarPanel::new(CalendarStore::open(&path));
    assert!(panel.new_event_for_day_with_now(date(2031, 3, 15), dt(2031, 3, 15, 9, 0)));
    assert!(panel.paste("Cita"));
    assert!(!panel.save_edit());
    assert!(panel.edit.is_some());
    assert_eq!(panel.editing(), None);
    let error = panel
        .edit
        .as_ref()
        .and_then(|edit| edit.error.as_deref())
        .unwrap_or("");
    assert!(
        error.starts_with(&i18n::t("calendar.save_error")),
        "error: {error}"
    );
    assert!(panel.store().is_empty());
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
    // Tab sin foco abre el editor de un evento nuevo en el día seleccionado.
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert_eq!(panel.editing(), None);
    assert_eq!(
        panel.edit.as_ref().unwrap().start.edit.text(),
        "2026-12-24 10:00"
    );
    // Con el editor abierto, las flechas no cambian el día.
    let _ = panel.key(VK_RIGHT, false, false);
    assert_eq!(panel.selected_day(), date(2026, 12, 24));
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.focus, None);
    assert!(panel.edit.is_none());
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
fn is_typing_y_editor_cabe_en_la_isla() {
    let (mut panel, _dir) = panel("typing");
    // Sin foco no hay campo de texto activo.
    assert!(!panel.is_typing());
    assert!(panel.new_event_for_day_with_now(date(2026, 12, 24), dt(2026, 12, 24, 15, 30)));
    assert!(panel.is_typing());
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(!panel.is_typing());
    assert!(panel.edit.is_none());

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
