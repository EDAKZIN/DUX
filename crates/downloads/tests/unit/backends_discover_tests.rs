
use super::*;

const PAGE: &str = r##"<!DOCTYPE html>
<html><head>
  <!-- <a href="/comentada.mp4">no</a> -->
  <meta property="og:video" content="/media/pelicula.mp4?x=1&amp;y=2">
  <meta property="og:image" content="https://cdn.test/portada.jpg">
  <meta name="twitter:image" content="//img.test/tw.jpg">
  <meta name="description" content="no es un recurso">
</head><body>
  <a href="documentos/informe.pdf">Informe</a>
  <a href="/otra/pagina.html">Página</a>
  <a href="javascript:void(0)">Nada</a>
  <a href="#arriba">Arriba</a>
  <a href="/stream/index.m3u8">Directo</a>
  <a href="https://otro.test/archivo.zip">Zip</a>
  <video controls poster='img/poster.png' src="media/clip.webm"></video>
  <video><source src="media/solo.mp4" type="video/mp4"><source src="media/solo.webm" type="video/webm"></video>
  <audio src="/sonidos/cancion.mp3"></audio>
  <img src="fotos/playa.jpg" alt="playa">
  <img src="data:image/png;base64,AAAA">
  <img src="fotos/playa.jpg">
  <img src="/stream/img.php?id=3">
  <embed src="/vistos/otro.swf">
  <a href="ftp://no.test/x.zip">ftp</a>
</body></html>"##;

#[test]
fn extrae_recursos_de_una_pagina() {
    let links = extract_resources(PAGE, "https://ejemplo.test/seccion/pagina.html");
    let urls: Vec<&str> = links.iter().map(|l| l.url.as_str()).collect();
    assert_eq!(
        urls,
        vec![
            "https://ejemplo.test/media/pelicula.mp4?x=1&y=2",
            "https://cdn.test/portada.jpg",
            "https://img.test/tw.jpg",
            "https://ejemplo.test/seccion/documentos/informe.pdf",
            "https://ejemplo.test/stream/index.m3u8",
            "https://otro.test/archivo.zip",
            "https://ejemplo.test/seccion/media/clip.webm",
            "https://ejemplo.test/seccion/img/poster.png",
            "https://ejemplo.test/seccion/media/solo.mp4",
            "https://ejemplo.test/seccion/media/solo.webm",
            "https://ejemplo.test/sonidos/cancion.mp3",
            "https://ejemplo.test/seccion/fotos/playa.jpg",
            "https://ejemplo.test/stream/img.php?id=3",
            "https://ejemplo.test/vistos/otro.swf",
        ]
    );
    let kinds: Vec<DownloadKind> = links.iter().map(|l| l.kind).collect();
    assert_eq!(kinds[0], DownloadKind::Video);
    assert_eq!(kinds[1], DownloadKind::Images);
    assert_eq!(kinds[3], DownloadKind::File);
    assert_eq!(kinds[4], DownloadKind::Video);
    assert_eq!(kinds[10], DownloadKind::Audio);
    assert_eq!(kinds[11], DownloadKind::Images);
    assert_eq!(links[0].label, "pelicula.mp4");
    assert_eq!(links[4].extension.as_deref(), Some("m3u8"));
    // No se duplica la imagen repetida.
    assert_eq!(
        links
            .iter()
            .filter(|l| l.url.ends_with("playa.jpg"))
            .count(),
        1
    );
}

#[test]
fn respeta_base_href_y_etiquetas_sin_comillas() {
    let html = r#"<head><base href="https://cdn.test/raiz/"></head>
            <body><img src=imagenes/a.png><a href=video.mp4>v</a></body>"#;
    let links = extract_resources(html, "https://ejemplo.test/pagina/");
    let urls: Vec<&str> = links.iter().map(|l| l.url.as_str()).collect();
    assert_eq!(
        urls,
        vec![
            "https://cdn.test/raiz/imagenes/a.png",
            "https://cdn.test/raiz/video.mp4"
        ]
    );
}

#[test]
fn pagina_sin_recursos_devuelve_vacio() {
    let links = extract_resources(
        "<html><body><p>Solo texto &amp; nada más</p></body></html>",
        "https://ejemplo.test/",
    );
    assert!(links.is_empty());
}

#[test]
fn decodifica_entidades_y_limita_cantidad() {
    let mut html = String::new();
    for index in 0..250 {
        html.push_str(&format!("<img src=\"/i/{index}.png?a=1&amp;b=2\">"));
    }
    let links = extract_resources(&html, "https://ejemplo.test/");
    assert_eq!(links.len(), MAX_RESOURCES);
    assert!(links[0].url.ends_with("?a=1&b=2"));
}
