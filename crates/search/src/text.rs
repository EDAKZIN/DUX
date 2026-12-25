//! Normalización de texto y puntuación compartida por los proveedores.

/// Pasa a minúsculas y quita diacríticos para comparar textos en español e inglés.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars().flat_map(char::to_lowercase) {
        out.push(match ch {
            'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            other => other,
        });
    }
    out
}

/// Traduce una clave de i18n; si aún no está en los catálogos usa el texto de respaldo.
pub(crate) fn t_or(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

fn initials_match(candidate: &str, query: &str) -> bool {
    let mut initials = String::new();
    for word in candidate.split(|c: char| !c.is_alphanumeric()) {
        if let Some(first) = word.chars().next() {
            initials.push(first);
        }
    }
    !initials.is_empty() && initials.starts_with(query)
}

/// Puntúa una consulta ya plegada con [`fold`] frente a un texto ya plegado.
pub(crate) fn score_folded(query: &str, candidate: &str) -> Option<f32> {
    let query = query.trim();
    if query.is_empty() || candidate.is_empty() {
        return None;
    }
    if candidate == query {
        return Some(1.0);
    }
    let extra = candidate
        .chars()
        .count()
        .saturating_sub(query.chars().count());
    let penalty = (extra as f32 * 0.0005).min(0.04);
    if candidate.starts_with(query) {
        return Some(0.92 - penalty);
    }
    if candidate
        .split_whitespace()
        .any(|word| word.starts_with(query))
    {
        return Some(0.84 - penalty);
    }
    if candidate.contains(query) {
        return Some(0.72 - penalty);
    }
    if initials_match(candidate, query) {
        return Some(0.62 - penalty);
    }
    None
}

/// Puntúa una consulta frente a un texto: exacto > empieza por > inicio de palabra >
/// contiene > iniciales. Con varias palabras exige que todas aparezcan.
pub fn score_match(query: &str, candidate: &str) -> Option<f32> {
    let folded_query = fold(query.trim());
    if folded_query.is_empty() {
        return None;
    }
    let folded_candidate = fold(candidate);
    if folded_candidate.is_empty() {
        return None;
    }
    if let Some(score) = score_folded(&folded_query, &folded_candidate) {
        return Some(score);
    }
    let tokens: Vec<&str> = folded_query.split_whitespace().collect();
    if tokens.len() < 2 {
        return None;
    }
    let mut total = 0.0;
    for token in &tokens {
        total += score_folded(token, &folded_candidate)?;
    }
    Some(total / tokens.len() as f32 * 0.95)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pliega_tildes_y_mayusculas() {
        assert_eq!(fold("Configuración RÁPIDA"), "configuracion rapida");
        assert_eq!(fold("Ñandú"), "nandu");
        assert_eq!(fold("Código"), "codigo");
    }

    #[test]
    fn ordena_exacto_empieza_contiene_iniciales() {
        let exacto = score_match("notas", "Notas").unwrap();
        let empieza = score_match("not", "Notas").unwrap();
        let contiene = score_match("ota", "Notas").unwrap();
        let iniciales = score_match("adp", "Ajustes del Panel").unwrap();
        assert!(exacto > empieza);
        assert!(empieza > contiene);
        assert!(contiene > iniciales);
        assert!(score_match("vsc", "Visual Studio Code").is_some());
        assert!(score_match("zzz", "Notas").is_none());
    }

    #[test]
    fn ignora_tildes_en_la_busqueda() {
        let con_tilde = score_match("configuración", "Configuracion").unwrap();
        let sin_tilde = score_match("configuracion", "Configuración").unwrap();
        assert!(con_tilde > 0.9);
        assert_eq!(con_tilde, sin_tilde);
    }

    #[test]
    fn varias_palabras_deben_aparecer_todas() {
        assert!(score_match("visual code", "Visual Studio Code").is_some());
        assert!(score_match("visual rust", "Visual Studio Code").is_none());
    }

    #[test]
    fn consulta_vacia_no_puntua() {
        assert!(score_match("", "Notas").is_none());
        assert!(score_match("   ", "Notas").is_none());
    }
}
