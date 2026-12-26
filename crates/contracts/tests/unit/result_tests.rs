use super::*;

#[test]
fn valores_por_defecto_de_las_vistas() {
    let stats = StatsView::default();
    assert!(stats.items.is_empty());
    let speed = SpeedTestView::default();
    assert_eq!(speed.download_mbps, 0.0);
    assert_eq!(speed.upload_mbps, 0.0);
    assert_eq!(speed.latency_ms, 0.0);
    assert_eq!(speed.server, None);
    let bars = BarsView::default();
    assert_eq!(bars.title, None);
    assert!(bars.rows.is_empty());
    let kv = KeyValuesView::default();
    assert!(kv.groups.is_empty());
    let table = TableView::default();
    assert!(table.columns.is_empty());
    assert!(table.rows.is_empty());
    assert!(table.mono_columns.is_empty());
    let code = CodeView::default();
    assert_eq!(code.title, None);
    assert!(code.source.is_empty());
    let diff = DiffView::default();
    assert_eq!(diff.title, None);
    assert!(diff.unified.is_empty());
    let files = FilesView::default();
    assert!(files.items.is_empty());
    assert_eq!(files.folder, None);
    let color = ColorView::default();
    assert_eq!((color.red, color.green, color.blue), (0, 0, 0));
    assert!(color.hex.is_empty() && color.rgb.is_empty());
    assert_eq!(color.hsl, None);
    assert!(color.extra.is_empty());
    let palette = PaletteView::default();
    assert_eq!(palette.title, None);
    assert!(palette.colors.is_empty());
}

#[test]
fn builders_de_item_y_fila() {
    let plain = StatItem::new("Palabras", "12");
    assert_eq!(plain.label, "Palabras");
    assert_eq!(plain.value, "12");
    assert_eq!(plain.unit, None);
    assert_eq!(plain.detail, None);
    assert!(!plain.hero);

    let hero = StatItem::new("Bajada", "93.4")
        .unit("Mbps")
        .detail("Servidor local")
        .hero();
    assert_eq!(hero.unit.as_deref(), Some("Mbps"));
    assert_eq!(hero.detail.as_deref(), Some("Servidor local"));
    assert!(hero.hero);

    let row = KeyValueRow::new("HEX", "#3B82F6");
    assert_eq!(row.key, "HEX");
    assert_eq!(row.value, "#3B82F6");
    assert!(!row.mono);
    assert!(row.mono().mono);
}

#[test]
fn vistas_comparables_y_distintas_entre_variantes() {
    let stats = ResultView::Stats(StatsView {
        items: vec![StatItem::new("Palabras", "3").hero()],
    });
    assert_eq!(stats.clone(), stats);
    assert_ne!(
        stats,
        ResultView::Stats(StatsView {
            items: vec![StatItem::new("Palabras", "4").hero()],
        })
    );
    let speed = ResultView::SpeedTest(SpeedTestView {
        download_mbps: 93.4,
        upload_mbps: 41.2,
        latency_ms: 12.3,
        server: Some("Mi Fibra ISP (Piura, Peru)".into()),
    });
    assert_ne!(speed, ResultView::Stats(StatsView::default()));
    let bars = ResultView::Bars(BarsView {
        title: Some("Uso".into()),
        rows: vec![BarRowView {
            label: "Descargas".into(),
            value: "4,8 GB".into(),
            frac: 0.8,
        }],
    });
    assert_eq!(bars.clone(), bars);
    let kv = ResultView::KeyValues(KeyValuesView {
        groups: vec![KeyValueGroup {
            title: "Color".into(),
            rows: vec![KeyValueRow::new("HEX", "#3B82F6").mono()],
        }],
    });
    assert_eq!(kv.clone(), kv);
    let table = ResultView::Table(TableView {
        columns: vec!["Nombre".into(), "Peso".into()],
        rows: vec![vec!["a.png".into(), "1,2 MB".into()]],
        mono_columns: vec![1],
    });
    assert_eq!(table.clone(), table);
    let code = ResultView::Code(CodeView {
        title: Some("JSON".into()),
        source: "{}".into(),
    });
    assert_ne!(code, ResultView::Diff(DiffView::default()));
    let diff = ResultView::Diff(DiffView {
        title: Some("salida.txt".into()),
        unified: "= igual\n- viejo\n+ nuevo".into(),
    });
    assert_eq!(diff.clone(), diff);
    let files = ResultView::Files(FilesView {
        items: vec![FileItemView {
            name: "a.png".into(),
            detail: "1,2 MB · PNG".into(),
            glyph: Some("\u{E8B9}".into()),
        }],
        folder: Some(r"C:\salida".into()),
    });
    assert_eq!(files.clone(), files);
    let color = ResultView::Color(ColorView {
        red: 59,
        green: 130,
        blue: 246,
        hex: "#3B82F6".into(),
        rgb: "rgb(59, 130, 246)".into(),
        hsl: Some("hsl(217, 91%, 60%)".into()),
        extra: vec![KeyValueRow::new("HSV", "217°, 76%, 96%").mono()],
    });
    assert_eq!(color.clone(), color);
    let palette = ResultView::Palette(PaletteView {
        title: Some("Paleta".into()),
        colors: vec![PaletteColor {
            hex: "#3B82F6".into(),
            rgb: [59, 130, 246],
            percent: 42.5,
        }],
    });
    assert_eq!(palette.clone(), palette);
}
