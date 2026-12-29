use super::*;

fn edit(text: &str) -> TextEdit {
    TextEdit::new(true).with_text(text)
}

#[test]
fn insercion_basica_y_cursor() {
    let mut e = TextEdit::new(true);
    assert!(e.insert_char('h'));
    assert!(e.insert_char('o'));
    assert!(e.insert_char('l'));
    assert!(e.insert_char('a'));
    assert_eq!(e.text(), "hola");
    assert_eq!(e.cursor(), 4);
    assert!(!e.has_selection());
    assert!(!e.insert_char('\n'));
    assert!(!e.insert_char('\r'));
    assert!(!e.insert_char('\0'));
    assert_eq!(e.text(), "hola");
}

#[test]
fn insertar_en_medio_y_unicode() {
    let mut e = edit("añ");
    assert_eq!(e.cursor(), "añ".len());
    assert!(e.key(Key::Left, false, false));
    assert_eq!(e.cursor(), 1);
    assert!(e.insert_char('😀'));
    assert_eq!(e.text(), "a😀ñ");
    assert_eq!(e.cursor(), 1 + 4);
    // Retroceder borra el emoji completo, no bytes sueltos.
    assert!(e.key(Key::Backspace, false, false));
    assert_eq!(e.text(), "añ");
    assert_eq!(e.cursor(), 1);
    assert!(e.insert_char('ñ'));
    assert_eq!(e.text(), "aññ");
    assert!(e.text().is_char_boundary(e.cursor()));
}

#[test]
fn borrar_y_suprimir() {
    let mut e = edit("hola");
    assert!(e.key(Key::Backspace, false, false));
    assert_eq!(e.text(), "hol");
    // Suprimir al final no cambia nada.
    assert!(!e.key(Key::Delete, false, false));
    assert!(e.key(Key::Home, false, false));
    assert_eq!(e.cursor(), 0);
    assert!(!e.key(Key::Backspace, false, false));
    assert!(e.key(Key::Delete, false, false));
    assert_eq!(e.text(), "ol");
    assert_eq!(e.cursor(), 0);
}

#[test]
fn borrar_por_palabras_con_ctrl() {
    let mut e = edit("hola mundo cruel");
    assert!(e.key(Key::Backspace, true, false));
    assert_eq!(e.text(), "hola mundo ");
    assert!(e.key(Key::Backspace, true, false));
    assert_eq!(e.text(), "hola ");
    assert!(e.key(Key::Backspace, true, false));
    assert_eq!(e.text(), "");
    assert!(!e.key(Key::Backspace, true, false));

    let mut e = edit("uno dos tres");
    // Ctrl+Supr borra hasta el final de la palabra siguiente (sin los espacios previos).
    assert!(e.key(Key::Home, true, false));
    assert!(e.key(Key::Delete, true, false));
    assert_eq!(e.text(), " dos tres");
    assert!(e.key(Key::Delete, true, false));
    assert_eq!(e.text(), " tres");
    assert!(e.key(Key::Delete, true, false));
    assert_eq!(e.text(), "");
}

#[test]
fn movimientos_home_end_y_flechas() {
    let mut e = edit("abc");
    assert!(e.key(Key::Home, false, false));
    assert_eq!(e.cursor(), 0);
    assert!(e.key(Key::Right, false, false));
    assert_eq!(e.cursor(), 1);
    assert!(e.key(Key::End, false, false));
    assert_eq!(e.cursor(), 3);
    assert!(!e.key(Key::Right, false, false));
    assert!(e.key(Key::Home, true, false));
    assert_eq!(e.cursor(), 0);
    assert!(e.key(Key::End, true, false));
    assert_eq!(e.cursor(), 3);
    // En una línea, Arriba/Abajo no hacen nada.
    assert!(!e.key(Key::Up, false, false));
    assert!(!e.key(Key::Down, false, false));
}

#[test]
fn seleccion_con_shift_y_reemplazo() {
    let mut e = edit("hola");
    assert!(e.key(Key::Left, false, true));
    assert_eq!(e.selection(), Some((3, 4)));
    assert!(e.key(Key::Left, false, true));
    assert_eq!(e.selection(), Some((2, 4)));
    assert_eq!(e.copy().as_deref(), Some("la"));
    // Mayús y volver al ancla elimina la selección.
    assert!(e.key(Key::Right, false, true));
    assert!(e.key(Key::Right, false, true));
    assert!(!e.has_selection());
    // Selección hacia atrás y colapso sin Mayús al borde izquierdo.
    assert!(e.key(Key::Home, false, true));
    assert_eq!(e.selection(), Some((0, 4)));
    assert!(e.key(Key::Left, false, false));
    assert_eq!(e.cursor(), 0);
    assert!(!e.has_selection());
    // Escribir sustituye la selección.
    assert!(e.select_all());
    assert!(e.insert_char('X'));
    assert_eq!(e.text(), "X");
    assert_eq!(e.cursor(), 1);
}

#[test]
fn colapso_de_seleccion_a_la_derecha() {
    let mut e = edit("hola");
    assert!(e.key(Key::Home, false, true));
    assert_eq!(e.selection(), Some((0, 4)));
    assert!(e.key(Key::Right, false, false));
    assert_eq!(e.cursor(), 4);
    assert!(!e.has_selection());
}

#[test]
fn copiar_cortar_y_pegar() {
    let mut e = edit("hola mundo");
    assert_eq!(e.copy(), None);
    assert_eq!(e.cut(), None);
    assert!(e.key(Key::Home, false, false));
    for _ in 0..4 {
        assert!(e.key(Key::Right, false, true));
    }
    assert_eq!(e.selection(), Some((0, 4)));
    assert_eq!(e.copy().as_deref(), Some("hola"));
    assert_eq!(e.cut().as_deref(), Some("hola"));
    assert_eq!(e.text(), " mundo");
    assert_eq!(e.cursor(), 0);
    assert!(e.paste("adiós"));
    assert_eq!(e.text(), "adiós mundo");
    assert_eq!(e.cursor(), "adiós".len());
    assert!(!e.paste(""));
}

#[test]
fn pegar_en_una_linea_convierte_saltos() {
    let mut e = TextEdit::new(true);
    assert!(e.paste("uno\r\ndos\ntres"));
    assert_eq!(e.text(), "uno dos tres");
    // Los controles no imprimibles se descartan.
    assert!(e.paste("x\u{0007}y\u{0000}z"));
    assert_eq!(e.text(), "uno dos tresxyz");
    // Un salto suelto se convierte en espacio; solo retornos no insertan nada.
    assert!(e.paste("\r\n"));
    assert_eq!(e.text(), "uno dos tresxyz ");
    assert!(!e.paste("\r"));
    let e = TextEdit::new(true).with_text("a\nb");
    assert_eq!(e.text(), "a b");
    assert_eq!(e.cursor(), 3);
}

#[test]
fn insert_str_filtra_y_pega_en_multilinea() {
    let mut e = TextEdit::new(false);
    assert!(e.insert_str("línea 1\nlínea 2"));
    assert_eq!(e.text(), "línea 1\nlínea 2");
    assert!(e.paste("\n\r\nfin"));
    assert_eq!(e.text(), "línea 1\nlínea 2\n\nfin");
    assert!(!e.insert_str("\r"));
}

#[test]
fn multilinea_enter_y_navegacion_vertical() {
    let mut e = TextEdit::new(false).with_text("abc\nde\nfghij");
    assert_eq!(e.cursor(), 12);
    // Desde el final de "fghij" sube a "de" manteniendo la columna 5, limitada a 2.
    assert!(e.key(Key::Up, false, false));
    assert_eq!(e.cursor(), 6); // final de "de"
    assert!(e.key(Key::Up, false, false));
    assert_eq!(e.cursor(), 2); // columna 2 de "abc"
    // Ya en la primera línea no se mueve.
    assert!(!e.key(Key::Up, false, false));
    assert!(e.key(Key::Down, false, false));
    assert_eq!(e.cursor(), 6);
    assert!(e.key(Key::Down, false, false));
    assert_eq!(e.cursor(), 9); // columna 2 de "fghij"
    assert!(!e.key(Key::Down, false, false));

    // Columna por caracteres con Unicode.
    let mut e = TextEdit::new(false).with_text("ñ😀x\nab");
    assert!(e.key(Key::Home, false, false));
    assert!(e.key(Key::End, false, false));
    assert!(e.key(Key::Home, true, false));
    assert!(e.key(Key::Right, false, false));
    assert!(e.key(Key::Right, false, false)); // tras "ñ😀"
    assert!(e.key(Key::Down, false, false));
    assert_eq!(&e.text()[e.cursor()..], ""); // "ab" solo tiene 2 columnas
    assert_eq!(e.cursor(), e.text().len());

    // Enter inserta salto; en una línea no.
    let mut e = TextEdit::new(false).with_text("a");
    assert!(e.key(Key::Enter, false, false));
    assert_eq!(e.text(), "a\n");
    assert!(e.key(Key::Up, false, false));
    assert_eq!(e.cursor(), 0); // la segunda línea está vacía: columna 0 de "a"
    let mut simple = TextEdit::new(true).with_text("a");
    assert!(!simple.key(Key::Enter, false, false));
    assert_eq!(simple.text(), "a");
}

#[test]
fn seleccion_vertical_con_shift() {
    let mut e = TextEdit::new(false).with_text("abc\ndef");
    assert!(e.key(Key::Home, true, false));
    assert!(e.key(Key::Right, false, true));
    assert!(e.key(Key::Right, false, true));
    assert_eq!(e.selection(), Some((0, 2)));
    // Mayús+Abajo extiende desde el ancla 0 hasta la columna 2 de la línea siguiente.
    assert!(e.key(Key::Down, false, true));
    assert_eq!(e.selection(), Some((0, 6)));
    assert!(e.copy().as_deref().unwrap().contains('\n'));
}

#[test]
fn home_end_por_lineas() {
    let mut e = TextEdit::new(false).with_text("abc\ndef\nghi");
    assert!(e.key(Key::Home, false, false));
    assert_eq!(e.cursor(), 8);
    assert!(e.key(Key::End, false, false));
    assert_eq!(e.cursor(), 11);
    assert!(e.key(Key::Home, true, false));
    assert_eq!(e.cursor(), 0);
    assert!(e.key(Key::End, true, false));
    assert_eq!(e.cursor(), 11);
}

#[test]
fn deshacer_y_rehacer() {
    let mut e = TextEdit::new(true);
    assert!(!e.undo());
    assert!(!e.redo());
    e.insert_str("hola");
    e.insert_char('!');
    assert_eq!(e.text(), "hola!");
    assert!(e.undo());
    assert_eq!(e.text(), "hola");
    assert_eq!(e.cursor(), 4);
    assert!(e.undo());
    assert_eq!(e.text(), "");
    assert_eq!(e.cursor(), 0);
    assert!(!e.undo());
    assert!(e.redo());
    assert_eq!(e.text(), "hola");
    // Editar tras deshacer limpia el rehacer.
    assert!(e.insert_char('x'));
    assert!(!e.redo());
    assert!(e.undo());
    assert!(e.undo());
    assert_eq!(
        e.text(),
        "",
        "el historial conserva el estado anterior a 'hola'"
    );
}

#[test]
fn deshacer_incluye_borrado_corte_y_limpiar() {
    let mut e = edit("hola mundo");
    assert!(e.select_all());
    assert!(e.cut().is_some());
    assert_eq!(e.text(), "");
    assert!(e.undo());
    assert_eq!(e.text(), "hola mundo");
    assert!(e.clear());
    assert_eq!(e.text(), "");
    assert!(!e.clear());
    assert!(e.undo());
    assert_eq!(e.text(), "hola mundo");
    // set_text reinicia el historial.
    e.set_text("nuevo");
    assert!(!e.undo());
    assert_eq!(e.text(), "nuevo");
    assert_eq!(e.cursor(), 5);
}

#[test]
fn el_cursor_se_limita_al_deshacer() {
    let mut e = edit("abc");
    e.insert_char('d');
    assert_eq!(e.cursor(), 4);
    assert!(e.undo());
    assert_eq!(e.cursor(), 3);
    assert_eq!(e.text(), "abc");
}

#[test]
fn movimientos_por_palabras_con_ctrl() {
    let mut e = edit("uno dos  tres");
    assert!(e.key(Key::Left, true, false));
    assert_eq!(e.cursor(), 9);
    assert!(e.key(Key::Left, true, false));
    assert_eq!(e.cursor(), 4);
    assert!(e.key(Key::Left, true, false));
    assert_eq!(e.cursor(), 0);
    assert!(!e.key(Key::Left, true, false));
    assert!(e.key(Key::Right, true, false));
    assert_eq!(e.cursor(), 3);
    assert!(e.key(Key::Right, true, false));
    assert_eq!(e.cursor(), 7);
    assert!(e.key(Key::Right, true, false));
    assert_eq!(e.cursor(), 13);
}

#[test]
fn seleccion_normalizada_y_sin_texto() {
    let mut e = TextEdit::new(false);
    assert!(!e.select_all());
    assert!(!e.has_selection());
    assert_eq!(e.copy(), None);
    e.insert_char('a');
    assert!(e.select_all());
    // Mayús+Izquierda desde el final tras seleccionar todo mantiene selección parcial.
    assert!(e.key(Key::Left, false, true));
    assert_eq!(e.selection(), None);
    assert_eq!(e.cursor(), 0);
}

#[test]
fn cursor_visible_en_campo_y_area() {
    assert!(caret_visible(true, true));
    assert!(!caret_visible(true, false));
    assert!(!caret_visible(false, true));
    assert!(!caret_visible(false, false));

    let content = Rect::new(11.0, 11.0, 200.0, 36.0);
    // Campo vacío: el cursor queda al inicio del contenido.
    let vacio = field_caret_rect(content, 0.0, 0.0);
    assert_eq!(vacio.x, content.x);
    assert_eq!(vacio.w, CARET_W);
    assert!((1.5..=2.0).contains(&vacio.w));
    assert_eq!(vacio.h, LINE_HEIGHT);
    assert!(vacio.y >= content.y && vacio.y + vacio.h <= content.y + content.h);
    // Al final del texto, con scroll, el cursor sigue dentro del campo.
    let fin = field_caret_rect(content, 120.0, 30.0);
    assert_eq!(fin.x, content.x + 90.0);
    assert_eq!(fin.y, vacio.y);
    // Área de texto: primera línea vacía y fin de una línea con contenido.
    let area_vacia = area_caret_rect(40.0, 100.0, 0.0);
    assert_eq!(area_vacia.x, 40.0);
    assert_eq!(area_vacia.w, CARET_W);
    assert_eq!(area_vacia.y, 102.0);
    assert_eq!(area_vacia.h, LINE_HEIGHT - 4.0);
    let area_fin = area_caret_rect(40.0, 120.0, 55.0);
    assert_eq!(area_fin.x, 95.0);
    assert_eq!(area_fin.y, 122.0);
    assert_eq!(area_fin.h, LINE_HEIGHT - 4.0);
}

#[test]
fn campo_y_area_se_construyen() {
    let f = TextField::with_text(true, "abc");
    assert_eq!(f.edit.text(), "abc");
    assert!(f.blink_on);
    assert_eq!(f.scroll, 0.0);
    let mut a = TextArea::with_text("x\ny");
    assert!(a.edit.multiline());
    a.scroll_by(30.0);
    assert_eq!(a.scroll_y, 30.0);
    a.scroll_by(-100.0);
    assert_eq!(a.scroll_y, 0.0);
    let a = TextArea::default();
    assert!(a.edit.is_empty());
}

#[test]
fn frontera_mas_cercana_para_clic_en_texto() {
    // Prefijos de "abc" con anchuras 0, 5, 10 y 15.
    let prefixes = [0.0, 5.0, 10.0, 15.0];
    assert_eq!(nearest_boundary(&prefixes, -3.0), 0);
    assert_eq!(nearest_boundary(&prefixes, 2.0), 0);
    assert_eq!(nearest_boundary(&prefixes, 3.0), 1);
    assert_eq!(nearest_boundary(&prefixes, 8.0), 2);
    assert_eq!(nearest_boundary(&prefixes, 40.0), 3);
    assert_eq!(nearest_boundary(&[], 10.0), 0);
}
