use super::*;
use dux_contracts::tool::FileFilter;

const THREE: &[Choice] = &[
    Choice {
        value: "a",
        label_key: "test.opt.a",
    },
    Choice {
        value: "b",
        label_key: "test.opt.b",
    },
    Choice {
        value: "c",
        label_key: "test.opt.c",
    },
];
const SIX: &[Choice] = &[
    Choice {
        value: "v0",
        label_key: "test.opt.v0",
    },
    Choice {
        value: "v1",
        label_key: "test.opt.v1",
    },
    Choice {
        value: "v2",
        label_key: "test.opt.v2",
    },
    Choice {
        value: "v3",
        label_key: "test.opt.v3",
    },
    Choice {
        value: "v4",
        label_key: "test.opt.v4",
    },
    Choice {
        value: "v5",
        label_key: "test.opt.v5",
    },
];
const FILTERS: &[FileFilter] = &[FileFilter {
    name_key: "test.filter",
    extensions: &["txt"],
}];
const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 900.0);

fn build(fields: Vec<ToolField>) -> ToolDescriptor {
    let fields: &'static [ToolField] = Box::leak(fields.into_boxed_slice());
    ToolDescriptor {
        id: "test.tool",
        name_key: "test.name",
        description_key: "test.desc",
        categories: &[],
        fields,
        custom_view: false,
        run_mode: Default::default(),
    }
}

fn sample() -> ToolDescriptor {
    build(vec![
        ToolField::new("nombre", FieldKind::Text, "test.nombre")
            .required()
            .placeholder("test.nombre.ph"),
        ToolField::new("notas", FieldKind::Multiline, "test.notas").hint("test.notas.hint"),
        ToolField::new("activo", FieldKind::Bool, "test.activo").default_value("true"),
        ToolField::new("modo", FieldKind::Choice(THREE), "test.modo").default_value("b"),
        ToolField::new("pais", FieldKind::Choice(SIX), "test.pais").default_value("v2"),
        ToolField::new("archivo", FieldKind::File(FILTERS), "test.archivo"),
        ToolField::new("varios", FieldKind::Files(FILTERS), "test.varios"),
        ToolField::new("carpeta", FieldKind::Folder, "test.carpeta"),
        ToolField::new("salida", FieldKind::SaveFile(FILTERS), "test.salida"),
    ])
}

fn find_rect(form: &FormState, id: &str, extra: u64) -> Option<Rect> {
    form.hits()
        .regions()
        .iter()
        .find(|region| region.id == id && region.extra == extra)
        .map(|region| region.rect)
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn field_center(form: &FormState, field: usize) -> (f32, f32) {
    let rect = find_rect(form, FORM_FIELD, field as u64).expect("campo sin región");
    center(rect)
}

#[test]
fn defaults_y_to_input() {
    let desc = sample();
    let form = FormState::new(&desc);
    assert_eq!(form.value("nombre"), Some(""));
    assert_eq!(form.value("notas"), Some(""));
    assert_eq!(form.value("activo"), Some("true"));
    assert_eq!(form.value("modo"), Some("b"));
    assert_eq!(form.value("pais"), Some("v2"));
    assert_eq!(form.value("archivo"), Some(""));
    assert_eq!(form.value("varios"), Some(""));
    assert_eq!(form.value("carpeta"), Some(""));
    assert_eq!(form.value("salida"), Some(""));
    assert_eq!(form.value("inexistente"), None);
    assert_eq!(form.focused(), None);

    let input = form.to_input(&desc);
    for field in desc.fields {
        assert!(input.get(field.key).is_some(), "falta {}", field.key);
    }
    assert_eq!(input.text("nombre"), "");
    assert_eq!(input.text("activo"), "true");
    assert!(input.bool("activo"));
    assert_eq!(input.choice("modo"), Some("b"));
    assert_eq!(input.choice("pais"), Some("v2"));
    assert_eq!(input.choice("archivo"), None);
}

#[test]
fn set_value_actualiza_cada_tipo() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.set_value("nombre", "DUX");
    form.set_value("activo", "0");
    form.set_value("modo", "c");
    form.set_value("pais", " v5 ");
    form.set_value("archivo", r"C:\datos\a.txt");
    form.set_value("varios", "C:\\a.txt\nC:\\b.txt");
    form.set_value("carpeta", r"C:\salida");
    assert_eq!(form.value("nombre"), Some("DUX"));
    assert_eq!(form.value("activo"), Some("false"));
    assert_eq!(form.value("modo"), Some("c"));
    assert_eq!(form.value("pais"), Some("v5"));
    let input = form.to_input(&desc);
    assert_eq!(input.text("archivo"), r"C:\datos\a.txt");
    assert_eq!(input.text("varios"), "C:\\a.txt\nC:\\b.txt");
    assert_eq!(input.text("carpeta"), r"C:\salida");

    form.set_value("activo", "sí");
    assert_eq!(form.value("activo"), Some("true"));
    form.set_value("activo", "YES");
    assert_eq!(form.value("activo"), Some("true"));
    form.set_value("activo", "no");
    assert_eq!(form.value("activo"), Some("false"));

    form.set_value("modo", "zzz");
    assert_eq!(form.value("modo"), Some(""));
    assert_eq!(form.to_input(&desc).choice("modo"), None);
    form.set_value("modo", "a");
    assert_eq!(form.value("modo"), Some("a"));

    form.set_value("desconocido", "x");
    assert_eq!(form.value("desconocido"), None);
    form.set_value("archivo", "");
    assert_eq!(form.value("archivo"), Some(""));
}

#[test]
fn clic_en_bool_alterna_y_enfoca() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    let (x, y) = field_center(&form, 2);
    assert_eq!(form.click(x, y), None);
    assert_eq!(form.value("activo"), Some("false"));
    assert_eq!(form.focused(), Some("activo"));
    assert_eq!(form.click(x, y), None);
    assert_eq!(form.value("activo"), Some("true"));
    assert_eq!(form.focused(), Some("activo"));
}

#[test]
fn clic_en_rutas_devuelve_pick_path() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    let expected = [
        (5, "archivo", PickKind::OpenFile),
        (6, "varios", PickKind::OpenFiles),
        (7, "carpeta", PickKind::Folder),
        (8, "salida", PickKind::SaveFile),
    ];
    for (index, field, kind) in expected {
        form.layout_hits(&desc, AREA);
        let (x, y) = field_center(&form, index);
        assert_eq!(form.click(x, y), Some(FormAction::PickPath { field, kind }));
        assert_eq!(form.focused(), Some(field));
        // El botón de la derecha pertenece a la misma región del campo.
        let rect = find_rect(&form, FORM_FIELD, index as u64).unwrap();
        let (bx, by) = (rect.x + rect.w - 20.0, rect.y + rect.h / 2.0);
        assert_eq!(
            form.click(bx, by),
            Some(FormAction::PickPath { field, kind })
        );
    }
}

#[test]
fn clic_en_choice_segmentada_selecciona() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    for option in 0..THREE.len() {
        assert!(find_rect(&form, FORM_OPTION, option_extra(3, option)).is_some());
    }
    let cell = find_rect(&form, FORM_OPTION, option_extra(3, 2)).unwrap();
    let (x, y) = center(cell);
    assert_eq!(form.click(x, y), None);
    assert_eq!(form.value("modo"), Some("c"));
    assert_eq!(form.focused(), Some("modo"));
    let cell = find_rect(&form, FORM_OPTION, option_extra(3, 0)).unwrap();
    let (x, y) = center(cell);
    assert_eq!(form.click(x, y), None);
    assert_eq!(form.value("modo"), Some("a"));
}

#[test]
fn clic_en_choice_desplegable_abre_y_selecciona() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    assert_eq!(find_rect(&form, FORM_OPTION, option_extra(4, 0)), None);
    let (fx, fy) = field_center(&form, 4);
    assert_eq!(form.click(fx, fy), None);
    assert_eq!(form.focused(), Some("pais"));
    form.layout_hits(&desc, AREA);
    let first = find_rect(&form, FORM_OPTION, option_extra(4, 0)).expect("opción 0");
    let last = find_rect(&form, FORM_OPTION, option_extra(4, 5)).expect("opción 5");
    assert!(first.y > fy);
    assert!(last.y > first.y);
    // La opción 1 del desplegable cae encima del campo "archivo": la opción gana.
    let target = find_rect(&form, FORM_OPTION, option_extra(4, 1)).unwrap();
    let (tx, ty) = center(target);
    assert!(find_rect(&form, FORM_FIELD, 5).unwrap().contains(tx, ty));
    assert_eq!(form.click(tx, ty), None);
    assert_eq!(form.value("pais"), Some("v1"));
    assert_eq!(form.focused(), Some("pais"));
    form.layout_hits(&desc, AREA);
    assert_eq!(
        find_rect(&form, FORM_OPTION, option_extra(4, 0)),
        None,
        "elegir cierra el desplegable"
    );
    // Volver a pulsar el control abre y pulsarlo otra vez cierra.
    let (fx, fy) = field_center(&form, 4);
    form.click(fx, fy);
    form.layout_hits(&desc, AREA);
    assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
    form.click(fx, fy);
    form.layout_hits(&desc, AREA);
    assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_none());
}

#[test]
fn clic_fuera_cierra_desplegable_y_quita_foco() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    let (fx, fy) = field_center(&form, 4);
    form.click(fx, fy);
    form.layout_hits(&desc, AREA);
    assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
    // (0, 0) queda fuera del contenido (empieza en PAD_X).
    assert_eq!(form.click(0.0, 0.0), None);
    assert_eq!(form.focused(), None);
    form.layout_hits(&desc, AREA);
    assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_none());
}

#[test]
fn key_y_char_input_editan_el_campo_enfocado() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    assert!(!form.key(VK_BACK, false, false));
    assert!(!form.char_input('x'));
    form.layout_hits(&desc, AREA);
    let (x, y) = field_center(&form, 0);
    assert_eq!(form.click(x, y), None);
    assert_eq!(form.focused(), Some("nombre"));
    assert!(form.char_input('H'));
    assert!(form.char_input('í'));
    assert!(form.char_input('!'));
    assert_eq!(form.value("nombre"), Some("Hí!"));
    assert!(!form.char_input('\n'));
    assert_eq!(form.value("nombre"), Some("Hí!"));
    assert!(form.key(VK_BACK, false, false));
    assert_eq!(form.value("nombre"), Some("Hí"));
    assert!(form.key(VK_HOME, false, false));
    assert!(form.char_input('X'));
    assert_eq!(form.value("nombre"), Some("XHí"));
    // Ctrl+A selecciona todo (la segunda vez no cambia nada).
    assert!(form.key(0x41, true, false));
    assert!(!form.key(0x41, true, false));
    assert!(form.char_input('Z'));
    assert_eq!(form.value("nombre"), Some("Z"));
    // Deshacer / rehacer con Ctrl+Z y Ctrl+Y.
    assert!(form.key(0x5A, true, false));
    assert_eq!(form.value("nombre"), Some("XHí"));
    assert!(form.key(0x5A, true, false));
    assert_eq!(form.value("nombre"), Some("Hí"));
    assert!(form.key(0x59, true, false));
    assert_eq!(form.value("nombre"), Some("XHí"));
    assert!(form.key(0x59, true, false));
    assert_eq!(form.value("nombre"), Some("Z"));
    assert!(!form.key(0x59, true, false));
    assert_eq!(form.value("nombre"), Some("Z"));
    // Ctrl+Mayús+Z también rehace.
    assert!(form.key(0x5A, true, false));
    assert_eq!(form.value("nombre"), Some("XHí"));
    assert!(form.key(0x5A, true, true));
    assert_eq!(form.value("nombre"), Some("Z"));
    // Las teclas no mapeadas no hacen nada.
    assert!(!form.key(0x20, false, false));
    assert!(!form.key(VK_DELETE, false, false));
    assert_eq!(form.value("nombre"), Some("Z"));
}

#[test]
fn multilinea_inserta_saltos_y_unicode() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    let (x, y) = field_center(&form, 1);
    form.click(x, y);
    assert_eq!(form.focused(), Some("notas"));
    assert!(form.char_input('a'));
    assert!(form.key(VK_RETURN, false, false));
    assert_eq!(form.value("notas"), Some("a\n"));
    assert!(form.char_input('b'));
    assert_eq!(form.value("notas"), Some("a\nb"));
    // Inicio de la segunda línea e insertar delante.
    assert!(form.key(VK_HOME, false, false));
    assert!(form.char_input('X'));
    assert_eq!(form.value("notas"), Some("a\nXb"));
    assert!(form.key(VK_BACK, false, false));
    assert!(form.key(VK_BACK, false, false));
    assert_eq!(form.value("notas"), Some("ab"));
    // El emoji ocupa 4 bytes y se borra entero.
    assert!(form.char_input('😀'));
    assert_eq!(form.value("notas"), Some("a😀b"));
    assert!(form.key(VK_BACK, false, false));
    assert_eq!(form.value("notas"), Some("ab"));
    // En un campo de una línea, Enter no inserta nada.
    let (tx, ty) = field_center(&form, 0);
    form.click(tx, ty);
    assert!(!form.key(VK_RETURN, false, false));
    assert_eq!(form.value("nombre"), Some(""));
}

#[test]
fn teclado_en_bool_y_choice() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    let (ax, ay) = field_center(&form, 2);
    form.click(ax, ay); // true -> false
    assert_eq!(form.value("activo"), Some("false"));
    assert!(form.char_input(' '));
    assert_eq!(form.value("activo"), Some("true"));
    assert!(!form.char_input('x'));
    assert!(!form.key(0x20, false, false));

    // Desplegable enfocado: las flechas cambian el valor y lo cierran.
    let (px, py) = field_center(&form, 4);
    form.click(px, py);
    form.layout_hits(&desc, AREA);
    assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
    assert!(form.key(VK_DOWN, false, false));
    assert_eq!(form.value("pais"), Some("v3"));
    form.layout_hits(&desc, AREA);
    assert!(
        find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_none(),
        "cambiar con teclado cierra el desplegable"
    );
    assert!(form.key(VK_LEFT, false, false));
    assert_eq!(form.value("pais"), Some("v2"));
    assert!(form.key(VK_HOME, false, false));
    assert_eq!(form.value("pais"), Some("v0"));
    assert!(!form.key(VK_HOME, false, false));
    assert!(form.key(VK_END, false, false));
    assert_eq!(form.value("pais"), Some("v5"));
    assert!(!form.key(VK_END, false, false));

    // Segmentada enfocada: el centro del control cae en la opción central ("b").
    let (mx, my) = field_center(&form, 3);
    form.click(mx, my);
    assert_eq!(form.focused(), Some("modo"));
    assert_eq!(form.value("modo"), Some("b"));
    assert!(form.key(VK_RIGHT, false, false));
    assert_eq!(form.value("modo"), Some("c"));
    assert!(!form.key(VK_END, false, false));
    assert!(form.key(VK_HOME, false, false));
    assert_eq!(form.value("modo"), Some("a"));
}

#[test]
fn portapapeles_en_formulario() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    assert_eq!(form.copy(), None);
    assert_eq!(form.cut(), None);
    assert!(!form.paste("x"));
    form.layout_hits(&desc, AREA);
    let (x, y) = field_center(&form, 0);
    form.click(x, y);
    assert!(form.paste("hola mundo"));
    assert_eq!(form.value("nombre"), Some("hola mundo"));
    assert!(form.key(0x41, true, false));
    assert_eq!(form.copy().as_deref(), Some("hola mundo"));
    assert_eq!(form.cut().as_deref(), Some("hola mundo"));
    assert_eq!(form.value("nombre"), Some(""));
    assert!(form.paste("adiós"));
    assert_eq!(form.value("nombre"), Some("adiós"));
    // Un campo que no es de texto no expone portapapeles.
    let (ax, ay) = field_center(&form, 2);
    form.click(ax, ay);
    assert_eq!(form.copy(), None);
    assert_eq!(form.cut(), None);
    assert!(!form.paste("x"));
    assert_eq!(form.value("activo"), Some("false"));
}

#[test]
fn tab_recorre_campos_y_blink() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    assert_eq!(form.focused(), None);
    assert!(form.key(VK_TAB, false, false));
    assert_eq!(form.focused(), Some("nombre"));
    assert!(form.focus_next());
    assert_eq!(form.focused(), Some("notas"));
    assert!(form.focus_prev());
    assert_eq!(form.focused(), Some("nombre"));
    assert!(form.focus_prev());
    assert_eq!(form.focused(), Some("salida"));
    assert!(form.key(VK_TAB, false, false));
    assert_eq!(form.focused(), Some("nombre"));
    assert!(form.key(VK_TAB, false, true));
    assert_eq!(form.focused(), Some("salida"));

    // Un desplegable abierto se cierra con Escape.
    form.layout_hits(&desc, AREA);
    let (px, py) = field_center(&form, 4);
    form.click(px, py);
    form.layout_hits(&desc, AREA);
    assert!(find_rect(&form, FORM_OPTION, option_extra(4, 0)).is_some());
    assert!(form.key(VK_ESCAPE, false, false));
    assert!(!form.key(VK_ESCAPE, false, false));

    let empty = build(Vec::new());
    let mut blank = FormState::new(&empty);
    assert!(!blank.focus_next());
    assert!(!blank.focus_prev());
    assert!(!blank.key(VK_TAB, false, false));
    assert_eq!(blank.to_input(&empty), ToolInput::new());
    blank.layout_hits(&empty, AREA);
    assert_eq!(blank.click(10.0, 10.0), None);

    form.set_blink(false);
    if let Control::Text(text) = &form.fields[0].control {
        assert!(!text.blink_on);
    }
    if let Control::Area(area) = &form.fields[1].control {
        assert!(!area.blink_on);
    }
    form.set_blink(true);
    if let Control::Text(text) = &form.fields[0].control {
        assert!(text.blink_on);
    }
}

#[test]
fn rueda_desplaza_y_recorta_regiones() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    let area = Rect::new(10.0, 20.0, 420.0, 400.0);
    form.layout_hits(&desc, area);
    assert!(form.content_h > area.h);
    assert!(!form.wheel(0, 400.0));
    assert!(form.wheel(-120, 400.0));
    assert_eq!(form.scroll, 56.0);
    form.layout_hits(&desc, area);
    // A medio scroll el primer campo aún asoma; su región queda recortada al área.
    let parcial = find_rect(&form, FORM_FIELD, 0).expect("asoma la parte inferior");
    assert_eq!(parcial.y, area.y);
    assert!(parcial.h < 38.0);
    // Con dos muescas el primer campo sale del área.
    assert!(form.wheel(-120, 400.0));
    assert_eq!(form.scroll, 112.0);
    form.layout_hits(&desc, area);
    assert_eq!(
        find_rect(&form, FORM_FIELD, 0),
        None,
        "el primer campo queda fuera del área"
    );
    let first = form
        .hits()
        .regions()
        .iter()
        .find(|region| region.id == FORM_FIELD)
        .map(|region| region.extra);
    assert!(first.is_some_and(|extra| extra > 0));
    // Límites: abajo no pasa del máximo y arriba vuelve a cero.
    assert!(form.wheel(-120 * 100, 400.0));
    assert_eq!(form.scroll, form.content_h - 400.0);
    assert!(!form.wheel(-120, 400.0));
    assert!(form.wheel(120 * 100, 400.0));
    assert_eq!(form.scroll, 0.0);
    assert!(!form.wheel(120, 400.0));

    // Un scroll fuera de rango se corrige al calcular el layout.
    form.scroll = 5000.0;
    form.layout_hits(&desc, AREA);
    assert_eq!(form.scroll, 0.0);
    let rect = find_rect(&form, FORM_FIELD, 0).unwrap();
    assert_eq!(rect.x, AREA.x + PAD_X);
    // En un área baja solo quedan las regiones de los campos que caben.
    form.layout_hits(&desc, Rect::new(0.0, 0.0, 420.0, 100.0));
    assert!(find_rect(&form, FORM_FIELD, 0).is_some());
    assert_eq!(find_rect(&form, FORM_FIELD, 8), None);
}

#[test]
fn reset_vuelve_a_los_defaults() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    let (x, y) = field_center(&form, 0);
    form.click(x, y);
    form.char_input('x');
    form.set_value("activo", "false");
    form.set_value("modo", "c");
    let (px, py) = field_center(&form, 4);
    form.click(px, py);
    form.wheel(-120, 300.0);
    assert_eq!(form.focused(), Some("pais"));
    assert_eq!(form.scroll, 56.0);
    form.reset(&desc);
    assert_eq!(form.focused(), None);
    assert_eq!(form.scroll, 0.0);
    assert!(form.hits().regions().is_empty());
    assert_eq!(form.value("nombre"), Some(""));
    assert_eq!(form.value("activo"), Some("true"));
    assert_eq!(form.value("modo"), Some("b"));
    assert_eq!(form.value("pais"), Some("v2"));
    // Sin layout previo no hay regiones que pulsar.
    assert_eq!(form.click(x, y), None);
}

#[test]
fn choice_sin_default_elige_la_primera_y_bool_sin_default_es_false() {
    let desc = build(vec![
        ToolField::new("opcion", FieldKind::Choice(THREE), "test.opcion"),
        ToolField::new("vacia", FieldKind::Choice(&[]), "test.vacia"),
        ToolField::new("entero", FieldKind::Integer, "test.entero").default_value("3"),
        ToolField::new("numero", FieldKind::Number, "test.numero"),
        ToolField::new("interruptor", FieldKind::Bool, "test.interruptor"),
    ]);
    let form = FormState::new(&desc);
    assert_eq!(form.value("opcion"), Some("a"));
    assert_eq!(form.value("vacia"), Some(""));
    assert_eq!(form.value("entero"), Some("3"));
    assert_eq!(form.value("numero"), Some(""));
    assert_eq!(form.value("interruptor"), Some("false"));
}

#[test]
fn clear_en_ruta_devuelve_clear_field_y_despues_desaparece() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    assert_eq!(
        find_rect(&form, FORM_CLEAR_FIELD, 5),
        None,
        "sin valor no hay ×"
    );
    form.set_value("archivo", r"C:\fotos\gato.png");
    form.layout_hits(&desc, AREA);
    let clear = find_rect(&form, FORM_CLEAR_FIELD, 5).expect("× con valor");
    assert_eq!((clear.w, clear.h), (24.0, 24.0));
    let (x, y) = center(clear);
    let field = find_rect(&form, FORM_FIELD, 5).unwrap();
    assert!(field.contains(x, y), "el × cae dentro del campo");
    // El × gana al campo aunque esté dentro de su rectángulo.
    assert_eq!(
        form.click(x, y),
        Some(FormAction::ClearField { field: "archivo" })
    );
    assert_eq!(form.focused(), Some("archivo"));
    // La app limpia el valor; la región × desaparece y el campo sigue abriendo el diálogo.
    form.set_value("archivo", "");
    form.layout_hits(&desc, AREA);
    assert_eq!(find_rect(&form, FORM_CLEAR_FIELD, 5), None);
    let (fx, fy) = field_center(&form, 5);
    assert_eq!(
        form.click(fx, fy),
        Some(FormAction::PickPath {
            field: "archivo",
            kind: PickKind::OpenFile
        })
    );
}

#[test]
fn clear_region_para_todas_las_rutas_con_valor() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    for (index, key, value) in [
        (5, "archivo", r"C:\a\uno.txt"),
        (6, "varios", "C:\\a\\uno.txt\nC:\\a\\dos.txt"),
        (7, "carpeta", r"C:\a"),
        (8, "salida", r"C:\a\salida.txt"),
    ] {
        form.set_value(key, value);
        form.layout_hits(&desc, AREA);
        let clear = find_rect(&form, FORM_CLEAR_FIELD, index as u64).expect("×");
        let (x, y) = center(clear);
        assert_eq!(
            form.click(x, y),
            Some(FormAction::ClearField { field: key })
        );
        form.set_value(key, "");
        form.layout_hits(&desc, AREA);
        assert_eq!(find_rect(&form, FORM_CLEAR_FIELD, index as u64), None);
    }
}

#[test]
fn region_de_pegar_solo_en_multilinea() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    let paste = find_rect(&form, FORM_PASTE, 1).expect("botón Pegar en notas");
    assert_eq!((paste.w, paste.h), (78.0, 24.0));
    let control = find_rect(&form, FORM_FIELD, 1).unwrap();
    assert!(paste.x >= control.x && paste.x + paste.w <= control.x + control.w);
    assert!(paste.y >= control.y && paste.y + paste.h <= control.y + control.h);
    for index in [0, 2, 3, 4, 5, 6, 7, 8] {
        assert_eq!(find_rect(&form, FORM_PASTE, index as u64), None);
    }
    // Si el campo queda fuera del área visible, su región de pegar también.
    form.layout_hits(&desc, Rect::new(0.0, 0.0, 420.0, 36.0));
    assert_eq!(find_rect(&form, FORM_PASTE, 1), None);
    assert_eq!(find_rect(&form, FORM_FIELD, 1), None);
}

#[test]
fn resumen_de_rutas_separa_nombre_carpeta_y_cuenta() {
    assert_eq!(split_path(r"C:\fotos\gato.png"), ("gato.png", r"C:\fotos"));
    assert_eq!(split_path("/home/ana/nota.txt"), ("nota.txt", "/home/ana"));
    assert_eq!(split_path("foto.png"), ("foto.png", ""));
    assert_eq!(
        split_path(r"C:\Users\me\Fotos\\"),
        ("Fotos", r"C:\Users\me")
    );
    assert_eq!(split_path("C:\\"), ("C:", ""));
    assert_eq!(split_path("   "), ("", ""));

    // Files con una ruta se muestra como archivo normal.
    let one = path_summary(
        r"C:\a\foto1.png",
        FieldKind::Files(FILTERS),
        "1 archivo",
        "archivos",
    )
    .unwrap();
    assert_eq!(one, ("foto1.png".to_string(), r"C:\a".to_string()));
    // Varias rutas: cuenta y primer nombre con puntos suspensivos.
    let many = path_summary(
        "C:\\a\\foto1.png\nC:\\a\\foto2.png\n\n",
        FieldKind::Files(FILTERS),
        "1 archivo",
        "archivos",
    )
    .unwrap();
    assert_eq!(many, ("2 archivos".to_string(), "foto1.png…".to_string()));
    // Un solo archivo en Files conserva el nombre real.
    let single = path_summary(
        "C:\\a\\foto1.png\n",
        FieldKind::Files(FILTERS),
        "1 archivo",
        "archivos",
    )
    .unwrap();
    assert_eq!(single, ("foto1.png".to_string(), r"C:\a".to_string()));
    // Vacío o solo espacios: sin resumen (se pinta el placeholder).
    assert_eq!(
        path_summary("  \n\n", FieldKind::File(FILTERS), "1 archivo", "archivos"),
        None
    );
    assert_eq!(files_count_label(1, "1 archivo", "archivos"), "1 archivo");
    assert_eq!(
        files_count_label(12, "1 archivo", "archivos"),
        "12 archivos"
    );
    assert_eq!(
        placeholder_key_for(FieldKind::Folder),
        Some(KEY_CHOOSE_FOLDER)
    );
    assert_eq!(placeholder_key_for(FieldKind::Text), None);
    assert!(is_path_kind(FieldKind::SaveFile(FILTERS)));
    assert!(!is_path_kind(FieldKind::Multiline));
}

#[test]
fn focus_field_e_insert_text_respetan_cursor_seleccion_y_tipo() {
    let desc = sample();
    let mut form = FormState::new(&desc);
    form.layout_hits(&desc, AREA);
    assert!(!form.focus_field("inexistente"));

    // insert_text enfoca el campo, inserta al final si estaba vacío y conserva el foco.
    assert!(form.insert_text("nombre", "hola"));
    assert_eq!(form.focused(), Some("nombre"));
    assert_eq!(form.value("nombre"), Some("hola"));
    assert!(!form.focus_field("nombre"), "ya tenía el foco");
    assert!(form.focus_field("notas"));
    assert_eq!(form.focused(), Some("notas"));

    // Respeta el caret: Inicio lleva el cursor al principio y la inserción va delante.
    assert!(form.insert_text("nombre", "!"));
    assert_eq!(form.focused(), Some("nombre"));
    assert_eq!(form.value("nombre"), Some("hola!"));
    assert!(form.key(VK_HOME, false, false));
    assert!(form.insert_text("nombre", ">"));
    assert_eq!(form.value("nombre"), Some(">hola!"));

    // Sustituye la selección y se deshace como un solo paso.
    assert!(form.key(0x41, true, false));
    assert!(form.insert_text("nombre", "adiós"));
    assert_eq!(form.value("nombre"), Some("adiós"));
    assert!(form.key(0x5A, true, false));
    assert_eq!(form.value("nombre"), Some(">hola!"));

    // Multilínea: inserta en el cursor; los campos que no son de texto no se tocan.
    assert!(form.insert_text("notas", "a"));
    assert_eq!(form.value("notas"), Some("a"));
    assert!(form.insert_text("notas", "\nb"));
    assert_eq!(form.value("notas"), Some("a\nb"));
    assert!(!form.insert_text("activo", "true"));
    assert_eq!(form.focused(), Some("notas"));
    assert!(!form.insert_text("modo", "a"));
    assert_eq!(form.focused(), Some("notas"));
    assert!(!form.insert_text("desconocido", "x"));
    assert!(!form.insert_text("nombre", ""));
    assert_eq!(form.value("nombre"), Some(">hola!"));
}

#[test]
fn geometria_de_botones_de_ruta_y_pegar() {
    let control = Rect::new(10.0, 20.0, 400.0, 38.0);
    let pick = path_pick_rect(control).unwrap();
    assert_eq!((pick.w, pick.h), (82.0, 26.0));
    assert_eq!(pick.x + pick.w, control.x + control.w - 6.0);
    let clear = path_clear_rect(control).unwrap();
    assert_eq!((clear.w, clear.h), (24.0, 24.0));
    assert!(clear.x + clear.w < pick.x);
    assert_eq!(path_pick_rect(Rect::new(0.0, 0.0, 120.0, 38.0)), None);
    assert_eq!(path_clear_rect(Rect::new(0.0, 0.0, 170.0, 38.0)), None);
    let area = Rect::new(10.0, 20.0, 400.0, 132.0);
    let paste = paste_button_rect(area).unwrap();
    assert_eq!((paste.w, paste.h), (78.0, 24.0));
    assert_eq!(paste.x + paste.w, area.x + area.w - 8.0);
    assert_eq!(paste.y, area.y + 8.0);
    assert_eq!(paste_button_rect(Rect::new(0.0, 0.0, 120.0, 132.0)), None);
    assert_eq!(paste_button_rect(Rect::new(0.0, 0.0, 400.0, 38.0)), None);
}
