use super::*;

#[test]
fn el_build_es_razonable() {
    assert!(build() >= 10000);
}
