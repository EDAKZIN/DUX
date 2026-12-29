//! Pruebas de render (BitmapTarget) y de interacción de la ronda 23-B del panel Calendario.
//! Se incluyen dentro de `panel.rs` para reutilizar sus tipos privados y las métricas.

use super::*;
use chrono::Datelike;
use dux_platform::gfx::{BitmapTarget, dwrite_factory};
use dux_ui::paint_target;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dux-calendar-render-{name}-{nanos}-{seq}"));
        fs::create_dir_all(&dir).expect("carpeta temporal");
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

fn nuevo_panel(name: &str) -> (CalendarPanel, TempDir) {
    let dir = TempDir::new(name);
    let store = CalendarStore::open(dir.file("calendar.json"));
    (CalendarPanel::new(store), dir)
}

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("fecha válida")
}

fn dt(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    date(year, month, day)
        .and_hms_opt(hour, minute, 0)
        .expect("hora válida")
}

fn ms(datetime: NaiveDateTime) -> i64 {
    local_to_ms(datetime)
}

fn add_timed(
    panel: &mut CalendarPanel,
    title: &str,
    day: NaiveDate,
    start: (u32, u32),
    end: (u32, u32),
) -> CalendarEvent {
    let start = ms(day.and_hms_opt(start.0, start.1, 0).expect("hora"));
    let end = ms(day.and_hms_opt(end.0, end.1, 0).expect("hora"));
    panel
        .store
        .add(CalendarEvent::new(title, start, end))
        .expect("guardar evento")
}

fn add_all_day(panel: &mut CalendarPanel, title: &str, day: NaiveDate, days: u64) -> CalendarEvent {
    let start = ms(day.and_hms_opt(0, 0, 0).expect("medianoche"));
    let end_day = day.checked_add_days(Days::new(days)).expect("fin de día");
    let end = ms(end_day.and_hms_opt(0, 0, 0).expect("medianoche"));
    let mut event = CalendarEvent::new(title, start, end);
    event.all_day = true;
    panel.store.add(event).expect("guardar evento")
}

fn other_day_in_month(today: NaiveDate) -> NaiveDate {
    let days = days_in_month(today.year(), today.month());
    let candidate = if today.day() > 10 {
        today.day() - 6
    } else {
        (today.day() + 6).min(days)
    };
    let day = if candidate == today.day() || candidate == 0 {
        if today.day() > 1 {
            today.day() - 1
        } else {
            (today.day() + 1).min(days)
        }
    } else {
        candidate
    };
    date(today.year(), today.month(), day)
}

/// Datos de ejemplo del mes actual: hoy con 2 eventos (uno con aviso), el día
/// seleccionado con 4 (todo el día, aviso, descripción y recurrente), y otros días
/// con 0, 1 y 2 eventos. Devuelve el día seleccionado.
fn seed_demo(panel: &mut CalendarPanel) -> NaiveDate {
    let today = panel.today;
    let days = days_in_month(today.year(), today.month());
    let selected = other_day_in_month(today);
    let day_of = |day: u32| date(today.year(), today.month(), day.clamp(1, days));

    // Hoy: 2 eventos.
    let mut mail = add_timed(panel, "Revisar correo", today, (9, 0), (9, 45));
    mail.reminder_minutes_before = Some(10);
    let mail = panel.store.update(mail).expect("actualizar");
    assert_eq!(mail.title, "Revisar correo");
    let mut lunch = add_timed(panel, "Comida con Ana", today, (13, 30), (14, 30));
    lunch.location = "Café Central".into();
    lunch.color = Some("#F9A8D4".into());
    panel.store.update(lunch).expect("actualizar");

    // Día seleccionado: 4 eventos.
    let mut meeting = add_timed(panel, "Reunión de equipo", selected, (9, 0), (10, 0));
    meeting.location = "Sala 2".into();
    meeting.reminder_minutes_before = Some(10);
    meeting.color = Some("#93C5FD".into());
    panel.store.update(meeting).expect("actualizar");

    let mut review = add_timed(
        panel,
        "Revisar diseño de la isla",
        selected,
        (11, 30),
        (12, 30),
    );
    review.description = "Comentarios del equipo".into();
    review.reminder_minutes_before = Some(15);
    panel.store.update(review).expect("actualizar");

    add_all_day(panel, "Festivo local", selected, 1);

    let start_day = selected
        .checked_sub_days(Days::new(21))
        .expect("inicio recurrente");
    let mut class = add_timed(panel, "Clase de idiomas", start_day, (19, 0), (20, 0));
    class.rrule = Some("FREQ=WEEKLY;COUNT=6".into());
    class.reminder_minutes_before = Some(60);
    panel.store.update(class).expect("actualizar");

    // Otros días del mes con 1 y 2 eventos (sin pisar hoy ni el día seleccionado).
    let mut extra = Vec::new();
    for candidate in [
        selected.day().saturating_sub(3).max(1),
        (selected.day() + 3).min(days),
        (selected.day() + 5).min(days),
    ] {
        let candidate = day_of(candidate);
        if candidate != today && candidate != selected && !extra.contains(&candidate) {
            extra.push(candidate);
        }
    }
    if let Some(&first) = extra.first() {
        add_timed(panel, "Dentista", first, (16, 0), (17, 0));
    }
    if let Some(&second) = extra.get(1) {
        let mut a = add_timed(panel, "Llamar a mamá", second, (10, 0), (10, 30));
        a.reminder_minutes_before = Some(30);
        panel.store.update(a).expect("actualizar");
        let mut b = add_timed(panel, "Gimnasio", second, (18, 0), (19, 0));
        b.color = Some("#86EFAC".into());
        panel.store.update(b).expect("actualizar");
    }
    if let Some(&third) = extra.get(2) {
        add_timed(panel, "Entrega de informe", third, (12, 0), (13, 0));
    }
    selected
}

fn render_regions(
    panel: &mut CalendarPanel,
    theme: &Theme,
    size: (f32, f32),
    embedded: bool,
) -> Vec<Region> {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(
        size.0.round().max(1.0) as u32,
        size.1.round().max(1.0) as u32,
    )
    .expect("bitmap de prueba");
    let dwrite = dwrite_factory().expect("DirectWrite");
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                if embedded {
                    panel.draw_embedded(painter, theme, size)
                } else {
                    panel.draw(painter, theme, size)
                }
            })
        })
        .expect("dibujo del panel");
    panel.regions.clone()
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn find_region(panel: &CalendarPanel, id: &str, extra: Option<u64>) -> Option<Rect> {
    panel
        .regions
        .iter()
        .rev()
        .find(|region| region.id == id && extra.is_none_or(|value| region.extra == value))
        .map(|region| region.rect)
}

fn click_region(panel: &mut CalendarPanel, id: &str, extra: Option<u64>) -> Option<PanelAction> {
    let rect = find_region(panel, id, extra)
        .unwrap_or_else(|| panic!("falta la región {id} con extra {extra:?}"));
    let (x, y) = center(rect);
    panel.click(x, y)
}

fn intersects(a: Rect, b: Rect) -> bool {
    let overlap_x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let overlap_y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    overlap_x > 0.01 && overlap_y > 0.01
}

fn inside(rect: Rect, width: f32, height: f32) -> bool {
    rect.x >= -0.05
        && rect.y >= -0.05
        && rect.x + rect.w <= width + 0.05
        && rect.y + rect.h <= height + 0.05
}

#[test]
fn render_668x324_oscuro_y_claro_con_regiones() {
    let (mut panel, _dir) = nuevo_panel("render-668");
    let selected = seed_demo(&mut panel);
    panel.select_day(selected);
    for theme in [Theme::dark(), Theme::light()] {
        let regions = render_regions(&mut panel, &theme, (668.0, 324.0), true);
        let days = regions.iter().filter(|region| region.id == DAY).count();
        assert!(days == 35 || days == 42, "celdas de día: {days}");
        for id in [PREV, NEXT, TODAY, NEW_EVENT, EVENT] {
            assert!(
                regions.iter().any(|region| region.id == id),
                "falta la región {id}"
            );
        }
        // Sin alta rápida ni botones de añadir en el panel del día; las filas no tienen
        // acciones y el editor no tiene botón de cerrar.
        for retirada in [
            "calendar.quick",
            "calendar.quick.add",
            "calendar.day.add",
            "calendar.day.empty_add",
            "calendar.event.copy",
            "calendar.event.remove",
            "calendar.edit.close",
        ] {
            assert!(
                !regions.iter().any(|region| region.id == retirada),
                "no debe existir la región retirada {retirada}"
            );
        }
        // Cuatro eventos en el día seleccionado.
        assert_eq!(
            regions.iter().filter(|region| region.id == EVENT).count(),
            4
        );
        for region in &regions {
            assert!(
                inside(region.rect, 668.0, 324.0),
                "región fuera del lienzo: {region:?}"
            );
        }
    }
}

#[test]
fn render_668x294_668x324_y_ventana_760x480_sin_panicos() {
    let (mut panel, _dir) = nuevo_panel("tamanos");
    let selected = seed_demo(&mut panel);
    let _ = selected;
    for theme in [Theme::dark(), Theme::light()] {
        panel.select_day(date(2026, 11, 15)); // noviembre 2026: 6 filas
        for (w, h) in [(668.0_f32, 294.0_f32), (668.0, 324.0)] {
            let regions = render_regions(&mut panel, &theme, (w, h), true);
            assert_eq!(
                regions.iter().filter(|region| region.id == DAY).count(),
                42,
                "noviembre de 2026 tiene 6 filas"
            );
            for id in [PREV, NEXT, TODAY, NEW_EVENT] {
                assert!(
                    regions.iter().any(|region| region.id == id),
                    "falta {id} a {w}x{h}"
                );
            }
            for retirada in [
                "calendar.quick",
                "calendar.quick.add",
                "calendar.day.add",
                "calendar.day.empty_add",
                "calendar.event.copy",
                "calendar.event.remove",
                "calendar.edit.close",
            ] {
                assert!(
                    !regions.iter().any(|region| region.id == retirada),
                    "región retirada {retirada} a {w}x{h}"
                );
            }
            for region in &regions {
                assert!(
                    inside(region.rect, w, h),
                    "región fuera de {w}x{h}: {region:?}"
                );
            }
        }
        // Ventana de 760x480 con cabecera grande (día seleccionado con eventos).
        panel.select_day(selected);
        let regions = render_regions(&mut panel, &theme, (760.0, 480.0), false);
        let window_days = regions.iter().filter(|region| region.id == DAY).count();
        assert!(
            window_days == 35 || window_days == 42,
            "celdas: {window_days}"
        );
        for id in [PREV, NEXT, TODAY, NEW_EVENT, EVENT] {
            assert!(
                regions.iter().any(|region| region.id == id),
                "falta {id} en ventana"
            );
        }
        for retirada in [
            "calendar.quick",
            "calendar.quick.add",
            "calendar.day.add",
            "calendar.day.empty_add",
        ] {
            assert!(
                !regions.iter().any(|region| region.id == retirada),
                "no debe existir {retirada} en ventana"
            );
        }
        for region in &regions {
            assert!(
                inside(region.rect, 760.0, 480.0),
                "región fuera de la ventana: {region:?}"
            );
        }
    }
}

#[test]
fn regiones_clave_no_se_solapan_entre_si() {
    let (mut panel, _dir) = nuevo_panel("solapes");
    let selected = seed_demo(&mut panel);
    panel.select_day(selected);
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);

    let mut singles = Vec::new();
    for id in [PREV, NEXT, TODAY, NEW_EVENT] {
        if let Some(rect) = find_region(&panel, id, None) {
            singles.push((id, rect));
        }
    }
    for (i, (id_a, a)) in singles.iter().enumerate() {
        for (id_b, b) in singles.iter().skip(i + 1) {
            assert!(
                !intersects(*a, *b),
                "las regiones {id_a} y {id_b} se solapan: {a:?} / {b:?}"
            );
        }
    }
    // Las celdas de día no se pisan entre sí.
    let cells: Vec<Rect> = panel
        .regions
        .iter()
        .filter(|region| region.id == DAY)
        .map(|region| region.rect)
        .collect();
    for (i, a) in cells.iter().enumerate() {
        for b in cells.iter().skip(i + 1) {
            assert!(
                !intersects(*a, *b),
                "celdas de día solapadas: {a:?} / {b:?}"
            );
        }
    }
    // Todas las filas de evento quedan dentro de la tarjeta del día, sin botones internos
    // de copiar ni eliminar, y no se pisan entre sí.
    let layout = compute_layout(true, 668.0, 0.0, 324.0);
    let rows: Vec<Rect> = panel
        .regions
        .iter()
        .filter(|region| region.id == EVENT)
        .map(|region| region.rect)
        .collect();
    assert!(!rows.is_empty());
    for row in &rows {
        assert!(
            row.x >= layout.day_card.x - 0.05
                && row.y >= layout.day_card.y - 0.05
                && row.x + row.w <= layout.day_card.x + layout.day_card.w + 0.05
                && row.y + row.h <= layout.day_card.y + layout.day_card.h + 0.05,
            "la fila {row:?} se sale de la tarjeta {:?}",
            layout.day_card
        );
    }
    for (i, a) in rows.iter().enumerate() {
        for b in rows.iter().skip(i + 1) {
            assert!(
                !intersects(*a, *b),
                "filas de evento solapadas: {a:?} / {b:?}"
            );
        }
    }
    for retirada in [
        "calendar.quick",
        "calendar.quick.add",
        "calendar.day.add",
        "calendar.day.empty_add",
        "calendar.event.copy",
        "calendar.event.remove",
        "calendar.edit.close",
    ] {
        assert!(
            !panel.regions.iter().any(|region| region.id == retirada),
            "región retirada presente: {retirada}"
        );
    }
}

#[test]
fn clic_en_celda_selecciona_dia_y_siguiente_mes() {
    let (mut panel, _dir) = nuevo_panel("clic-dia");
    add_timed(&mut panel, "Primero", date(2026, 12, 10), (10, 0), (11, 0));
    add_timed(&mut panel, "Segundo", date(2026, 12, 10), (12, 0), (13, 0));
    add_timed(&mut panel, "Otro día", date(2026, 12, 11), (9, 0), (10, 0));
    panel.select_day(date(2026, 12, 1));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);

    let target = panel
        .grid
        .iter()
        .position(|day| day.date == date(2026, 12, 10))
        .expect("10 de diciembre en la rejilla");
    let rect = find_region(&panel, DAY, Some(target as u64)).expect("celda del 10");
    let (x, y) = center(rect);
    assert_eq!(panel.click(x, y), None);
    assert_eq!(panel.selected_day(), date(2026, 12, 10));
    assert_eq!(panel.view_month(), (2026, 12));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert_eq!(panel.day_items.len(), 2);
    assert_eq!(panel.day_items[0].event_id, panel.store.list()[0].id);

    // El 30 de noviembre es la primera celda de diciembre de 2026 (fuera de mes).
    assert_eq!(panel.grid[0].date, date(2026, 11, 30));
    assert!(!panel.grid[0].in_month);
    let rect = find_region(&panel, DAY, Some(0)).expect("celda del 30 de noviembre");
    let (x, y) = center(rect);
    panel.click(x, y);
    assert_eq!(panel.selected_day(), date(2026, 11, 30));
    assert_eq!(panel.view_month(), (2026, 11));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert_eq!(panel.day_items.len(), 0);
    for retirada in [
        "calendar.quick",
        "calendar.quick.add",
        "calendar.day.add",
        "calendar.day.empty_add",
    ] {
        assert!(find_region(&panel, retirada, None).is_none());
    }
    assert!(find_region(&panel, NEW_EVENT, None).is_some());
}

#[test]
fn navegacion_mes_hoy_y_boton_nuevo_evento() {
    let (mut panel, _dir) = nuevo_panel("nav");
    panel.select_day(date(2026, 12, 10));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEXT, None);
    assert_eq!(panel.view_month(), (2027, 1));
    assert_eq!(panel.selected_day(), date(2027, 1, 10));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, PREV, None);
    assert_eq!(panel.view_month(), (2026, 12));
    assert_eq!(panel.selected_day(), date(2026, 12, 10));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, TODAY, None);
    let today = Local::now().date_naive();
    assert_eq!(panel.selected_day(), today);
    assert_eq!(
        panel.view_month(),
        (
            chrono::Datelike::year(&today),
            chrono::Datelike::month(&today)
        )
    );
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEW_EVENT, None);
    // «+ Nuevo evento» abre directamente el editor en modo creación.
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert_eq!(panel.editing(), None);
    let edit = panel.edit.as_ref().expect("editor en modo creación");
    assert!(edit.is_creating());
    assert!(edit.title.edit.is_empty());
    assert!(
        edit.start
            .edit
            .text()
            .starts_with(&format!("{} ", today.format("%Y-%m-%d")))
    );
    let start = parse_local_datetime(edit.start.edit.text()).expect("inicio válido");
    let end = parse_local_datetime(edit.end.edit.text()).expect("fin válido");
    assert_eq!(end, start + Duration::hours(1));
    assert_eq!(edit.reminder.edit.text(), "10");
    let regions = render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    for id in [EDIT_CARD, EDIT_SAVE, EDIT_ALLDAY, EDIT_REPEAT] {
        assert!(regions.iter().any(|region| region.id == id), "falta {id}");
    }
    assert!(find_region(&panel, EDIT_DELETE, None).is_none());
    assert_eq!(
        regions
            .iter()
            .filter(|region| region.id == EDIT_FIELD)
            .count(),
        6
    );
}

#[test]
fn nuevo_evento_desde_cabecera_edita_y_guarda() {
    let (mut panel, _dir) = nuevo_panel("nuevo-cabecera");
    panel.select_day(date(2031, 3, 15));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEW_EVENT, None);
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert!(panel.is_typing());
    assert_eq!(panel.editing(), None);
    {
        let edit = panel.edit.as_ref().expect("editor abierto");
        assert!(edit.title.edit.is_empty());
        assert_eq!(edit.start.edit.text(), "2031-03-15 10:00");
        assert_eq!(edit.end.edit.text(), "2031-03-15 11:00");
        assert_eq!(edit.reminder.edit.text(), "10");
        assert!(!edit.all_day);
        assert_eq!(edit.rrule, None);
        assert!(edit.location.edit.is_empty());
        assert!(edit.description.edit.is_empty());
    }
    let regions = render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(regions.iter().any(|region| region.id == EDIT_SAVE));
    assert!(
        find_region(&panel, EDIT_DELETE, None).is_none(),
        "en creación no hay botón de eliminar"
    );

    // Escribir el título y guardar con Enter crea el evento en el día seleccionado.
    for ch in "Cena".chars() {
        assert!(panel.char_input(ch));
    }
    assert_eq!(panel.edit.as_ref().unwrap().title.edit.text(), "Cena");
    assert!(panel.key(VK_RETURN, false, false));
    assert!(panel.edit.is_none());
    assert_eq!(panel.focus, None);
    assert_eq!(panel.store.len(), 1);
    let event = panel.store.list()[0].clone();
    assert_eq!(event.title, "Cena");
    assert_eq!(event.start, ms(dt(2031, 3, 15, 10, 0)));
    assert_eq!(event.end, ms(dt(2031, 3, 15, 11, 0)));
    assert_eq!(event.reminder_minutes_before, Some(10));
    assert_eq!(panel.selected_day(), date(2031, 3, 15));
    let regions = render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert_eq!(
        regions.iter().filter(|region| region.id == EVENT).count(),
        1
    );

    // Título vacío: error en línea, el editor sigue abierto y no se crea nada.
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEW_EVENT, None);
    let regions = render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(regions.iter().any(|region| region.id == EDIT_SAVE));
    click_region(&mut panel, EDIT_SAVE, None);
    assert!(panel.edit.is_some());
    assert_eq!(
        panel.edit.as_ref().and_then(|edit| edit.error.as_deref()),
        Some(i18n::t("calendar.error.title").as_str())
    );
    assert_eq!(panel.store.len(), 1);
    // Escribir limpia el error.
    assert!(panel.char_input('x'));
    assert!(panel.edit.as_ref().unwrap().error.is_none());

    // Escape cancela sin crear.
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(panel.edit.is_none());
    assert_eq!(panel.store.len(), 1);

    // Clic fuera de la tarjeta cancela sin crear.
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEW_EVENT, None);
    panel.paste("Borrador");
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let card = find_region(&panel, EDIT_CARD, None).expect("tarjeta");
    assert!(card.x > 5.0);
    panel.click(2.0, 162.0);
    assert!(panel.edit.is_none());
    assert_eq!(panel.focus, None);
    assert_eq!(panel.store.len(), 1);

    // Hora propuesta: siguiente hora en hoy, 10:00 en otro día, 23:00 al final del día.
    let (mut other, _d2) = nuevo_panel("nuevo-hora");
    let now = dt(2026, 12, 24, 15, 30);
    assert!(other.new_event_for_day_with_now(date(2026, 12, 24), now));
    let edit = other.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-24 16:00");
    assert_eq!(edit.end.edit.text(), "2026-12-24 17:00");
    other.key(VK_ESCAPE, false, false);
    let late = dt(2026, 12, 24, 23, 10);
    assert!(other.new_event_for_day_with_now(date(2026, 12, 25), late));
    let edit = other.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-25 10:00");
    assert_eq!(edit.end.edit.text(), "2026-12-25 11:00");
    other.key(VK_ESCAPE, false, false);
    assert!(other.new_event_for_day_with_now(date(2026, 12, 24), late));
    let edit = other.edit.as_ref().unwrap();
    assert_eq!(edit.start.edit.text(), "2026-12-24 23:00");
    assert_eq!(edit.end.edit.text(), "2026-12-25 00:00");
}

#[test]
fn estado_vacio_sin_botones_de_anadir() {
    let (mut panel, _dir) = nuevo_panel("vacio");
    panel.select_day(date(2031, 12, 20));
    for theme in [Theme::dark(), Theme::light()] {
        let regions = render_regions(&mut panel, &theme, (668.0, 294.0), true);
        assert!(find_region(&panel, EVENT, None).is_none());
        assert!(find_region(&panel, NEW_EVENT, None).is_some());
        for retirada in [
            "calendar.quick",
            "calendar.quick.add",
            "calendar.day.add",
            "calendar.day.empty_add",
        ] {
            assert!(
                !regions.iter().any(|region| region.id == retirada),
                "no debe existir la región {retirada}"
            );
        }
        for region in &regions {
            assert!(inside(region.rect, 668.0, 294.0));
        }
    }
    // El único acceso visible abre el editor en modo creación con la fecha puesta.
    click_region(&mut panel, NEW_EVENT, None);
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert_eq!(panel.editing(), None);
    let edit = panel.edit.as_ref().expect("editor abierto");
    assert_eq!(edit.start.edit.text(), "2031-12-20 10:00");
    assert_eq!(edit.end.edit.text(), "2031-12-20 11:00");
    // Escape cierra el editor y se consume (la app no colapsa la isla).
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.focus, None);
    assert!(!panel.is_typing());
    assert!(panel.edit.is_none());
    assert!(!panel.key(VK_ESCAPE, false, false));
}

#[test]
fn clic_en_evento_abre_edicion_y_la_cierra() {
    let (mut panel, _dir) = nuevo_panel("editar-clic");
    let first = add_timed(&mut panel, "Primero", date(2026, 12, 10), (10, 0), (11, 0));
    add_timed(&mut panel, "Segundo", date(2026, 12, 10), (12, 0), (13, 0));
    panel.select_day(date(2026, 12, 10));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);

    let row = find_region(&panel, EVENT, Some(0)).expect("fila 0");
    // Clic en la zona izquierda de la fila: abre el editor.
    panel.click(row.x + 80.0, row.y + row.h / 2.0);
    assert_eq!(panel.editing(), Some(first.id.as_str()));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));

    let regions = render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    for id in [
        EDIT_CARD,
        EDIT_ALLDAY,
        EDIT_REPEAT,
        EDIT_OPEN,
        EDIT_DELETE,
        EDIT_SAVE,
    ] {
        assert!(regions.iter().any(|region| region.id == id), "falta {id}");
    }
    for retirada in [
        "calendar.event.copy",
        "calendar.event.remove",
        "calendar.edit.close",
    ] {
        assert!(
            !regions.iter().any(|region| region.id == retirada),
            "no debe existir la región {retirada}"
        );
    }
    assert_eq!(
        regions
            .iter()
            .filter(|region| region.id == EDIT_FIELD)
            .count(),
        6
    );
    for region in regions
        .iter()
        .filter(|region| region.id.starts_with("calendar.edit."))
    {
        assert!(
            inside(region.rect, 668.0, 324.0),
            "región de edición fuera del lienzo: {region:?}"
        );
    }

    // Sin botón de cerrar: Escape cierra y devuelve el control.
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.editing(), None);
    assert_eq!(panel.focus, None);

    // Clic fuera de la tarjeta cierra sin guardar.
    assert!(panel.edit_event(&first.id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let card = find_region(&panel, EDIT_CARD, None).expect("tarjeta");
    assert!(card.x > 5.0);
    panel.click(2.0, 162.0);
    assert_eq!(panel.editing(), None);

    // Escape cierra la edición y se consume.
    assert!(panel.edit_event(&first.id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.editing(), None);
    assert!(!panel.key(VK_ESCAPE, false, false));

    // Eliminar pide dos clics.
    assert!(panel.edit_event(&first.id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, EDIT_DELETE, None);
    assert_eq!(panel.store.len(), 2);
    assert_eq!(panel.editing(), Some(first.id.as_str()));
    click_region(&mut panel, EDIT_DELETE, None);
    assert_eq!(panel.store.len(), 1);
    assert_eq!(panel.editing(), None);

    // Error de fecha inline y guardado posterior.
    let second = panel.store.list()[0].clone();
    assert!(panel.edit_event(&second.id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, EDIT_FIELD, Some(EditField::Start as u64));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Start)));
    panel.set_edit_field(EditField::Start, "24/12/2026 10:00");
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, EDIT_SAVE, None);
    assert_eq!(panel.editing(), Some(second.id.as_str()));
    assert_eq!(
        panel.edit.as_ref().and_then(|edit| edit.error.as_deref()),
        Some(i18n::t("calendar.error.datetime").as_str())
    );
    panel.set_edit_field(EditField::Start, "2026-12-10 09:00");
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, EDIT_SAVE, None);
    assert_eq!(panel.editing(), None);
    assert_eq!(
        panel.store.get(&second.id).unwrap().start,
        ms(dt(2026, 12, 10, 9, 0))
    );
}

#[test]
fn filas_sin_acciones_y_eliminar_solo_en_editor() {
    let (mut panel, _dir) = nuevo_panel("acciones-fila");
    let first = add_timed(&mut panel, "Primero", date(2026, 12, 10), (10, 0), (11, 0));
    let second = add_timed(&mut panel, "Segundo", date(2026, 12, 10), (12, 0), (13, 0));
    panel.select_day(date(2026, 12, 10));
    let regions = render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(
        !regions
            .iter()
            .any(|region| region.id == "calendar.event.copy")
    );
    assert!(
        !regions
            .iter()
            .any(|region| region.id == "calendar.event.remove")
    );
    assert_eq!(
        regions.iter().filter(|region| region.id == EVENT).count(),
        2
    );

    // Toda la fila es clicable, también su borde derecho: abre el editor del evento.
    let row = find_region(&panel, EVENT, Some(1)).expect("fila 1");
    panel.click(row.x + row.w - 4.0, row.y + row.h / 2.0);
    assert_eq!(panel.editing(), Some(second.id.as_str()));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(
        !panel
            .regions
            .iter()
            .any(|region| region.id.starts_with("calendar.event.")),
        "no hay regiones de acción en las filas"
    );

    // Eliminar desde el editor pide confirmación en dos clics y borra el evento base.
    click_region(&mut panel, EDIT_DELETE, None);
    assert_eq!(panel.store.len(), 2, "el primer clic solo confirma");
    assert_eq!(panel.editing(), Some(second.id.as_str()));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, EDIT_DELETE, None);
    assert_eq!(panel.store.len(), 1);
    assert!(panel.store.get(&first.id).is_some());
    assert!(panel.store.get(&second.id).is_none());
    assert_eq!(panel.editing(), None);

    // La edición sigue devolviendo la acción de abrir la ubicación.
    let mut event = panel.store.list()[0].clone();
    event.location = "https://example.com".into();
    panel.store.update(event.clone()).unwrap();
    assert!(panel.edit_event(&event.id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let open = click_region(&mut panel, EDIT_OPEN, None);
    assert_eq!(open, Some(PanelAction::Open("https://example.com".into())));

    // La API de acciones que usa la app conserva Copy y Open.
    assert_eq!(
        PanelAction::Copy("resumen".into()),
        PanelAction::Copy("resumen".into())
    );
    assert_eq!(
        PanelAction::Open("destino".into()),
        PanelAction::Open("destino".into())
    );
}

#[test]
fn recordatorio_y_repeticion_en_texto_corto() {
    assert_eq!(reminder_label(0), "Al empezar");
    assert_eq!(reminder_label(10), "10 min antes");
    assert_eq!(reminder_label(60), "1 h antes");
    assert_eq!(reminder_label(90), "90 min antes");
    assert_eq!(reminder_label(120), "2 h antes");

    assert_eq!(next_rrule(None), Some("FREQ=DAILY".into()));
    assert_eq!(next_rrule(Some("FREQ=DAILY")), Some("FREQ=WEEKLY".into()));
    assert_eq!(next_rrule(Some("FREQ=WEEKLY")), Some("FREQ=MONTHLY".into()));
    assert_eq!(next_rrule(Some("FREQ=MONTHLY")), Some("FREQ=YEARLY".into()));
    assert_eq!(next_rrule(Some("FREQ=YEARLY")), None);
    assert_eq!(
        next_rrule(Some("FREQ=WEEKLY;COUNT=3")),
        Some("FREQ=MONTHLY;COUNT=3".into())
    );
    assert_eq!(
        next_rrule(Some("INTERVAL=2;FREQ=DAILY;UNTIL=20270101T000000Z")),
        Some("INTERVAL=2;FREQ=WEEKLY;UNTIL=20270101T000000Z".into())
    );
    assert_eq!(
        next_rrule(Some("COUNT=4")),
        Some("FREQ=DAILY;COUNT=4".into())
    );
    assert_eq!(next_rrule(Some("FREQ=HOURLY")), Some("FREQ=DAILY".into()));
    assert_eq!(next_rrule(Some("   ")), Some("FREQ=DAILY".into()));

    assert_eq!(repeat_label(Some("FREQ=WEEKLY;COUNT=3")), "Cada semana");
    assert_eq!(repeat_label(Some("FREQ=DAILY")), "Cada día");
    assert_eq!(repeat_label(Some("FREQ=MONTHLY")), "Cada mes");
    assert_eq!(repeat_label(Some("FREQ=YEARLY")), "Cada año");
    assert_eq!(repeat_label(Some("FREQ=HOURLY")), "Se repite");
    assert_eq!(repeat_label(None), "No se repite");
    assert_eq!(rrule_freq("COUNT=2;freq=weekly"), Some("WEEKLY".into()));

    // El editor cicla la repetición y conserva el resto de la regla.
    let (mut panel, _dir) = nuevo_panel("repite-editor");
    let mut event = add_timed(&mut panel, "Semanal", date(2026, 12, 10), (10, 0), (11, 0));
    event.rrule = Some("FREQ=WEEKLY;COUNT=3".into());
    panel.store.update(event.clone()).unwrap();
    assert!(panel.edit_event(&event.id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, EDIT_REPEAT, None);
    assert_eq!(
        panel.edit.as_ref().and_then(|edit| edit.rrule.as_deref()),
        Some("FREQ=MONTHLY;COUNT=3")
    );
    assert!(panel.save_edit());
    assert_eq!(
        panel.store.get(&event.id).unwrap().rrule.as_deref(),
        Some("FREQ=MONTHLY;COUNT=3")
    );
    // Ciclo completo sobre la edición abierta: mensual -> anual -> ninguna -> diaria -> semanal.
    assert!(panel.edit_event(&event.id));
    for expected in [
        Some("FREQ=YEARLY;COUNT=3"),
        None,
        Some("FREQ=DAILY"),
        Some("FREQ=WEEKLY"),
    ] {
        panel.cycle_edit_repeat();
        assert_eq!(
            panel.edit.as_ref().and_then(|edit| edit.rrule.as_deref()),
            expected
        );
    }
}

#[test]
fn scroll_con_muchos_eventos_rueda_y_teclas() {
    let (mut panel, _dir) = nuevo_panel("scroll");
    let mut events = Vec::new();
    for index in 0..9u32 {
        let hour = 8 + index;
        events.push(add_timed(
            &mut panel,
            &format!("Evento {index}"),
            date(2026, 12, 10),
            (hour, 0),
            (hour, 30),
        ));
    }
    panel.select_day(date(2026, 12, 10));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(panel.list_view_h > 0.0);
    assert!(panel.list.scroll == 0.0);
    assert!(find_region(&panel, EVENT, Some(0)).is_some());
    // Rueda hacia abajo: desplaza y aparecen filas más abajo.
    assert!(panel.wheel(-120));
    assert!(panel.list.scroll > 0.0);
    let scroll_after_wheel = panel.list.scroll;
    panel.wheel(-120); // la segunda muesca llega o se acerca al tope
    assert!(panel.list.scroll >= scroll_after_wheel);
    assert!(!panel.wheel(-120), "en el tope la rueda ya no desplaza");
    assert!(panel.list.scroll >= scroll_after_wheel);
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(find_region(&panel, EVENT, Some(0)).is_none());
    let visible = panel
        .regions
        .iter()
        .filter(|region| region.id == EVENT)
        .map(|region| region.extra)
        .collect::<Vec<_>>();
    assert!(!visible.is_empty());
    assert!(!visible.contains(&0));
    // Clic en una fila visible abre el evento correcto.
    let target = *visible.first().expect("fila visible");
    let row = find_region(&panel, EVENT, Some(target)).expect("fila");
    panel.click(row.x + 80.0, row.y + row.h / 2.0);
    assert_eq!(panel.editing(), Some(events[target as usize].id.as_str()));
    assert!(
        !panel.wheel(-120),
        "con la edición abierta la rueda no desplaza"
    );
    panel.key(VK_ESCAPE, false, false);

    // Ctrl+Arriba / Ctrl+AvPág / Ctrl+RePág / Ctrl+Abajo con la lista larga.
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let before = panel.list.scroll;
    assert!(panel.key(VK_UP, true, false));
    assert!(panel.list.scroll < before);
    let before = panel.list.scroll;
    assert!(panel.key(VK_NEXT, true, false));
    assert!(panel.list.scroll > before);
    let before = panel.list.scroll;
    assert!(panel.key(VK_PRIOR, true, false));
    assert!(panel.list.scroll < before);
    let before = panel.list.scroll;
    assert!(panel.key(VK_DOWN, true, false));
    assert!(panel.list.scroll > before);
    // Rueda hacia arriba vuelve al principio y se limita.
    for _ in 0..6 {
        panel.wheel(120);
    }
    assert_eq!(panel.list.scroll, 0.0);
    assert!(!panel.wheel(120));
    // Con pocos eventos no hay scroll ni se consumen las teclas de scroll.
    panel.select_day(date(2026, 12, 11));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(!panel.wheel(-120));
    assert!(!panel.key(VK_DOWN, true, false));
}

#[test]
fn hover_en_celdas_botones_y_filas() {
    let (mut panel, _dir) = nuevo_panel("hover");
    let selected = seed_demo(&mut panel);
    panel.select_day(selected);
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);

    let cell_a = find_region(&panel, DAY, Some(1)).expect("celda 1");
    let cell_b = find_region(&panel, DAY, Some(2)).expect("celda 2");
    let (ax, ay) = center(cell_a);
    let (bx, by) = center(cell_b);
    assert!(panel.mouse_move(ax, ay));
    assert_eq!(panel.hovered(), Some((DAY, 1)));
    assert!(!panel.mouse_move(ax, ay));
    assert!(panel.mouse_move(bx, by));
    assert_eq!(panel.hovered(), Some((DAY, 2)));
    assert!(panel.mouse_move(0.5, 0.5));
    assert_eq!(panel.hovered(), None);
    assert!(!panel.mouse_move(0.5, 0.5));

    let next = find_region(&panel, NEXT, None).expect("botón siguiente");
    assert!(panel.mouse_move(next.x + next.w / 2.0, next.y + next.h / 2.0));
    assert_eq!(panel.hovered(), Some((NEXT, 0)));
    assert!(panel.clear_hover());
    assert_eq!(panel.hovered(), None);
    assert!(!panel.clear_hover());
    assert!(panel.mouse_move(next.x + next.w / 2.0, next.y + next.h / 2.0));
    assert_eq!(panel.hovered(), Some((NEXT, 0)));
    let row = find_region(&panel, EVENT, Some(0)).expect("fila 0");
    assert!(panel.mouse_move(row.x + row.w / 2.0, row.y + row.h / 2.0));
    assert_eq!(panel.hovered(), Some((EVENT, 0)));
    // El borde derecho de la fila sigue siendo parte de la propia fila (sin botones).
    assert!(!panel.mouse_move(row.x + row.w - 3.0, row.y + row.h / 2.0));
    assert_eq!(panel.hovered(), Some((EVENT, 0)));

    // Con la tarjeta de edición abierta solo cuentan sus controles.
    let id = panel.day_items[0].event_id.clone();
    assert!(panel.edit_event(&id));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert_eq!(
        panel.hovered(),
        None,
        "el hover de fondo se limpia al abrir la edición"
    );
    assert!(!panel.mouse_move(bx, by)); // la celda queda tapada por la tarjeta
    assert_eq!(panel.hovered(), None);
    let save = find_region(&panel, EDIT_SAVE, None).expect("guardar edición");
    assert!(panel.mouse_move(save.x + save.w / 2.0, save.y + save.h / 2.0));
    assert_eq!(panel.hovered(), Some((EDIT_SAVE, 0)));
    let repeat = find_region(&panel, EDIT_REPEAT, None).expect("repetición");
    assert!(panel.mouse_move(repeat.x + repeat.w / 2.0, repeat.y + repeat.h / 2.0));
    assert_eq!(panel.hovered(), Some((EDIT_REPEAT, 0)));
    assert!(
        find_region(&panel, "calendar.edit.close", None).is_none(),
        "el editor no registra región de cerrar"
    );
    panel.key(VK_ESCAPE, false, false);
    assert_eq!(panel.hovered(), None);
}

#[test]
fn colores_de_evento_estables_y_parseo() {
    assert_eq!(parse_event_color("#FF0000"), Some(Rgba(255, 0, 0, 255)));
    assert_eq!(parse_event_color("#abc"), Some(Rgba(170, 187, 204, 255)));
    assert_eq!(
        parse_event_color(" #86EFAC "),
        Some(Rgba(0x86, 0xEF, 0xAC, 255))
    );
    assert_eq!(parse_event_color("red"), Some(Rgba(0xFD, 0xA4, 0xAF, 255)));
    assert_eq!(parse_event_color("Morado"), None);
    assert_eq!(parse_event_color("#12345"), None);
    assert_eq!(parse_event_color("#GGGGGG"), None);
    assert_eq!(parse_event_color("#ééé"), None);
    assert_eq!(parse_event_color(""), None);

    let mut event = CalendarEvent::new("Cita", 1_000, 2_000);
    event.id = "eabc1".into();
    let first = event_accent(&event, false);
    let second = event_accent(&event, false);
    assert_eq!(first, second);
    let expected = EVENT_PALETTE[(stable_hash("eabc1") as usize) % EVENT_PALETTE.len()];
    assert_eq!(first, expected);
    assert_eq!(
        event_accent(&event, true),
        first.lerp(Rgba(24, 24, 34, 255), 0.52)
    );
    assert!(first.lerp(Rgba(24, 24, 34, 255), 0.52).luminance() < first.luminance());

    event.color = Some("#FF0000".into());
    assert_eq!(event_accent(&event, false), Rgba(255, 0, 0, 255));
    event.color = Some("no-es-color".into());
    assert_eq!(event_accent(&event, false), expected);

    let mut another = event.clone();
    another.id = "eabc2".into();
    assert_eq!(another.id, "eabc2");
    let _ = event_accent(&another, false);
}

#[test]
fn capacidad_de_chips_segun_alto() {
    assert_eq!(chip_slots(0.0), 0);
    assert_eq!(chip_slots(13.0), 0);
    assert_eq!(chip_slots(CHIP_H), 1);
    assert_eq!(chip_slots(CHIP_H * 2.0 + CHIP_GAP - 0.1), 1);
    assert_eq!(chip_slots(CHIP_H * 2.0 + CHIP_GAP), 2);
    assert_eq!(chip_slots(CHIP_H * 3.0 + CHIP_GAP * 2.0 - 0.1), 2);
    assert_eq!(chip_slots(CHIP_H * 3.0 + CHIP_GAP * 2.0), 3);
    assert_eq!(chip_slots(200.0), 3);
}

#[test]
fn numeros_sin_doble_borde_y_estados_de_celda() {
    for theme in [Theme::dark(), Theme::light()] {
        // Hoy sin seleccionar: sin relleno, negrita y punto junto al número.
        let today = day_look(&theme, true, false, true, false, false);
        assert_eq!(today.fill, None);
        assert!(today.today_dot);
        assert_eq!(today.weight, 700);
        assert_eq!(today.number, accent_ink(&theme));

        // Seleccionado sin ser hoy: solo fondo suave, sin punto y sin aro.
        let selected = day_look(&theme, false, true, true, false, false);
        assert_eq!(selected.fill, Some(theme.glass_strong));
        assert!(!selected.today_dot);
        assert_eq!(selected.weight, 600);
        assert_eq!(selected.number, theme.text);

        // Hoy y seleccionado a la vez: mismo fondo que la selección y mismo número que hoy.
        let both = day_look(&theme, true, true, true, false, false);
        assert_eq!(both.fill, selected.fill);
        assert_eq!(both.number, today.number);
        assert_eq!(both.weight, 700);
        assert!(both.today_dot);

        // Hover: fondo tenue; sobre la celda seleccionada se intensifica sin cambiar aro.
        let hovered = day_look(&theme, false, false, true, false, true);
        assert_eq!(hovered.fill, Some(theme.glass));
        assert!(!hovered.today_dot);
        let hovered_selected = day_look(&theme, false, true, true, false, true);
        assert_eq!(hovered_selected.fill, Some(theme.glass_hover));
        assert!(!hovered_selected.today_dot);

        // Otro mes y fin de semana: solo cambia la tinta, nunca el relleno.
        let out = day_look(&theme, false, false, false, false, false);
        assert_eq!(out.fill, None);
        assert_eq!(out.number, theme.muted_faint);
        let weekend = day_look(&theme, false, false, true, true, false);
        assert_eq!(weekend.fill, None);
        assert_eq!(weekend.number, theme.muted);
        let weekday = day_look(&theme, false, false, true, false, false);
        assert_eq!(weekday.number, theme.text);
        assert_eq!(weekend.weight, weekday.weight);
        assert!(!weekend.today_dot);
    }
    // El color de hoy es legible sobre ambos fondos (no se confunde con el texto normal
    // en tema oscuro y usa texto en tema claro, donde el acento del módulo es gris).
    assert_eq!(accent_ink(&Theme::dark()), Theme::dark().accent);
    let gris_claro = Theme::light().with_accent(Rgba(0x84, 0x85, 0x88, 255));
    assert_eq!(accent_ink(&gris_claro), gris_claro.text);
    assert_eq!(primary_fill(&gris_claro), gris_claro.text);
    assert_eq!(accent_ink(&Theme::light()), Theme::light().text);
    assert_eq!(primary_fill(&Theme::light()), Theme::light().accent);
    assert_eq!(primary_fill(&Theme::dark()), Theme::dark().accent);
}

#[test]
fn teclado_inactivo_enter_abre_o_enfoca() {
    let (mut panel, _dir) = nuevo_panel("teclado-enter");
    panel.select_day(date(2026, 12, 10));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    // Sin eventos: Intro abre el editor de un evento nuevo con la fecha puesta.
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert_eq!(panel.editing(), None);
    {
        let edit = panel.edit.as_ref().expect("editor abierto");
        assert!(edit.title.edit.is_empty());
        assert_eq!(edit.start.edit.text(), "2026-12-10 10:00");
        assert_eq!(edit.end.edit.text(), "2026-12-10 11:00");
        assert_eq!(edit.reminder.edit.text(), "10");
    }
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.focus, None);
    assert!(panel.edit.is_none());
    // Sin foco ni edición, Escape no se consume (la app colapsa la isla).
    assert!(!panel.key(VK_ESCAPE, false, false));
    // Tab sin foco también abre el editor de un evento nuevo.
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert_eq!(panel.editing(), None);
    assert!(panel.key(VK_ESCAPE, false, false));
    assert!(panel.edit.is_none());

    // Con eventos: Intro abre la edición del primero.
    let first = add_timed(&mut panel, "Primero", date(2026, 12, 10), (10, 0), (11, 0));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    assert!(panel.key(VK_RETURN, false, false));
    assert_eq!(panel.editing(), Some(first.id.as_str()));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    // Tab recorre campos y Mayús+Tab vuelve.
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Start)));
    assert!(panel.key(VK_TAB, false, true));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    // Escape cierra la edición y se consume; luego ya no.
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.editing(), None);
    assert!(!panel.key(VK_ESCAPE, false, false));

    // Edición abierta sin foco en campo: Escape cierra, Tab enfoca el título.
    assert!(panel.edit_event(&first.id));
    panel.focus = None;
    assert!(panel.key(VK_ESCAPE, false, false));
    assert_eq!(panel.editing(), None);
    assert!(panel.edit_event(&first.id));
    panel.focus = None;
    assert!(panel.key(VK_TAB, false, false));
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Title)));
    assert!(panel.key(VK_ESCAPE, false, false));

    // Flechas y PageUp/PageDown siguen moviendo día y mes sin foco.
    panel.select_day(date(2026, 12, 10));
    assert!(panel.key(VK_RIGHT, false, false));
    assert_eq!(panel.selected_day(), date(2026, 12, 11));
    assert!(panel.key(VK_PRIOR, false, false));
    assert_eq!(panel.view_month(), (2026, 11));
    assert!(panel.key(VK_NEXT, false, false));
    assert_eq!(panel.view_month(), (2026, 12));
}

#[test]
fn varios_meses_y_eventos_por_celda_dibujan_bien() {
    let (mut panel, _dir) = nuevo_panel("meses");
    // Febrero de 2028 (5 filas, bisiesto) y noviembre de 2026 (6 filas).
    for (year, month) in [(2028, 2), (2026, 11), (2026, 8), (2027, 2)] {
        panel.select_day(date(year, month, 1));
        let day = date(year, month, 10);
        for (n, title) in ["Uno", "Dos", "Tres", "Cuatro"].iter().enumerate() {
            let hour = 9 + n as u32;
            add_timed(&mut panel, title, day, (hour, 0), (hour, 30));
        }
        panel.select_day(day);
        for theme in [Theme::dark(), Theme::light()] {
            let regions = render_regions(&mut panel, &theme, (668.0, 324.0), true);
            let total = regions.iter().filter(|region| region.id == DAY).count();
            assert!(total == 35 || total == 42, "celdas: {total}");
            assert_eq!(
                regions.iter().filter(|region| region.id == EVENT).count(),
                4
            );
        }
        // Limpia los eventos del mes para no arrastrarlos al siguiente.
        let ids: Vec<String> = panel
            .store
            .list()
            .into_iter()
            .map(|event| event.id.clone())
            .collect();
        for id in ids {
            panel.store.delete(&id).unwrap();
        }
    }
}

/// Textos nuevos o cambiados en la ronda 19-C (se simulan ya integrados en los locales).
const TEXTOS_NUEVOS: &[(&str, &str)] = &[
    (
        "calendar.quick_hint",
        "Ej.: Dentista mañana 17:00 · 25/12 10:00",
    ),
    ("calendar.quick_placeholder", "Nuevo evento — mañana 18:00"),
    ("calendar.quick_enter_hint", "↵ Intro para añadir"),
    ("calendar.reminder", "Aviso (min antes)"),
    ("calendar.add", "Añadir"),
    ("calendar.add_event", "Añadir evento"),
    ("calendar.day_empty_title", "Nada este día"),
    ("calendar.day_empty_hint", "Tienes el día libre"),
    ("calendar.weekday_long.0", "lunes"),
    ("calendar.weekday_long.1", "martes"),
    ("calendar.weekday_long.2", "miércoles"),
    ("calendar.weekday_long.3", "jueves"),
    ("calendar.weekday_long.4", "viernes"),
    ("calendar.weekday_long.5", "sábado"),
    ("calendar.weekday_long.6", "domingo"),
    ("calendar.day_heading", "{weekday}, {day} de {month}"),
    ("calendar.date_placeholder", "AAAA-MM-DD HH:MM"),
    ("calendar.reminder_at_start", "Al empezar"),
    ("calendar.reminder_minutes_before", "{n} min antes"),
    ("calendar.reminder_hours_before", "{n} h antes"),
    ("calendar.repeat.none", "No se repite"),
    ("calendar.repeat.daily", "Cada día"),
    ("calendar.repeat.weekly", "Cada semana"),
    ("calendar.repeat.monthly", "Cada mes"),
    ("calendar.repeat.yearly", "Cada año"),
    ("calendar.repeat.other", "Se repite"),
];

struct TextosNuevos;

impl TextosNuevos {
    fn set() -> Self {
        for (key, value) in TEXTOS_NUEVOS {
            test_text::set(key, value);
        }
        Self
    }
}

impl Drop for TextosNuevos {
    fn drop(&mut self) {
        test_text::clear();
    }
}

fn save_island(out_dir: &std::path::Path, name: &str, theme: &Theme, panel: &mut CalendarPanel) {
    use dux_ui::pill;
    let scale = 2.0_f32;
    let target = BitmapTarget::new(
        (700.0 * scale).round() as u32,
        (398.0 * scale).round() as u32,
    )
    .expect("bitmap de captura");
    let dwrite = dwrite_factory().expect("DirectWrite");
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, scale, |painter| {
                // Fondo de escritorio simulado para que se vea el vidrio de la isla.
                painter.clear(if theme.is_light {
                    Rgba(196, 202, 214, 255)
                } else {
                    Rgba(36, 40, 52, 255)
                });
                let shape = pill::Shape::for_tab(pill::TabId::Calendar);
                let title = i18n::t("calendar.title");
                let shell = pill::ShellView {
                    active: pill::TabId::Calendar,
                    title: &title,
                    title_anim: 1.0,
                    ..pill::ShellView::new(pill::TabId::Calendar)
                };
                let content_theme = theme.with_accent(pill::TabId::Calendar.accent(theme.is_light));
                let area = pill::draw_shell(painter, theme, shape, &shell)?;
                painter.push_clip(area);
                let result = painter.with_translate(area.x, area.y, |painter| {
                    panel.draw_embedded(painter, &content_theme, (area.w, area.h))
                });
                painter.pop_clip();
                result
            })
        })
        .expect("dibujo de captura");
    target
        .save_png(&out_dir.join(name))
        .expect("guardar captura PNG");
}

/// Datos de ejemplo de noviembre de 2026 (mes de 6 filas) para las capturas.
fn seed_noviembre(panel: &mut CalendarPanel) -> NaiveDate {
    let selected = date(2026, 11, 16);
    add_all_day(panel, "Puente de noviembre", selected, 1);
    let mut review = add_timed(
        panel,
        "Revisar diseño de la isla",
        selected,
        (11, 30),
        (12, 30),
    );
    review.description = "Comentarios del equipo".into();
    review.reminder_minutes_before = Some(15);
    review.color = Some("#93C5FD".into());
    panel.store.update(review).expect("actualizar");
    let mut lunch = add_timed(panel, "Comida con Ana", selected, (13, 30), (14, 30));
    lunch.location = "Café Central".into();
    lunch.color = Some("#F9A8D4".into());
    panel.store.update(lunch).expect("actualizar");
    let mut class = add_timed(panel, "Clase de idiomas", selected, (19, 0), (20, 0));
    class.rrule = Some("FREQ=WEEKLY;COUNT=6".into());
    class.reminder_minutes_before = Some(60);
    class.color = Some("#86EFAC".into());
    panel.store.update(class).expect("actualizar");
    add_timed(panel, "Dentista", date(2026, 11, 4), (16, 0), (17, 0));
    let mut report = add_timed(
        panel,
        "Entrega de informe",
        date(2026, 11, 11),
        (12, 0),
        (13, 0),
    );
    report.reminder_minutes_before = Some(30);
    report.color = Some("#C4B5FD".into());
    panel.store.update(report).expect("actualizar");
    let mut call = add_timed(
        panel,
        "Llamar a mamá",
        date(2026, 11, 17),
        (10, 0),
        (10, 30),
    );
    call.color = Some("#FDE68A".into());
    panel.store.update(call).expect("actualizar");
    add_timed(panel, "Gimnasio", date(2026, 11, 24), (18, 0), (19, 0));
    add_timed(panel, "Dentista", date(2026, 11, 26), (16, 0), (17, 0));
    selected
}

/// Capturas de la ronda 23-B: `cargo test -p dux-calendar -- --ignored captura_calendario_r23`.
/// Escribe en `capturas-calendar-r23` la isla de 700x398 (contenido 668x324) en oscuro y claro.
#[test]
#[ignore = "genera capturas PNG en capturas-calendar-r23"]
fn captura_calendario_r23() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _textos = TextosNuevos::set();
    let out_dir =
        PathBuf::from(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-calendar-r23");
    fs::create_dir_all(&out_dir).expect("crear carpeta de capturas");
    let themes = [("oscuro", Theme::dark()), ("claro", Theme::light())];

    for (suffix, theme) in &themes {
        // 1. Mes con eventos (hoy seleccionado, 2 eventos en la lista).
        let (mut panel, _dir) = nuevo_panel("cap-mes");
        seed_demo(&mut panel);
        let today = panel.today;
        panel.select_day(today);
        save_island(
            &out_dir,
            &format!("mes-con-eventos-{suffix}.png"),
            theme,
            &mut panel,
        );

        // 2. Editor abierto al pulsar «+ Nuevo evento»: vacío, en modo creación.
        let (mut panel, _dir) = nuevo_panel("cap-editor-nuevo");
        let selected = seed_demo(&mut panel);
        panel.select_day(selected);
        render_regions(&mut panel, theme, (668.0, 324.0), true);
        click_region(&mut panel, NEW_EVENT, None);
        assert_eq!(panel.editing(), None);
        save_island(
            &out_dir,
            &format!("editor-nuevo-{suffix}.png"),
            theme,
            &mut panel,
        );

        // 3. Edición de un evento recurrente con aviso.
        let (mut panel, _dir) = nuevo_panel("cap-editor-edicion");
        let selected = seed_demo(&mut panel);
        panel.select_day(selected);
        let class = panel
            .store
            .list()
            .into_iter()
            .find(|event| event.title == "Clase de idiomas")
            .map(|event| event.id.clone())
            .expect("evento recurrente");
        assert!(panel.edit_event(&class));
        save_island(
            &out_dir,
            &format!("editor-edicion-{suffix}.png"),
            theme,
            &mut panel,
        );

        // 4. Día vacío: solo el estado vacío, sin botones de añadir en el panel del día.
        let (mut panel, _dir) = nuevo_panel("cap-dia-vacio");
        panel.select_day(date(2026, 12, 20));
        save_island(
            &out_dir,
            &format!("dia-vacio-{suffix}.png"),
            theme,
            &mut panel,
        );

        // 5. Alta con error en línea: guardar con el título vacío.
        let (mut panel, _dir) = nuevo_panel("cap-alta-error");
        panel.select_day(date(2026, 12, 15));
        render_regions(&mut panel, theme, (668.0, 324.0), true);
        click_region(&mut panel, NEW_EVENT, None);
        render_regions(&mut panel, theme, (668.0, 324.0), true);
        click_region(&mut panel, EDIT_SAVE, None);
        assert!(
            panel.edit.as_ref().is_some_and(|edit| edit.error.is_some()),
            "guardar sin título deja error en línea"
        );
        save_island(
            &out_dir,
            &format!("alta-error-{suffix}.png"),
            theme,
            &mut panel,
        );

        // 6. Mes de 6 filas (noviembre de 2026) con eventos y día seleccionado.
        let (mut panel, _dir) = nuevo_panel("cap-seis-filas");
        let selected = seed_noviembre(&mut panel);
        panel.select_day(selected);
        save_island(
            &out_dir,
            &format!("mes-6-filas-{suffix}.png"),
            theme,
            &mut panel,
        );

        // 7. Modo ventana 760x480 con el día seleccionado y sus eventos.
        let (mut panel, _dir) = nuevo_panel("cap-ventana");
        let selected = seed_demo(&mut panel);
        panel.select_day(selected);
        save_window(
            &out_dir,
            &format!("ventana-760x480-{suffix}.png"),
            theme,
            &mut panel,
        );
    }
}

fn save_window(out_dir: &std::path::Path, name: &str, theme: &Theme, panel: &mut CalendarPanel) {
    let scale = 2.0_f32;
    let target =
        BitmapTarget::new((760.0 * scale) as u32, (480.0 * scale) as u32).expect("bitmap ventana");
    let dwrite = dwrite_factory().expect("DirectWrite");
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, scale, |painter| {
                panel.draw(painter, theme, (760.0, 480.0))
            })
        })
        .expect("dibujo de ventana");
    target
        .save_png(&out_dir.join(name))
        .expect("guardar captura de ventana PNG");
}

#[test]
fn reloj_de_12_horas_en_editor_y_guardado() {
    let (mut panel, _dir) = nuevo_panel("reloj-12h");
    panel.set_clock_format(ClockFormat::H12);
    panel.select_day(date(2031, 3, 15));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEW_EVENT, None);
    let edit = panel.edit.as_ref().expect("editor abierto");
    assert_eq!(edit.start.edit.text(), "2031-03-15 10:00 AM");
    assert_eq!(edit.end.edit.text(), "2031-03-15 11:00 AM");

    panel.set_edit_field(EditField::Title, "Cena");
    panel.set_edit_field(EditField::Start, "2031-03-15 6:30 PM");
    panel.set_edit_field(EditField::End, "2031-03-15 8:00 PM");
    assert!(panel.save_edit());
    let saved = panel
        .store()
        .list()
        .into_iter()
        .find(|event| event.title == "Cena")
        .cloned()
        .expect("evento guardado");
    assert_eq!(ms_to_local(saved.start), dt(2031, 3, 15, 18, 30));
    assert_eq!(ms_to_local(saved.end), dt(2031, 3, 15, 20, 0));

    // Al reabrir el editor con reloj de 12 h se muestra en 12 h.
    assert!(panel.edit_event(&saved.id));
    let edit = panel.edit.as_ref().expect("editor reabierto");
    assert_eq!(edit.start.edit.text(), "2031-03-15 6:30 PM");
    assert_eq!(edit.end.edit.text(), "2031-03-15 8:00 PM");
}

#[test]
fn clic_en_un_campo_del_editor_coloca_el_cursor() {
    let (mut panel, _dir) = nuevo_panel("clic-cursor");
    panel.select_day(date(2031, 3, 15));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    click_region(&mut panel, NEW_EVENT, None);
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let rect =
        find_region(&panel, EDIT_FIELD, Some(EditField::Start as u64)).expect("campo de inicio");
    // Clic dentro de la fecha: el cursor queda en medio del texto, no al final.
    panel.click(rect.x + 10.0 + 30.0, rect.y + rect.h / 2.0);
    assert_eq!(panel.focus, Some(Focus::Edit(EditField::Start)));
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let cursor = panel.edit.as_ref().expect("editor").start.edit.cursor();
    assert!((1..11).contains(&cursor), "cursor en la fecha: {cursor}");
    // Clic a la derecha del texto: el cursor va al final.
    let rect =
        find_region(&panel, EDIT_FIELD, Some(EditField::Start as u64)).expect("campo de inicio");
    panel.click(rect.x + rect.w - 12.0, rect.y + rect.h / 2.0);
    render_regions(&mut panel, &Theme::dark(), (668.0, 324.0), true);
    let cursor = panel.edit.as_ref().expect("editor").start.edit.cursor();
    assert_eq!(cursor, "2031-03-15 10:00".len());
}
