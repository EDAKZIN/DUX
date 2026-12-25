use super::*;

#[test]
fn marca_de_actividad_expira() {
    assert!(!is_recent(0, 1));
    assert!(is_recent(15_000, 0));
    assert!(is_recent(15_000, 15_000));
    assert!(!is_recent(15_000, 15_001));
}
