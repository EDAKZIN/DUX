use super::*;

#[test]
fn solo_el_clic_derecho_o_doble_abre_el_menu() {
    assert!(opens_menu(WM_RBUTTONUP));
    assert!(opens_menu(WM_CONTEXTMENU));
    assert!(opens_menu(WM_LBUTTONDBLCLK));
    assert!(!opens_menu(WM_APP));
}

#[test]
fn las_entradas_distinguen_item_y_separador() {
    let item = MenuEntry::item(4, "Salir", false);
    assert_eq!(item.command, 4);
    assert_eq!(item.label, "Salir");
    assert!(!item.checked);
    let separator = MenuEntry::separator();
    assert_eq!(separator.command, 0);
    assert!(!separator.checked);
}
