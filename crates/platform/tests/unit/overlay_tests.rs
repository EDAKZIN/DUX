use super::*;

#[test]
fn wm_char_admite_texto_y_retroceso() {
    assert_eq!(char_from_wparam(b'a' as u32), Some('a'));
    assert_eq!(char_from_wparam('ñ' as u32), Some('ñ'));
    assert_eq!(char_from_wparam('😀' as u32), Some('😀'));
    assert_eq!(char_from_wparam(0x08), Some('\u{8}'));
    assert_eq!(char_from_wparam(0x07), None);
    assert_eq!(char_from_wparam(0x09), None);
    assert_eq!(char_from_wparam(0x1B), None);
    assert_eq!(char_from_wparam(0x7F), None);
    assert_eq!(char_from_wparam(0xD800), None);
    assert_eq!(char_from_wparam(0x110000), None);
}
