use super::*;

#[test]
fn instantanea_por_defecto_esta_cerrada() {
    let snapshot = MediaSnapshot::default();
    assert_eq!(snapshot.status, PlaybackStatus::Closed);
    assert!(snapshot.title.is_empty());
    assert!(!snapshot.can_play);
    assert_eq!(snapshot.position_ms, 0);
    assert_eq!(snapshot.duration_ms, 0);
}
