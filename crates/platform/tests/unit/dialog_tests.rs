use super::*;

#[test]
fn filtros_normalizan_extensiones() {
    let specs = filter_specs(&[
        ("Texto", &["txt", ".MD", "*.log", "TXT", ""] as &[&str]),
        ("Todos", &[] as &[&str]),
        ("Comodín", &["*.*", "*"] as &[&str]),
    ]);
    assert_eq!(
        specs,
        vec![
            ("Texto".to_string(), "*.txt;*.md;*.log".to_string()),
            ("Todos".to_string(), "*.*".to_string()),
            ("Comodín".to_string(), "*.*".to_string()),
        ]
    );
}

#[test]
fn filtros_vacios_o_sin_lista() {
    assert!(filter_specs(&[]).is_empty());
    let specs = filter_specs(&[("Solo nombre", &[""] as &[&str])]);
    assert_eq!(specs, vec![("Solo nombre".to_string(), "*.*".to_string())]);
}

#[test]
fn wide_null_termina_en_cero() {
    let wide = wide_null("añ");
    assert_eq!(wide, vec![0x61, 0xF1, 0]);
}
