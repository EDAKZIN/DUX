//! Demostración visual del kit: pinta una hoja con todos los componentes en tema oscuro
//! y claro y la guarda en `capturas-kit/` junto a la raíz del workspace.
//!
//! Se ejecuta a mano con: `cargo test -p dux-ui -- --ignored kit_demo`

use super::*;
use crate::paint_target;
use crate::theme::accents::MetricAccent;
use dux_platform::gfx::{BitmapTarget, dwrite_factory};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

fn output_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-kit")
}

fn render_png<F>(theme: &Theme, width: u32, height: u32, path: &Path, draw: F)
where
    F: FnOnce(&mut Painter<'_>, &Theme) -> Result<()>,
{
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let target = BitmapTarget::new(width, height).expect("bitmap");
    let dwrite = dwrite_factory().expect("dwrite");
    target
        .draw(|rt| {
            paint_target(rt, &dwrite, 1.0, |painter| {
                painter.rounded_rect(
                    Rect::new(0.0, 0.0, width as f32, height as f32),
                    0.0,
                    theme.window,
                )?;
                draw(painter, theme)
            })
        })
        .expect("pintar hoja");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("crear carpeta de capturas");
    }
    target.save_png(path).expect("guardar png");
}

fn panel(painter: &mut Painter<'_>, theme: &Theme, rect: Rect, radius: f32) -> Result<()> {
    painter.rounded_rect(rect, radius, theme.card)?;
    painter.round_rect_stroke(rect, radius, 1.0, theme.border)
}

/// Pinta la hoja completa del kit con el tema dado.
fn draw_kit_sheet(painter: &mut Painter<'_>, theme: &Theme) -> Result<()> {
    let cpu = MetricAccent::Cpu.ink(theme.is_light);
    let gpu = MetricAccent::Gpu.ink(theme.is_light);
    let fps = MetricAccent::Fps.ink(theme.is_light);
    let ram = MetricAccent::Ram.ink(theme.is_light);

    // --- Fila A: StatCard (normal, con punto, compacta y plana) ---------------------
    let mut card = StatCard::new("Palabras", "1 248");
    card.unit = Some("palabras");
    card.detail = Some("Texto analizado en 3 ms");
    stat_card(painter, theme, Rect::new(24.0, 24.0, 216.0, 112.0), &card)?;

    let mut card = StatCard::new("Tamaño", "1,2");
    card.unit = Some("MB");
    card.detail = Some("Antes 4,8 MB · −75 %");
    card.dot = Some(cpu);
    stat_card(painter, theme, Rect::new(252.0, 24.0, 216.0, 112.0), &card)?;

    let mut card = StatCard::new("Ahorro", "75");
    card.unit = Some("%");
    card.detail = Some("PNG cuantizado a 8 bits");
    card.dot = Some(theme.success());
    stat_card(painter, theme, Rect::new(480.0, 24.0, 216.0, 112.0), &card)?;

    panel(painter, theme, Rect::new(708.0, 24.0, 448.0, 112.0), 14.0)?;
    let compact = [
        ("Velocidad", "93,4", "Mbps", "Bajada"),
        ("Latencia", "12", "ms", "Servidor Madrid"),
        ("Subida", "41,2", "Mbps", "Estable"),
    ];
    for (index, (label, value, unit, detail)) in compact.iter().enumerate() {
        let mut small = StatCard::new(label, value);
        small.unit = Some(unit);
        small.detail = Some(detail);
        small.plain = true;
        small.compact = true;
        small.dot = (index == 0).then_some(cpu);
        stat_card(
            painter,
            theme,
            Rect::new(720.0 + index as f32 * 144.0, 36.0, 136.0, 88.0),
            &small,
        )?;
    }

    // --- Fila B: MeterGauge y BarList ------------------------------------------------
    panel(painter, theme, Rect::new(24.0, 154.0, 226.0, 202.0), 14.0)?;
    meter_gauge(
        painter,
        theme,
        Rect::new(36.0, 164.0, 202.0, 184.0),
        &MeterGauge {
            value: 93.4,
            min: 0.0,
            max: 100.0,
            unit: "Mbps",
            label: "Bajada",
            caption: Some("Test de velocidad · servidor Madrid"),
            color: cpu,
        },
    )?;

    panel(painter, theme, Rect::new(262.0, 154.0, 196.0, 202.0), 14.0)?;
    meter_gauge(
        painter,
        theme,
        Rect::new(272.0, 164.0, 176.0, 184.0),
        &MeterGauge {
            value: 17.8,
            min: 0.0,
            max: 32.0,
            unit: "GB",
            label: "RAM libre",
            caption: Some("de 32 GB · 56 %"),
            color: ram,
        },
    )?;

    panel(painter, theme, Rect::new(470.0, 154.0, 686.0, 202.0), 14.0)?;
    painter.text(
        "USO POR CARPETA",
        Rect::new(486.0, 166.0, 300.0, 14.0),
        TextStyle::new(10.5, 700, theme.muted, Align::Left),
    )?;
    let bars = [
        BarRow {
            label: "Descargas",
            value: "4,8 GB",
            frac: 0.80,
            color: cpu,
        },
        BarRow {
            label: "Vídeos",
            value: "2,1 GB",
            frac: 0.35,
            color: ram,
        },
        BarRow {
            label: "Imágenes",
            value: "1,4 GB",
            frac: 0.23,
            color: gpu,
        },
        BarRow {
            label: "Documentos y otros archivos largos",
            value: "0,7 GB",
            frac: 0.12,
            color: fps,
        },
    ];
    draw_bar_list(
        painter,
        theme,
        Rect::new(486.0, 188.0, 654.0, 152.0),
        &bars,
        38.0,
        0.0,
    )?;

    // --- Fila C: KeyValue, TableView y FileList ---------------------------------------
    panel(painter, theme, Rect::new(24.0, 370.0, 336.0, 252.0), 14.0)?;
    let video_rows = [
        KeyValueRow {
            key: "Contenedor",
            value: "MP4 (H.264 + AAC)",
            mono: false,
        },
        KeyValueRow {
            key: "Resolución",
            value: "1920 × 1080",
            mono: true,
        },
        KeyValueRow {
            key: "Duración",
            value: "00:01:34.20",
            mono: true,
        },
        KeyValueRow {
            key: "Tasa de bits",
            value: "4 812 kb/s",
            mono: true,
        },
    ];
    let audio_rows = [
        KeyValueRow {
            key: "Códec",
            value: "AAC LC",
            mono: true,
        },
        KeyValueRow {
            key: "Canales",
            value: "Estéreo (2)",
            mono: false,
        },
    ];
    let groups = [
        KeyValueGroup {
            title: "Vídeo",
            rows: &video_rows,
        },
        KeyValueGroup {
            title: "Audio",
            rows: &audio_rows,
        },
    ];
    draw_key_values(
        painter,
        theme,
        Rect::new(36.0, 382.0, 312.0, 228.0),
        &groups,
        0.0,
    )?;

    let columns = vec![
        TableColumn::fraction("Archivo", 1.0),
        TableColumn::fixed("Peso", 72.0).right().mono(),
        TableColumn::fixed("Reducción", 82.0).right().mono(),
    ];
    let mut table = TableSpec::new(columns);
    table.zebra = true;
    table.hover_row = Some(1);
    table.selected_row = Some(3);
    table.rows = [
        ("banner.png", "1,84 MB", "−62 %"),
        ("hero@2x.webp", "420 KB", "−78 %"),
        ("icono_256.ico", "64 KB", "−41 %"),
        ("foto_viaje.jpg", "2,10 MB", "−55 %"),
        ("captura.png", "980 KB", "−60 %"),
        ("miniatura.webp", "38 KB", "−81 %"),
        ("logotipo.svg", "12 KB", "—"),
    ]
    .iter()
    .map(|(a, b, c)| vec![a.to_string(), b.to_string(), c.to_string()])
    .collect();
    draw_table(
        painter,
        theme,
        Rect::new(372.0, 370.0, 460.0, 252.0),
        &table,
        0.0,
    )?;

    panel(painter, theme, Rect::new(844.0, 370.0, 312.0, 252.0), 14.0)?;
    let files = [
        FileRow {
            name: "resultado_final.png",
            detail: "1,2 MB · PNG",
            glyph: None,
            selected: true,
            right: None,
        },
        FileRow::new(
            r"C:\Users\ana\Vídeos\reel_recortado_vertical.mp4",
            "48,3 MB · MP4",
        ),
        FileRow::new("informe_tecnico.pdf", "320 KB · PDF"),
        FileRow::new("pista_original.flac", "28,4 MB · FLAC"),
        FileRow::new("Carpeta de salida/", "5 archivos · Carpeta"),
    ];
    draw_file_list_state(
        painter,
        theme,
        Rect::new(856.0, 382.0, 288.0, 228.0),
        &files,
        0.0,
        Some(1),
    )?;

    // --- Fila D: CodeView y DiffView --------------------------------------------------
    let code = "{\n  \"herramienta\": \"dev.json.format\",\n  \"entrada\": {\n    \"nombre\": \"DUX\",\n    \"version\": \"1.0.0\"\n  },\n  \"resultado\": {\n    \"ok\": true,\n    \"bytes\": 4821,\n    \"lineas\": 128,\n    \"tiempo_ms\": 3.4\n  },\n  \"nota\": \"Una linea muy larga para demostrar el recorte horizontal sin ajuste\"\n}\n";
    draw_code_view(
        painter,
        theme,
        Rect::new(24.0, 636.0, 560.0, 250.0),
        code,
        0,
        Some(&[3, 9]),
        None,
    )?;

    let unified = "--- a/salida.txt\n+++ b/salida.txt\n@@ -1,4 +1,5 @@\n Hola mundo\n-Esto es DUX\n+Esto es DUX, tu caja de herramientas\n+Bienvenido\n Sigue igual\n Ultima linea\n";
    let diff = DiffModel::from_unified(unified)
        .with_header(Some("salida.txt"))
        .with_line_numbers();
    draw_diff_view(
        painter,
        theme,
        Rect::new(600.0, 636.0, 556.0, 250.0),
        &diff,
        0,
    )?;

    // --- Fila E: ColorSwatch, PaletteGrid y avisos -------------------------------------
    panel(painter, theme, Rect::new(24.0, 900.0, 380.0, 180.0), 14.0)?;
    let sky = Rgba(0x7D, 0xD3, 0xFC, 255);
    let sand = Rgba(0xFD, 0xE6, 0x8A, 255);
    let coal = Rgba(0x1B, 0x1D, 0x23, 255);
    draw_color_swatch(
        painter,
        theme,
        Rect::new(40.0, 916.0, 100.0, 146.0),
        &ColorSwatch {
            color: sky,
            label: Some("Azul cielo"),
            hex: Some("#7DD3FC"),
            border_needed: false,
        },
    )?;
    draw_color_swatch(
        painter,
        theme,
        Rect::new(156.0, 916.0, 100.0, 146.0),
        &ColorSwatch {
            color: sand,
            label: Some("Arena"),
            hex: Some("#FDE68A"),
            border_needed: false,
        },
    )?;
    draw_color_swatch(
        painter,
        theme,
        Rect::new(272.0, 916.0, 100.0, 146.0),
        &ColorSwatch {
            color: coal,
            label: Some("Carbón"),
            hex: Some("#1B1D23"),
            border_needed: true,
        },
    )?;

    panel(painter, theme, Rect::new(420.0, 900.0, 440.0, 180.0), 14.0)?;
    let palette = [
        (Rgba(0x7D, 0xD3, 0xFC, 255), "#7DD3FC".to_string(), 22.0_f32),
        (Rgba(0x86, 0xEF, 0xAC, 255), "#86EFAC".to_string(), 18.0),
        (Rgba(0xC4, 0xB5, 0xFD, 255), "#C4B5FD".to_string(), 15.0),
        (Rgba(0xFD, 0xE6, 0x8A, 255), "#FDE68A".to_string(), 13.0),
        (Rgba(0xF9, 0xA8, 0xD4, 255), "#F9A8D4".to_string(), 11.0),
        (Rgba(0xFC, 0xD3, 0x4D, 255), "#FCD34D".to_string(), 9.0),
        (Rgba(0x93, 0xC5, 0xFD, 255), "#93C5FD".to_string(), 7.0),
        (Rgba(0x6B, 0x72, 0x80, 255), "#6B7280".to_string(), 5.0),
    ];
    draw_palette_grid(
        painter,
        theme,
        Rect::new(436.0, 916.0, 408.0, 148.0),
        &palette,
        4,
    )?;

    let banners = [
        (
            BannerKind::Info,
            "El resultado se ha copiado al portapapeles.",
        ),
        (
            BannerKind::Success,
            "Conversión terminada: 12 archivos procesados.",
        ),
        (
            BannerKind::Warning,
            "El archivo de salida ya existía y se ha sobrescrito.",
        ),
        (
            BannerKind::Danger,
            "No se pudo leer el archivo: permisos insuficientes.",
        ),
    ];
    let mut banner_y = 900.0;
    for (kind, text) in banners {
        let used = draw_banner(
            painter,
            theme,
            Rect::new(880.0, banner_y, 276.0, 0.0),
            kind,
            text,
        )?;
        banner_y += used + 8.0;
    }

    // --- Fila F: EmptyState y avisos de varias líneas -----------------------------------
    panel(painter, theme, Rect::new(24.0, 1128.0, 420.0, 144.0), 14.0)?;
    draw_empty_state(
        painter,
        theme,
        Rect::new(36.0, 1132.0, 396.0, 136.0),
        &EmptyState {
            glyph: GLYPH_FILE,
            title: "Sin resultados todavía",
            description: "Prueba con otros parámetros o suelta un archivo aquí para empezar.",
            action_label: Some("Reintentar"),
        },
    )?;

    let used = draw_banner(
        painter,
        theme,
        Rect::new(460.0, 1128.0, 696.0, 0.0),
        BannerKind::Info,
        "El resultado es solo una vista previa: pulsa Guardar como para conservar el archivo final en la carpeta que elijas.",
    )?;
    draw_banner(
        painter,
        theme,
        Rect::new(460.0, 1128.0 + used + 8.0, 696.0, 0.0),
        BannerKind::Danger,
        "La herramienta falló al escribir la salida. Comprueba que la carpeta de destino existe y que tienes permisos de escritura; después vuelve a ejecutarla.",
    )?;
    Ok(())
}

/// Hoja del kit en ambos temas: `kit-oscuro.png` y `kit-claro.png`.
#[test]
#[ignore = "genera capturas del kit en capturas-kit/"]
fn kit_demo_hoja_oscura_y_clara() {
    let dir = output_dir();
    for (theme, name) in [
        (Theme::dark(), "kit-oscuro.png"),
        (Theme::light(), "kit-claro.png"),
    ] {
        render_png(&theme, 1180, 1300, &dir.join(name), draw_kit_sheet);
    }
}

/// Detalle del medidor: tres valores y tamaños en tema oscuro (`kit-detalle-meter.png`).
#[test]
#[ignore = "genera capturas del kit en capturas-kit/"]
fn kit_demo_detalle_meter() {
    let theme = Theme::dark();
    render_png(
        &theme,
        780,
        360,
        &output_dir().join("kit-detalle-meter.png"),
        |painter, theme| {
            let gauges = [
                (
                    Rect::new(20.0, 20.0, 320.0, 300.0),
                    MeterGauge {
                        value: 93.4,
                        min: 0.0,
                        max: 100.0,
                        unit: "Mbps",
                        label: "Bajada",
                        caption: Some("Test de velocidad · servidor Madrid"),
                        color: MetricAccent::Cpu.color(),
                    },
                ),
                (
                    Rect::new(356.0, 20.0, 220.0, 300.0),
                    MeterGauge {
                        value: 17.8,
                        min: 0.0,
                        max: 32.0,
                        unit: "GB",
                        label: "RAM libre",
                        caption: Some("de 32 GB"),
                        color: MetricAccent::Ram.color(),
                    },
                ),
                (
                    Rect::new(592.0, 20.0, 168.0, 300.0),
                    MeterGauge {
                        value: 0.0,
                        min: 0.0,
                        max: 100.0,
                        unit: "%",
                        label: "Progreso",
                        caption: None,
                        color: MetricAccent::Gpu.color(),
                    },
                ),
            ];
            for (rect, gauge) in gauges {
                panel(painter, theme, rect, 16.0)?;
                meter_gauge(
                    painter,
                    theme,
                    Rect::new(rect.x + 10.0, rect.y + 10.0, rect.w - 20.0, rect.h - 20.0),
                    &gauge,
                )?;
            }
            Ok(())
        },
    );
}

/// Detalle de `DiffView` y `CodeView` en tema claro (`kit-detalle-diff.png`).
#[test]
#[ignore = "genera capturas del kit en capturas-kit/"]
fn kit_demo_detalle_diff() {
    let theme = Theme::light();
    render_png(
        &theme,
        700,
        320,
        &output_dir().join("kit-detalle-diff.png"),
        |painter, theme| {
            let unified = "--- a/config.toml\n+++ b/config.toml\n@@ -1,6 +1,7 @@\n [general]\n-idioma = \"en\"\n+idioma = \"es\"\n+tema = \"claro\"\n reloj = \"24h\"\n\n [isla]\n-mostrar_reloj = false\n+mostrar_reloj = true\n";
            let diff = DiffModel::from_unified(unified)
                .with_header(Some("config.toml"))
                .with_line_numbers();
            draw_diff_view(
                painter,
                theme,
                Rect::new(20.0, 20.0, 660.0, 280.0),
                &diff,
                0,
            )?;
            Ok(())
        },
    );
}
