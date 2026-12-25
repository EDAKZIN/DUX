
use super::*;

const MASTER: &str = "#EXTM3U
#EXT-X-VERSION:3
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"
360p/index.m3u8
#EXT-X-STREAM-INF:NAME=\"HD\",BANDWIDTH=5000000,RESOLUTION=1920x1080
hd/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720
https://cdn.test/720.m3u8
";

const MEDIA: &str = "#EXTM3U
#EXT-X-VERSION:7
#EXT-X-TARGETDURATION:4
#EXT-X-MEDIA-SEQUENCE:0
#EXT-X-MAP:URI=\"init.mp4\"
#EXT-X-KEY:METHOD=NONE
#EXTINF:4.0,
seg0.ts
#EXTINF:3.5,
sub/seg1.ts
#EXTINF:2.0,
https://otro.test/seg2.ts
#EXT-X-ENDLIST
";

#[test]
fn parsea_lista_maestra() {
    assert!(is_master_playlist(MASTER));
    let variants = parse_master_playlist(MASTER, "https://ejemplo.test/hls/master.m3u8");
    assert_eq!(variants.len(), 3);
    assert_eq!(variants[0].url, "https://ejemplo.test/hls/360p/index.m3u8");
    assert_eq!(variants[0].bandwidth, Some(800_000));
    assert_eq!(variants[0].height, Some(360));
    assert_eq!(variants[0].width, Some(640));
    assert_eq!(variants[1].name.as_deref(), Some("HD"));
    assert_eq!(variants[1].height, Some(1080));
    assert_eq!(variants[2].url, "https://cdn.test/720.m3u8");
    assert_eq!(variants[2].height, Some(720));
}

#[test]
fn parsea_lista_de_medios_con_init_y_duraciones() {
    assert!(!is_master_playlist(MEDIA));
    let playlist = parse_media_playlist(MEDIA, "https://ejemplo.test/hls/720/index.m3u8").unwrap();
    assert_eq!(playlist.segments.len(), 3);
    assert_eq!(
        playlist.segments[0].url,
        "https://ejemplo.test/hls/720/seg0.ts"
    );
    assert_eq!(
        playlist.segments[1].url,
        "https://ejemplo.test/hls/720/sub/seg1.ts"
    );
    assert_eq!(playlist.segments[2].url, "https://otro.test/seg2.ts");
    assert_eq!(playlist.segments[0].duration_ms, Some(4000));
    assert_eq!(playlist.segments[1].duration_ms, Some(3500));
    assert_eq!(playlist.segments[2].duration_ms, Some(2000));
    assert_eq!(
        playlist.init.as_deref(),
        Some("https://ejemplo.test/hls/720/init.mp4")
    );
    assert!((playlist.total_duration_secs - 9.5).abs() < 1e-6);
}

#[test]
fn rechaza_cifrado_y_byterange_y_listas_vacias() {
    let encrypted = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.key\"\n#EXTINF:2,\na.ts\n";
    let error = parse_media_playlist(encrypted, "https://x.test/a.m3u8").unwrap_err();
    assert!(error.to_string().contains("AES-128"));

    let byterange = "#EXTM3U\n#EXT-X-BYTERANGE:100@0\n#EXTINF:2,\na.ts\n";
    assert!(parse_media_playlist(byterange, "https://x.test/a.m3u8").is_err());

    let empty = "#EXTM3U\n#EXT-X-ENDLIST\n";
    assert!(parse_media_playlist(empty, "https://x.test/a.m3u8").is_err());

    let two_maps = "#EXTM3U\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXTINF:2,\na.ts\n#EXT-X-MAP:URI=\"b.mp4\"\n#EXTINF:2,\nb.ts\n";
    assert!(parse_media_playlist(two_maps, "https://x.test/a.m3u8").is_err());
}

#[test]
fn propaga_mapa_y_clave_por_todos_los_segmentos() {
    // Un solo EXT-X-MAP se propaga a los segmentos siguientes.
    let con_mapa = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:4\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4.0,\nseg0.m4s\n#EXTINF:4.0,\nseg1.m4s\n#EXT-X-ENDLIST\n";
    let playlist = parse_media_playlist(con_mapa, "https://x.test/a.m3u8").unwrap();
    assert_eq!(playlist.segments.len(), 2);
    assert_eq!(playlist.init.as_deref(), Some("https://x.test/init.mp4"));

    // La clave AES-128 sigue activa en el segundo segmento aunque no se repita la etiqueta.
    let cifrada = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-KEY:METHOD=AES-128,URI=\"clave.key\"\n#EXTINF:4.0,\nseg0.ts\n#EXTINF:4.0,\nseg1.ts\n";
    let error = parse_media_playlist(cifrada, "https://x.test/a.m3u8").unwrap_err();
    assert!(error.to_string().contains("AES-128"), "{error}");

    // BYTERANGE dentro de EXT-X-MAP (atributo) tampoco se admite.
    let mapa_rango =
        "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"100@0\"\n#EXTINF:4.0,\nseg0.m4s\n";
    assert!(parse_media_playlist(mapa_rango, "https://x.test/a.m3u8").is_err());

    // Lista de medios inválida y lista maestra pasada como de medios.
    assert!(parse_media_playlist("no es una lista", "https://x.test/a.m3u8").is_err());
    assert!(parse_media_playlist(MASTER, "https://x.test/a.m3u8").is_err());
}

#[test]
fn ignora_variantes_i_frame_y_lee_nombres() {
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1000000,RESOLUTION=1280x720,NAME=\"720p\"\n720/index.m3u8\n#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=100000,URI=\"iframe.m3u8\"\n";
    let variants = parse_master_playlist(master, "https://x.test/master.m3u8");
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0].name.as_deref(), Some("720p"));
    assert_eq!(variants[0].width, Some(1280));
    assert_eq!(variants[0].height, Some(720));
    assert_eq!(variants[0].bandwidth, Some(1_000_000));
    assert_eq!(variants[0].url, "https://x.test/720/index.m3u8");
}

#[test]
fn nombre_de_salida_desde_la_url() {
    assert_eq!(
        output_name_from_url("https://x.test/ver/video final/index.m3u8?token=1"),
        "index.mp4"
    );
    assert_eq!(output_name_from_url("https://x.test/"), "video.mp4");
}

#[test]
fn argumentos_ffmpeg_con_y_sin_filtro_aac() {
    let input = Path::new(r"C:\tmp\entrada.ts");
    let output = Path::new(r"C:\salida\video.mp4");
    let with_bsf = remux_args(input, output, true);
    assert!(
        with_bsf
            .windows(2)
            .any(|pair| pair == ["-bsf:a", "aac_adtstoasc"])
    );
    assert_eq!(with_bsf.last().unwrap(), r"C:\salida\video.mp4");
    let without = remux_args(input, output, false);
    assert!(!without.iter().any(|arg| arg == "-bsf:a"));
    assert!(without.windows(2).any(|pair| pair == ["-c", "copy"]));
}

#[test]
fn resumen_de_errores_ffmpeg() {
    assert_eq!(stderr_summary("  "), "sin detalle");
    let summary = stderr_summary("linea1\nlinea2\nlinea3\nlinea4\n");
    assert!(summary.contains("linea2"));
    assert!(summary.contains("linea4"));
    assert!(!summary.contains("linea1"));
}
