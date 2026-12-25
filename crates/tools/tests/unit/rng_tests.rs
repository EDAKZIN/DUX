use super::*;

#[test]
fn secuencia_determinista_y_variada() {
    let mut a = Rng::from_seed(42);
    let mut b = Rng::from_seed(42);
    let first = a.next_u64();
    assert_eq!(first, b.next_u64());
    assert_ne!(first, a.next_u64());
    for _ in 0..100 {
        assert!(a.below(5) < 5);
    }
    assert_eq!(a.below(0), 0);
}

#[test]
fn semillas_seguidas_no_se_repiten() {
    let first = seed();
    let second = seed();
    assert_ne!(first, second);
    assert_ne!(first, 0);
}
