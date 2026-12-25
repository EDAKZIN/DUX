use super::*;

#[test]
fn tiempos_en_varios_formatos() {
    assert_eq!(parse_time("12.5").unwrap(), 12.5);
    assert_eq!(parse_time(" 90s ").unwrap(), 90.0);
    assert_eq!(parse_time("1,5").unwrap(), 1.5);
    assert_eq!(parse_time("01:30").unwrap(), 90.0);
    assert_eq!(parse_time("1:02:03").unwrap(), 3723.0);
    assert_eq!(parse_time("00:00:02.250").unwrap(), 2.25);
    assert!(parse_time("").is_err());
    assert!(parse_time("-1").is_err());
    assert!(parse_time("abc").is_err());
    assert!(parse_time("1:2:3:4").is_err());
    assert!(parse_time("01:60").is_err());
    assert!(parse_time("01:60:00").is_err());
    assert!(parse_time("1:2.5:00").is_err());
    assert_eq!(format_time(62.25), "00:01:02.250");
    assert_eq!(format_time(3723.5), "01:02:03.500");
    assert_eq!(format_time(1.9996), "00:00:02.000");
    assert_eq!(format_time(-3.0), "00:00:00.000");
    assert_eq!(format_time(f64::NAN), "00:00:00.000");
}

#[test]
fn velocidad_y_volumen() {
    for speed in [0.25, 0.3, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0] {
        let factors = atempo_factors(speed);
        assert!(!factors.is_empty());
        let product: f64 = factors.iter().product();
        assert!(
            (product - speed).abs() < 1e-9,
            "{speed} -> {factors:?} = {product}"
        );
        assert!(
            factors.iter().all(|factor| (0.5..=2.0).contains(factor)),
            "{factors:?}"
        );
    }
    assert_eq!(atempo_filter(1.0), "atempo=1");
    assert_eq!(atempo_filter(0.25), "atempo=0.5,atempo=0.5");
    assert_eq!(atempo_filter(4.0), "atempo=2,atempo=2");
    assert_eq!(atempo_filter(3.0), "atempo=2,atempo=1.5");
    assert_eq!(setpts_filter(1.5), "setpts=PTS/1.5");
    assert_eq!(parse_volume(150.0, "percent").unwrap(), "volume=1.5");
    assert_eq!(parse_volume(50.0, "percent").unwrap(), "volume=0.5");
    assert_eq!(parse_volume(0.0, "percent").unwrap(), "volume=0");
    assert_eq!(parse_volume(-3.0, "db").unwrap(), "volume=-3dB");
    assert_eq!(parse_volume(6.5, "db").unwrap(), "volume=6.5dB");
    assert!(parse_volume(1001.0, "percent").is_err());
    assert!(parse_volume(61.0, "db").is_err());
    assert!(parse_volume(100.0, "otro").is_err());
}

#[test]
fn progreso_parsea_lineas_de_ffmpeg() {
    let mut parser = ProgressParser::new(Some(10.0));
    assert_eq!(parser.feed("frame=42"), None);
    assert_eq!(parser.feed("speed=1.5x"), None);
    let update = parser.feed("out_time_us=5000000").unwrap();
    assert_eq!(update.fraction, Some(0.5));
    assert_eq!(update.frame, Some(42));
    assert_eq!(update.speed.as_deref(), Some("1.5x"));
    // Misma fracción repetida: no emite.
    assert_eq!(parser.feed("out_time_us=5000000"), None);
    let update = parser.feed("out_time_ms=6000000").unwrap();
    assert_eq!(update.fraction, Some(0.6));
    let update = parser.feed("out_time=00:00:07.500000").unwrap();
    assert_eq!(update.fraction, Some(0.75));
    let update = parser.feed("progress=end").unwrap();
    assert_eq!(update.fraction, Some(1.0));
    assert_eq!(parser.feed("progress=end"), None);
    assert_eq!(parser.last_fraction(), 1.0);
    // out_time negativo se trata como cero.
    let mut parser = ProgressParser::new(Some(5.0));
    let update = parser.feed("out_time_us=-100").unwrap();
    assert_eq!(update.fraction, Some(0.0));
    // Sin duración la fracción es None.
    let mut parser = ProgressParser::new(None);
    let update = parser.feed("out_time_us=1000000").unwrap();
    assert_eq!(update.fraction, None);
}

#[test]
fn sondeo_json_se_interpreta() {
    let json = r#"{
        "streams": [
            {"codec_type": "audio", "codec_name": "aac", "channels": 2, "sample_rate": "44100", "bit_rate": "128000"},
            {"codec_type": "video", "codec_name": "h264", "width": 160, "height": 120, "pix_fmt": "yuv420p", "avg_frame_rate": "30000/1001", "r_frame_rate": "30000/1001", "bit_rate": "400000"},
            {"codec_type": "video", "codec_name": "mjpeg", "width": 500, "height": 500, "disposition": {"attached_pic": 1}}
        ],
        "format": {"format_name": "mov,mp4,m4a,3gp,3g2,mj2", "format_long_name": "QuickTime / MOV", "duration": "2.500000", "bit_rate": "600000"}
    }"#;
    let info = parse_probe_json(json, Path::new("a.mp4")).unwrap();
    assert_eq!(info.container, "mov,mp4,m4a,3gp,3g2,mj2");
    assert_eq!(info.duration, Some(2.5));
    assert_eq!(info.bit_rate, Some(600_000));
    let video = info.video.unwrap();
    assert_eq!(video.codec, "h264");
    assert_eq!((video.width, video.height), (160, 120));
    let fps = video.fps.unwrap();
    assert!((fps - 29.970).abs() < 0.01, "{fps}");
    let audio = info.audio.unwrap();
    assert_eq!(audio.codec, "aac");
    assert_eq!(audio.channels, 2);
    assert_eq!(audio.sample_rate, Some(44100));
    assert!(parse_probe_json("no es json", Path::new("x")).is_err());

    let empty = parse_probe_json(r#"{"streams": [], "format": {}}"#, Path::new("x"));
    let empty = empty.unwrap();
    assert!(!empty.has_video() && !empty.has_audio());
    assert_eq!(empty.duration, None);
    // Portada adjunta en un MP3 no debe contar como vídeo.
    let mp3 = r#"{"streams": [
        {"codec_type": "audio", "codec_name": "mp3", "channels": 1, "sample_rate": "44100"},
        {"codec_type": "video", "codec_name": "mjpeg", "width": 300, "height": 300, "disposition": {"attached_pic": 1}}
    ], "format": {"format_name": "mp3", "duration": "3.0"}}"#;
    let info = parse_probe_json(mp3, Path::new("a.mp3")).unwrap();
    assert!(!info.has_video());
    assert_eq!(info.audio.unwrap().channels, 1);
}

#[test]
fn racionales_y_numeros_compactos() {
    assert_eq!(parse_rational("10/1"), Some(10.0));
    assert_eq!(
        parse_rational("30000/1001").map(|v| (v * 1000.0).round()),
        Some(29970.0)
    );
    assert_eq!(parse_rational("0/0"), None);
    assert_eq!(parse_rational("25"), Some(25.0));
    assert_eq!(parse_rational("-5/1"), None);
    assert_eq!(parse_rational("abc"), None);
    assert_eq!(compact_number(1.5000), "1.5");
    assert_eq!(compact_number(2.0), "2");
    assert_eq!(compact_number(0.00001), "0");
    assert_eq!(compact_number(-0.0), "0");
    assert_eq!(compact_number(f64::NAN), "0");
}

#[test]
fn rangos_de_division() {
    let ranges = split_ranges(10.0, "duration", "3", "").unwrap();
    assert_eq!(
        ranges,
        vec![(0.0, 3.0), (3.0, 6.0), (6.0, 9.0), (9.0, 10.0)]
    );
    let ranges = split_ranges(2.0, "duration", "0.8", "").unwrap();
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[2], (1.6, 2.0));
    let ranges = split_ranges(2.0, "duration", "1.999", "").unwrap();
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].1, 2.0);
    let ranges = split_ranges(10.0, "cuts", "", "2\n5.5\n").unwrap();
    assert_eq!(ranges, vec![(0.0, 2.0), (2.0, 5.5), (5.5, 10.0)]);
    let ranges = split_ranges(10.0, "cuts", "", "00:00:04").unwrap();
    assert_eq!(ranges, vec![(0.0, 4.0), (4.0, 10.0)]);

    assert!(split_ranges(0.0, "duration", "3", "").is_err());
    assert!(split_ranges(10.0, "duration", "0", "").is_err());
    assert!(split_ranges(10.0, "duration", "-1", "").is_err());
    assert!(split_ranges(10.0, "cuts", "", "").is_err());
    assert!(split_ranges(10.0, "cuts", "", "5\n3").is_err());
    assert!(split_ranges(10.0, "cuts", "", "5\n5").is_err());
    assert!(split_ranges(10.0, "cuts", "", "0").is_err());
    assert!(split_ranges(10.0, "cuts", "", "10").is_err());
    assert!(split_ranges(10.0, "cuts", "", "12").is_err());
    assert!(split_ranges(10.0, "otro", "", "").is_err());
}

#[test]
fn loudnorm_y_pico_se_interpretan() {
    let stderr = "[Parsed_loudnorm_0 @ 0001] \n{\n\t\"input_i\" : \"-21.05\",\n\t\"input_tp\" : \"-3.10\",\n\t\"input_lra\" : \"1.20\",\n\t\"input_thresh\" : \"-31.05\",\n\t\"target_offset\" : \"0.05\"\n}\n";
    let stats = parse_loudnorm_json(stderr).unwrap();
    assert_eq!(stats.input_i, "-21.05");
    assert_eq!(stats.target_offset, "0.05");
    let filter = loudnorm_filter(Some(&stats));
    assert!(filter.contains("I=-16"));
    assert!(filter.contains("measured_I=-21.05"));
    assert!(filter.contains("linear=true"));
    assert_eq!(loudnorm_filter(None), "loudnorm=I=-16:TP=-1.5:LRA=11");
    assert!(parse_loudnorm_json("sin json").is_none());

    let stderr = "[Parsed_volumedetect_0 @ 0001] max_volume: -4.5 dB\n[Parsed_volumedetect_0 @ 0001] histogram_0db: 0\n";
    assert_eq!(parse_max_volume(stderr), Some(-4.5));
    assert_eq!(parse_max_volume("nada"), None);
    assert_eq!(parse_max_volume("max_volume: -inf dB"), None);
    assert_eq!(peak_gain_db(-4.5), 3.5);
    assert_eq!(peak_gain_db(-1.0), 0.0);
    assert_eq!(peak_gain_db(10.0), -11.0);
}
