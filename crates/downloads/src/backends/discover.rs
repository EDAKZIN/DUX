//! Descubrimiento de recursos descargables en páginas HTML.
//!
//! Parser HTML propio y sencillo (sin dependencias): extrae `<a href>`, `<video>`, `<audio>`,
//! `<source>`, `<img>`, `<embed>` y `<meta>` (Open Graph / Twitter), además de medios
//! incrustados en scripts/JSON (Next.js `__next_f`, `__NEXT_DATA__`, `application/ld+json`,
//! objetos con `file`/`src`/`url`/`playlist`...) y sigue endpoints XHR/JSON (`/api/...`)
//! de la misma página. Todas las URLs relativas se resuelven contra la base del documento.

use std::collections::HashSet;
use std::io::Read;
use std::time::Duration;

use dux_contracts::download::{DownloadError, DownloadKind};
use dux_contracts::task::Progress;
use ureq::ResponseExt;

use super::direct::extension_from_content_type;
use super::{
    has_direct_extension, http_agent, is_hls_url, is_http_url, kind_for_extension, resolve_url,
    url_extension,
};

/// Límite de HTML que se descarga para analizar una página.
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
/// Límite de recursos devueltos por página.
const MAX_RESOURCES: usize = 200;
/// Límite de la respuesta de un endpoint XHR/JSON seguido desde la página.
const MAX_API_BYTES: usize = 512 * 1024;
/// Número máximo de endpoints XHR/JSON consultados por página.
const MAX_API_REQUESTS: usize = 4;
/// Longitud máxima de una URL extraída de scripts/JSON.
const MAX_URL_LEN: usize = 2048;
/// Profundidad máxima al abrir JSON/JS embebido dentro de literales de script.
const MAX_EMBED_DEPTH: u32 = 4;
/// UA de navegador para seguir endpoints XHR/JSON de la propia página.
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

/// Enlace descargable encontrado en una página.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceLink {
    pub url: String,
    pub kind: DownloadKind,
    pub label: String,
    pub extension: Option<String>,
    /// Procede de una vista previa (`previewSrc`, `trailer`...): se descarta si hay medios reales.
    pub preview: bool,
}

fn decode_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" | "#x27" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match decoded {
            Some(ch) => {
                out.push(ch);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parsea una etiqueta HTML ya sin `<` ni `>` en `(nombre, atributos)`.
fn parse_tag(tag: &str) -> (String, Vec<(String, String)>) {
    let bytes = tag.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let name_start = index;
    while index < bytes.len()
        && !bytes[index].is_ascii_whitespace()
        && bytes[index] != b'/'
        && bytes[index] != b'>'
    {
        index += 1;
    }
    let name = tag[name_start..index].to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'/') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let key_start = index;
        while index < bytes.len()
            && !bytes[index].is_ascii_whitespace()
            && bytes[index] != b'='
            && bytes[index] != b'/'
        {
            index += 1;
        }
        let key = tag[key_start..index].to_ascii_lowercase();
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            if !key.is_empty() {
                attrs.push((key, String::new()));
            }
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let value;
        if index < bytes.len() && (bytes[index] == b'"' || bytes[index] == b'\'') {
            let quote = bytes[index];
            index += 1;
            let start = index;
            while index < bytes.len() && bytes[index] != quote {
                index += 1;
            }
            value = decode_entities(&tag[start..index]);
            if index < bytes.len() {
                index += 1;
            }
        } else {
            let start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() && bytes[index] != b'>'
            {
                index += 1;
            }
            value = decode_entities(&tag[start..index]);
        }
        if !key.is_empty() {
            attrs.push((key, value));
        }
    }
    (name, attrs)
}

/// Devuelve las etiquetas de un HTML ignorando comentarios.
fn scan_tags(html: &str) -> Vec<(String, Vec<(String, String)>)> {
    let bytes = html.as_bytes();
    let mut tags = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        if html[index..].starts_with("<!--") {
            match html[index + 4..].find("-->") {
                Some(end) => index += 4 + end + 3,
                None => break,
            }
            continue;
        }
        if html[index..].starts_with("<!") || html[index..].starts_with("<?") {
            match html[index..].find('>') {
                Some(end) => index += end + 1,
                None => break,
            }
            continue;
        }
        // Busca el cierre '>' respetando comillas simples y dobles.
        let mut cursor = index + 1;
        let mut quote: Option<u8> = None;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            match quote {
                Some(q) if byte == q => quote = None,
                Some(_) => {}
                None if byte == b'"' || byte == b'\'' => quote = Some(byte),
                None if byte == b'>' => break,
                None => {}
            }
            cursor += 1;
        }
        if cursor >= bytes.len() {
            break;
        }
        let tag = &html[index + 1..cursor];
        if !tag.is_empty() && (tag.as_bytes()[0].is_ascii_alphabetic() || tag.starts_with('/')) {
            let (name, attrs) = parse_tag(tag);
            if !name.is_empty() && !name.starts_with('/') {
                tags.push((name, attrs));
            }
        }
        index = cursor + 1;
    }
    tags
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn label_from_url(url: &str) -> String {
    if let Ok(parsed) = url::Url::parse(url) {
        if let Some(segment) = parsed.path_segments().and_then(|mut s| s.next_back())
            && !segment.is_empty()
        {
            return segment.to_string();
        }
        if let Some(host) = parsed.host_str() {
            return host.to_string();
        }
    }
    url.to_string()
}

fn is_skipped_reference(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    [
        "javascript:",
        "mailto:",
        "tel:",
        "data:",
        "blob:",
        "about:",
        "sms:",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

fn kind_for_reference(url: &str, fallback: DownloadKind) -> DownloadKind {
    if is_hls_url(url) {
        return DownloadKind::Video;
    }
    if url_extension(url).as_deref() == Some("mpd") {
        return DownloadKind::Video;
    }
    match url_extension(url) {
        Some(ext) => {
            let kind = kind_for_extension(&ext);
            if kind == DownloadKind::File && fallback != DownloadKind::File {
                fallback
            } else {
                kind
            }
        }
        None => fallback,
    }
}

/// Extrae los recursos descargables de un HTML y los resuelve contra `base_url`.
pub fn extract_resources(html: &str, base_url: &str) -> Vec<ResourceLink> {
    let tags = scan_tags(html);
    // Un `<base href>` de la página cambia la base de resolución.
    let mut base = base_url.to_string();
    for (name, attrs) in &tags {
        if name == "base" {
            if let Some(href) = attr(attrs, "href")
                && let Some(resolved) = resolve_url(base_url, href)
            {
                base = resolved;
            }
            break;
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut links: Vec<ResourceLink> = Vec::new();
    let mut push = |raw: &str, kind: DownloadKind, type_hint: Option<&str>| {
        if links.len() >= MAX_RESOURCES || is_skipped_reference(raw) {
            return;
        }
        let Some(url) = resolve_url(&base, raw) else {
            return;
        };
        if !seen.insert(url.clone()) {
            return;
        }
        let extension = url_extension(&url).or_else(|| {
            type_hint
                .and_then(extension_from_content_type)
                .map(String::from)
        });
        let kind = match &extension {
            Some(ext) if ext != "html" => kind_for_reference(&url, kind),
            _ => {
                if is_hls_url(&url) {
                    DownloadKind::Video
                } else {
                    kind
                }
            }
        };
        links.push(ResourceLink {
            label: label_from_url(&url),
            url,
            kind,
            extension,
            preview: false,
        });
    };

    for (name, attrs) in &tags {
        match name.as_str() {
            "a" | "area" => {
                if let Some(href) = attr(attrs, "href") {
                    let is_direct = is_hls_url(href.trim()) || {
                        resolve_url(&base, href)
                            .is_some_and(|url| has_direct_extension(&url) || is_hls_url(&url))
                    };
                    if is_direct {
                        push(href, kind_for_reference(href, DownloadKind::File), None);
                    }
                }
            }
            "video" => {
                if let Some(src) = attr(attrs, "src") {
                    push(src, DownloadKind::Video, None);
                }
                if let Some(poster) = attr(attrs, "poster") {
                    push(poster, DownloadKind::Images, None);
                }
            }
            "audio" => {
                if let Some(src) = attr(attrs, "src") {
                    push(src, DownloadKind::Audio, None);
                }
            }
            "source" => {
                if let Some(src) = attr(attrs, "src") {
                    let type_hint = attr(attrs, "type");
                    let fallback = type_hint
                        .and_then(extension_from_content_type)
                        .map(kind_for_extension)
                        .unwrap_or(DownloadKind::File);
                    push(src, fallback, type_hint);
                }
            }
            "img" => {
                if let Some(src) = attr(attrs, "src") {
                    push(src, DownloadKind::Images, None);
                }
            }
            "embed" => {
                if let Some(src) = attr(attrs, "src") {
                    push(src, DownloadKind::Video, None);
                }
            }
            "meta" => {
                let key = attr(attrs, "property")
                    .or_else(|| attr(attrs, "name"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let kind = match key.as_str() {
                    "og:video"
                    | "og:video:url"
                    | "og:video:secure_url"
                    | "og:video:type"
                    | "twitter:player:stream" => DownloadKind::Video,
                    "og:audio" | "og:audio:url" | "og:audio:secure_url" => DownloadKind::Audio,
                    "og:image"
                    | "og:image:url"
                    | "og:image:secure_url"
                    | "twitter:image"
                    | "twitter:image:src" => DownloadKind::Images,
                    _ => continue,
                };
                if key.ends_with(":type") {
                    continue;
                }
                if let Some(content) = attr(attrs, "content") {
                    push(content, kind, None);
                }
            }
            _ => {}
        }
    }
    let script_scan = scan_scripts(html, &base);
    for mut candidate in select_media(script_scan.media) {
        if links.len() >= MAX_RESOURCES {
            break;
        }
        if !seen.insert(candidate.url.clone()) {
            continue;
        }
        links.push(ResourceLink {
            label: label_from_url(&candidate.url),
            url: std::mem::take(&mut candidate.url),
            kind: candidate.kind,
            extension: Some(candidate.extension),
            preview: candidate.preview,
        });
    }
    links
}

/// Candidato de medio encontrado en un script o JSON embebido.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MediaCandidate {
    url: String,
    extension: String,
    kind: DownloadKind,
    /// Procede de una vista previa (`previewSrc`, `trailer`...): se descarta si hay medios reales.
    preview: bool,
}

/// Resultado de recorrer los scripts incrustados de una página.
#[derive(Debug, Default)]
struct ScriptScan {
    media: Vec<MediaCandidate>,
    /// Endpoints XHR/JSON de la misma página (`/api/...`), ya resueltos y sin duplicados.
    endpoints: Vec<String>,
}

/// Extensiones de audio/vídeo que se aceptan dentro de scripts o JSON (sin imágenes).
fn is_embedded_media_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "m3u8"
            | "m3u"
            | "mpd"
            | "mp4"
            | "mkv"
            | "webm"
            | "mov"
            | "m4v"
            | "avi"
            | "flv"
            | "ts"
            | "m2ts"
            | "mpg"
            | "mpeg"
            | "wmv"
            | "3gp"
            | "ogv"
            | "mp3"
            | "flac"
            | "wav"
            | "ogg"
            | "oga"
            | "opus"
            | "m4a"
            | "aac"
            | "wma"
            | "aiff"
            | "amr"
    )
}

/// Decodifica los escapes de un literal de cadena JavaScript/JSON (`\"`, `\/`, `\u002F`...).
/// La barra invertida se procesa en dos pasadas para dobles escapes (`\\u002F`).
fn decode_embedded_string(raw: &str) -> String {
    let mut current = raw.to_string();
    for _ in 0..2 {
        let next = unescape_embedded_once(&current);
        if next == current {
            break;
        }
        current = next;
    }
    current
}

fn unescape_embedded_once(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('/') => {
                chars.next();
                out.push('/');
            }
            Some('"') => {
                chars.next();
                out.push('"');
            }
            Some('\'') => {
                chars.next();
                out.push('\'');
            }
            // Se deja una barra para que una segunda pasada decodifique `\\u002F`.
            Some('\\') => {
                chars.next();
                out.push('\\');
            }
            Some('n') => {
                chars.next();
                out.push('\n');
            }
            Some('r') => {
                chars.next();
                out.push('\r');
            }
            Some('t') => {
                chars.next();
                out.push('\t');
            }
            Some('u') | Some('U') => {
                let mut probe = chars.clone();
                probe.next();
                let mut hex = String::with_capacity(4);
                for _ in 0..4 {
                    if let Some(ch) = probe.next() {
                        hex.push(ch);
                    }
                }
                let decoded = (hex.len() == 4 && hex.chars().all(|c| c.is_ascii_hexdigit()))
                    .then(|| u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32))
                    .flatten();
                match decoded {
                    Some(ch) => {
                        chars.next();
                        for _ in 0..4 {
                            chars.next();
                        }
                        out.push(ch);
                    }
                    None => out.push(ch),
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Clave JSON inmediatamente anterior a una cadena (`"src":"..."` → `src`).
fn key_before(text: &str, quote_start: usize) -> Option<String> {
    let before = text.get(..quote_start)?;
    let bytes = before.as_bytes();
    let mut index = bytes.len();
    while index > 0 && (bytes[index - 1].is_ascii_whitespace() || bytes[index - 1] == b':') {
        index -= 1;
    }
    if index == 0 {
        return None;
    }
    let quote = bytes[index - 1];
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let end = index - 1;
    let mut start = end;
    while start > 0 && bytes[start - 1] != quote && !bytes[start - 1].is_ascii_whitespace() {
        start -= 1;
    }
    (start < end).then(|| before[start..end].to_string())
}

/// Contexto anterior a `pos` (sin cortar caracteres UTF-8) para detectar claves de vista previa.
fn context_before(text: &str, pos: usize, max_bytes: usize) -> &str {
    let mut start = pos.saturating_sub(max_bytes);
    while start < pos && !text.is_char_boundary(start) {
        start += 1;
    }
    text.get(start..pos).unwrap_or("")
}

fn looks_like_preview(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["preview", "trailer", "thumb", "teaser"]
        .iter()
        .any(|word| lower.contains(word))
}

fn key_is_navigation(key: &str) -> bool {
    matches!(key, "href" | "action" | "formaction" | "poster" | "srcset")
}

fn same_origin(a: &str, b: &str) -> bool {
    match (url::Url::parse(a), url::Url::parse(b)) {
        (Ok(left), Ok(right)) => {
            matches!(left.scheme(), "http" | "https") && left.origin() == right.origin()
        }
        _ => false,
    }
}

/// Resuelve una URL candidata (absoluta o relativa) y la acepta solo si es un medio conocido.
fn resolve_media_candidate(raw: &str, base: &str) -> Option<MediaCandidate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_LEN {
        return None;
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let absolute = lower.starts_with("http://") || lower.starts_with("https://");
    let relative = trimmed.starts_with("//")
        || trimmed.starts_with('/')
        || trimmed.starts_with("./")
        || trimmed.starts_with("../");
    if !absolute && !relative {
        return None;
    }
    let resolved = if absolute {
        url::Url::parse(trimmed).ok()?.to_string()
    } else {
        resolve_url(base, trimmed)?
    };
    if is_skipped_reference(&resolved) {
        return None;
    }
    let extension = url_extension(&resolved)?;
    if !is_embedded_media_extension(&extension) {
        return None;
    }
    let kind = if is_hls_url(&resolved) || extension == "mpd" {
        DownloadKind::Video
    } else {
        kind_for_extension(&extension)
    };
    Some(MediaCandidate {
        url: resolved,
        extension,
        kind,
        preview: false,
    })
}

fn consider_literal(
    decoded: &str,
    key_lower: &str,
    context: &str,
    base: &str,
    scan: &mut ScriptScan,
) {
    let trimmed = decoded.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_LEN {
        return;
    }
    if trimmed.starts_with("/api/")
        && !key_is_navigation(key_lower)
        && !trimmed.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '"' | '\'' | '<' | '>' | '\\' | '$' | '{' | '}')
        })
        && let Some(resolved) = resolve_url(base, trimmed)
        && same_origin(base, &resolved)
        && !scan.endpoints.contains(&resolved)
    {
        scan.endpoints.push(resolved);
    }
    if let Some(mut candidate) = resolve_media_candidate(trimmed, base) {
        candidate.preview = looks_like_preview(key_lower) || looks_like_preview(context);
        scan.media.push(candidate);
    }
}

/// Recorre los literales de cadena (respetando escapes) y, si contienen JSON/JS embebido
/// (payloads RSC de Next.js, `__NEXT_DATA__`, `ld+json`...), los examina recursivamente.
fn scan_logical_text(text: &str, base: &str, depth: u32, scan: &mut ScriptScan) {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let quote = bytes[index];
        if quote != b'"' && quote != b'\'' && quote != b'`' {
            index += 1;
            continue;
        }
        let start = index + 1;
        let mut end = start;
        while end < bytes.len() {
            if bytes[end] == b'\\' {
                end += 1;
                if end < bytes.len() {
                    let next = text[end..].chars().next();
                    end += next.map_or(1, char::len_utf8);
                }
                continue;
            }
            if bytes[end] == quote {
                break;
            }
            end += 1;
        }
        if end >= bytes.len() {
            break;
        }
        let raw = &text[start..end];
        let decoded = decode_embedded_string(raw);
        let key_lower = key_before(text, index)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let context = context_before(text, index, 32);
        consider_literal(&decoded, &key_lower, context, base, scan);
        // Un literal con escapes puede contener a su vez JSON/JS con comillas propias.
        if depth < MAX_EMBED_DEPTH
            && raw.contains('\\')
            && decoded
                .bytes()
                .any(|byte| matches!(byte, b'"' | b'\'' | b'`'))
        {
            scan_logical_text(&decoded, base, depth + 1, scan);
        }
        index = end + 1;
    }
}

/// Busca medios y endpoints `/api/...` en un texto de script o JSON.
fn scan_embedded_text(text: &str, base: &str) -> ScriptScan {
    let mut scan = ScriptScan::default();
    scan_logical_text(text, base, 0, &mut scan);
    // URLs absolutas sin comillas (JS mínimo, `url(...)` en CSS...).
    for marker in ["https://", "http://"] {
        let mut offset = 0usize;
        while let Some(found) = text[offset..].find(marker) {
            let start = offset + found;
            let rest = &text[start..];
            let len = rest
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            '"' | '\'' | '`' | '<' | '>' | '\\' | '(' | ')' | '[' | ']' | '{' | '}'
                        )
                })
                .unwrap_or(rest.len());
            let raw = rest[..len].trim_end_matches([',', ';', '.', ':']);
            let preview = looks_like_preview(context_before(text, start, 32));
            if let Some(mut candidate) = resolve_media_candidate(raw, base) {
                candidate.preview = preview;
                scan.media.push(candidate);
            }
            offset = start + len.max(1);
        }
    }
    scan
}

/// Descarta vistas previas cuando hay medios reales y elimina duplicados por URL.
fn select_media(candidates: Vec<MediaCandidate>) -> Vec<MediaCandidate> {
    let has_main = candidates.iter().any(|candidate| !candidate.preview);
    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter(|candidate| !candidate.preview || !has_main)
        .filter(|candidate| seen.insert(candidate.url.clone()))
        .collect()
}

/// Devuelve el contenido de los `<script>` incrustados (sin `src`).
fn inline_scripts(html: &str) -> Vec<&str> {
    let lower = html.to_ascii_lowercase();
    let mut scripts = Vec::new();
    let mut index = 0usize;
    while let Some(found) = lower[index..].find("<script") {
        let start = index + found;
        let after = start + "<script".len();
        let Some(end_tag) = html[after..].find('>') else {
            break;
        };
        let tag_end = after + end_tag;
        let tag = &html[after..tag_end];
        let body_start = tag_end + 1;
        if tag.trim_end().ends_with('/') {
            index = body_start;
            continue;
        }
        let Some(close) = lower[body_start..].find("</script") else {
            break;
        };
        let body = &html[body_start..body_start + close];
        if !tag.to_ascii_lowercase().contains("src=") {
            scripts.push(body);
        }
        index = body_start + close + "</script".len();
    }
    scripts
}

/// Recorre todos los scripts incrustados de la página y reúne medios y endpoints.
fn scan_scripts(html: &str, base: &str) -> ScriptScan {
    let mut result = ScriptScan::default();
    for body in inline_scripts(html) {
        let scan = scan_embedded_text(body, base);
        result.media.extend(scan.media);
        for endpoint in scan.endpoints {
            if !result.endpoints.contains(&endpoint) {
                result.endpoints.push(endpoint);
            }
        }
    }
    result
}

/// Endpoints XHR/JSON (`/api/...`) de la misma página citados dentro de sus scripts.
pub(crate) fn extract_api_endpoints(html: &str, base: &str) -> Vec<String> {
    scan_scripts(html, base).endpoints
}

/// Lee como máximo `limit` bytes respetando la cancelación.
fn read_limited(
    reader: &mut dyn Read,
    limit: usize,
    ctx: &dyn Progress,
) -> Result<Vec<u8>, DownloadError> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        if ctx.is_cancelled() {
            return Err(DownloadError::new("cancelado"));
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = limit.saturating_sub(bytes.len());
                bytes.extend_from_slice(&buffer[..n.min(remaining)]);
                if bytes.len() >= limit {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(DownloadError::new(format!("se cortó la descarga: {error}")));
            }
        }
    }
    Ok(bytes)
}

fn browser_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .user_agent(BROWSER_USER_AGENT)
        .build()
        .into()
}

/// Consulta un endpoint XHR/JSON de la página y extrae los medios que referencia.
fn follow_api_endpoint(
    agent: &ureq::Agent,
    endpoint: &str,
    ctx: &dyn Progress,
) -> Result<Vec<ResourceLink>, DownloadError> {
    if ctx.is_cancelled() {
        return Err(DownloadError::new("cancelado"));
    }
    let Ok(mut response) = agent
        .get(endpoint)
        .header("Accept", "application/json, text/plain, */*")
        .call()
    else {
        return Ok(Vec::new());
    };
    if !(200..300).contains(&response.status().as_u16()) {
        return Ok(Vec::new());
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if let Some(content_type) = &content_type {
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        // Solo texto/JSON/XML; imágenes, vídeo, HTML u otros binarios se ignoran.
        let textual = (mime.starts_with("text/") && mime != "text/html")
            || mime.contains("json")
            || mime.contains("javascript")
            || mime.contains("xml");
        if !textual || looks_binary_content_type(content_type) {
            return Ok(Vec::new());
        }
    }
    let bytes = match read_limited(&mut response.body_mut().as_reader(), MAX_API_BYTES, ctx) {
        Ok(bytes) => bytes,
        Err(error) if ctx.is_cancelled() => return Err(error),
        Err(_) => return Ok(Vec::new()),
    };
    let text = String::from_utf8_lossy(&bytes);
    let scan = scan_embedded_text(&text, endpoint);
    Ok(select_media(scan.media)
        .into_iter()
        .map(|candidate| ResourceLink {
            label: label_from_url(&candidate.url),
            url: candidate.url,
            kind: candidate.kind,
            extension: Some(candidate.extension),
            preview: candidate.preview,
        })
        .collect())
}

fn looks_binary_content_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    mime.starts_with("image/")
        || mime.starts_with("video/")
        || mime.starts_with("audio/")
        || mime.starts_with("font/")
        || matches!(
            mime.as_str(),
            "application/pdf"
                | "application/zip"
                | "application/octet-stream"
                | "application/x-msdownload"
        )
}

/// Descarga una página HTML y devuelve sus recursos descargables ya resueltos.
pub fn detect_resources(url: &str, ctx: &dyn Progress) -> Result<Vec<ResourceLink>, DownloadError> {
    if ctx.is_cancelled() {
        return Err(DownloadError::new("cancelado"));
    }
    if !is_http_url(url) {
        return Err(DownloadError::new(format!(
            "solo se admiten URLs http o https: {url}"
        )));
    }
    let agent = http_agent();
    let mut response = agent
        .get(url.trim())
        .call()
        .map_err(|error| DownloadError::new(format!("no se pudo descargar la página: {error}")))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(DownloadError::new(format!(
            "la página respondió {status} ({})",
            response
                .status()
                .canonical_reason()
                .unwrap_or("sin descripción")
        )));
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    if let Some(content_type) = &content_type
        && looks_binary_content_type(content_type)
    {
        return Err(DownloadError::new(format!(
            "la URL no es una página HTML (Content-Type: {content_type})"
        )));
    }
    let base = response.get_uri().to_string();
    let bytes = read_limited(&mut response.body_mut().as_reader(), MAX_HTML_BYTES, ctx)?;
    let html = String::from_utf8_lossy(&bytes);
    let mut links = extract_resources(&html, &base);
    let mut seen: HashSet<String> = links.iter().map(|link| link.url.clone()).collect();
    let endpoints = extract_api_endpoints(&html, &base);
    if !endpoints.is_empty() {
        let agent = browser_agent();
        for endpoint in endpoints.into_iter().take(MAX_API_REQUESTS) {
            if ctx.is_cancelled() {
                return Err(DownloadError::new("cancelado"));
            }
            let found = match follow_api_endpoint(&agent, &endpoint, ctx) {
                Ok(found) => found,
                Err(_) if ctx.is_cancelled() => return Err(DownloadError::new("cancelado")),
                Err(_) => continue,
            };
            for link in found {
                if links.len() + 1 >= MAX_RESOURCES {
                    break;
                }
                if seen.insert(link.url.clone()) {
                    links.push(link);
                }
            }
        }
    }
    // Si alguna fuente (HTML o XHR) aporta medios reales, se descartan las vistas previas y
    // las imágenes sueltas de la página (logos, portadas, iconos): en una página con vídeo o
    // audio solo se ofrecen los medios y los archivos, no la decoración.
    let has_main_media = links.iter().any(|link| {
        !link.preview && matches!(link.kind, DownloadKind::Video | DownloadKind::Audio)
    });
    if has_main_media {
        links.retain(|link| !link.preview && !matches!(link.kind, DownloadKind::Images));
    }
    // Con varios recursos se ofrece además una entrada de lista que los descarga todos.
    if links.len() >= 2 && links.len() < MAX_RESOURCES {
        let count = links.len();
        links.push(ResourceLink {
            url: base,
            kind: DownloadKind::Playlist,
            label: format!("Lista ({count})"),
            extension: None,
            preview: false,
        });
    }
    Ok(links)
}

#[cfg(test)]
#[path = "../../tests/unit/backends_discover_tests.rs"]
mod tests;
