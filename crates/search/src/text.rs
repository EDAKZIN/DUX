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
    let mut wanted = query.chars();
    let Some(mut next) = wanted.next() else {
        return false;
    };
    for word in candidate.split(|c: char| !c.is_alphanumeric()) {
        let Some(first) = word.chars().next() else {
            continue;
        };
        if first != next {
            return false;
        }
        match wanted.next() {
            Some(ch) => next = ch,
            None => return true,
        }
    }
    false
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

/// Puntúa una consulta ya plegada frente a un texto ya plegado (misma lógica que
/// [`score_match`], sin volver a normalizar en cada consulta).
pub(crate) fn score_match_folded(folded_query: &str, folded_candidate: &str) -> Option<f32> {
    if folded_query.is_empty() || folded_candidate.is_empty() {
        return None;
    }
    if let Some(score) = score_folded(folded_query, folded_candidate) {
        return Some(score);
    }
    folded_query.split_whitespace().nth(1)?;
    let mut total = 0.0;
    let mut count = 0usize;
    for token in folded_query.split_whitespace() {
        total += score_folded(token, folded_candidate)?;
        count += 1;
    }
    Some(total / count as f32 * 0.95)
}

/// Puntúa una consulta frente a un texto: exacto > empieza por > inicio de palabra >
/// contiene > iniciales. Con varias palabras exige que todas aparezcan.
pub fn score_match(query: &str, candidate: &str) -> Option<f32> {
    let folded_query = fold(query.trim());
    if folded_query.is_empty() {
        return None;
    }
    let folded_candidate = fold(candidate);
    score_match_folded(&folded_query, &folded_candidate)
}

#[cfg(test)]
#[path = "../tests/unit/text_tests.rs"]
mod tests;
