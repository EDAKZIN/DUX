use super::*;

const MONITOR: RECT = RECT {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
};

#[test]
fn cada_anclaje_respeta_su_margen_en_el_monitor() {
    assert_eq!(
        anchor_origin(Anchor::TopCenter, MONITOR, 300, 34, 1.0),
        (810, 44)
    );
    assert_eq!(
        anchor_origin(Anchor::TopRight, MONITOR, 300, 34, 1.0),
        (1604, 16)
    );
    assert_eq!(
        anchor_origin(Anchor::BottomRight, MONITOR, 300, 34, 1.0),
        (1596, 1022)
    );
    assert_eq!(
        anchor_origin(Anchor::BottomLeft, MONITOR, 300, 34, 1.0),
        (24, 1022)
    );
    assert_eq!(
        anchor_origin(Anchor::TopRight, MONITOR, 450, 51, 1.5),
        (1446, 24)
    );
}
