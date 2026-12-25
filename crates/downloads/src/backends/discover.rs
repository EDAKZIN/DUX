//! Descubrimiento de recursos descargables en páginas HTML.
//!
//! Parser HTML propio y sencillo (sin dependencias): extrae `<a href>`, `<video>`, `<audio>`,
//! `<source>`, `<img>`, `<embed>` y `<meta>` (Open Graph / Twitter) y resuelve URLs relativas.

use std::collections::HashSet;
use std::io::Read;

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

/// Enlace descargable encontrado en una página.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceLink {
    pub url: String,
    pub kind: DownloadKind,
    pub label: String,
    pub extension: Option<String>,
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
    links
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
    let mut reader = response.body_mut().as_reader();
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        if ctx.is_cancelled() {
            return Err(DownloadError::new("cancelado"));
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = MAX_HTML_BYTES.saturating_sub(bytes.len());
                bytes.extend_from_slice(&buffer[..n.min(remaining)]);
                if bytes.len() >= MAX_HTML_BYTES {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(DownloadError::new(format!(
                    "se cortó la descarga de la página: {error}"
                )));
            }
        }
    }
    let html = String::from_utf8_lossy(&bytes);
    Ok(extract_resources(&html, &base))
}

#[cfg(test)]
#[path = "../../tests/unit/backends_discover_tests.rs"]
mod tests;
