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

/// Réplica reducida de una página Next.js que sirve el vídeo por XHR/HLS: el `<video>` solo
/// tiene póster y el medio viaja en los payloads RSC (`self.__next_f.push`) y en `ld+json`.
const NEXT_PAGE: &str = r##"<!DOCTYPE html>
<html><head>
  <meta property="og:image" content="https://videos.ejemplo.test/portada.webp">
</head><body>
  <video poster="https://stream.ejemplo.test/videos/000167/portada.webp" playsinline=""></video>
  <script>self.__next_f.push([1,"15:[\"$\",\"$L45\",\"224\",{\"src\":\"https:\/\/stream.ejemplo.test\/videos\/000167\/episodios\/000001\/926c\/g1\/index.m3u8\",\"episodeId\":224,\"poster\":\"https:\/\/stream.ejemplo.test\/videos\/000167\/portada.webp\"}]\n"])</script>
  <script>self.__next_f.push([1,"20:[{\"previewSrc\":\"https:\/\/stream.ejemplo.test\/videos\/000059\/episodios\/000001\/preview\/index.m3u8\"},{\"previewSrc\":\"https:\/\/stream.ejemplo.test\/videos\/000014\/episodios\/000001\/preview\/index.m3u8\"}]\n"])</script>
  <script type="application/ld+json">{"@type":"VideoObject","name":"Ejemplo","contentUrl":"https:\u002F\u002Fcdn.ejemplo.test\u002Fmedia\u002Fvideo.mp4","thumbnailUrl":"https:\u002F\u002Fcdn.ejemplo.test\u002Fthumb.jpg"}</script>
  <script>window.__DATA__={"file":"\/media\/relativo\/clip.webm","sources":[{"src":"\/audios\/cancion.mp3"}],"manifest":"/hls/master.mpd"};</script>
</body></html>"##;

#[test]
fn extrae_medios_de_payloads_nextjs_y_json_embebido() {
    let links = extract_resources(NEXT_PAGE, "https://ejemplo.test/seccion/pagina.html");
    let urls: Vec<&str> = links.iter().map(|link| link.url.as_str()).collect();
    assert_eq!(
        urls,
        vec![
            "https://videos.ejemplo.test/portada.webp",
            "https://stream.ejemplo.test/videos/000167/portada.webp",
            "https://stream.ejemplo.test/videos/000167/episodios/000001/926c/g1/index.m3u8",
            "https://cdn.ejemplo.test/media/video.mp4",
            "https://ejemplo.test/media/relativo/clip.webm",
            "https://ejemplo.test/audios/cancion.mp3",
            "https://ejemplo.test/hls/master.mpd",
        ]
    );
    assert_eq!(links[0].kind, DownloadKind::Images);
    assert_eq!(links[1].kind, DownloadKind::Images);
    assert_eq!(links[2].kind, DownloadKind::Video);
    assert_eq!(links[2].extension.as_deref(), Some("m3u8"));
    assert_eq!(links[3].kind, DownloadKind::Video);
    assert_eq!(links[3].extension.as_deref(), Some("mp4"));
    assert_eq!(links[4].kind, DownloadKind::Video);
    assert_eq!(links[5].kind, DownloadKind::Audio);
    assert_eq!(links[5].extension.as_deref(), Some("mp3"));
    assert_eq!(links[6].kind, DownloadKind::Video);
    assert!(
        links.iter().all(|link| !link.url.contains("preview")),
        "las vistas previas se descartan cuando hay medios reales"
    );

    // Si solo hay una vista previa, sí se ofrece.
    let only_preview =
        r#"<script>var data={"previewSrc":"https:\/\/x.test\/preview\/index.m3u8"};</script>"#;
    let links = extract_resources(only_preview, "https://x.test/");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].url, "https://x.test/preview/index.m3u8");
}

#[test]
fn extrae_endpoints_api_de_los_scripts() {
    let html = r##"<html><body>
<a href="/api/achievements/creador/alguien">perfil</a>
<img src="/api/banner/red">
<script>self.__next_f.push([1,"5:{\"href\":\"/api/no-seguir\",\"src\":\"/api/banner/red\"}\n"])</script>
<script>fetch('/api/reproductor/42').then(function(r){return r.json();});</script>
<script>fetch("https://otro.test/api/externo")</script>
<script>const x = "/api/segundo?token=abc";</script>
</body></html>"##;
    let endpoints = extract_api_endpoints(html, "https://ejemplo.test/videos/000167/001");
    assert_eq!(
        endpoints,
        vec![
            "https://ejemplo.test/api/banner/red".to_string(),
            "https://ejemplo.test/api/reproductor/42".to_string(),
            "https://ejemplo.test/api/segundo?token=abc".to_string(),
        ]
    );
}
