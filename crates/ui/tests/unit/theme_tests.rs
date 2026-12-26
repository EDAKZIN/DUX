use super::accents::{self, MetricAccent, ModuleAccent};
use super::*;

/// Luminancia relativa sRGB (0 = negro, 1 = blanco).
fn luminance(color: Rgba) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.0) + 0.7152 * channel(color.1) + 0.0722 * channel(color.2)
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn paleta_oscura() {
    let t = Theme::dark();
    assert!(!t.is_light);
    assert_eq!(t.window, Rgba(0x0F, 0x10, 0x13, 0xFF));
    assert_eq!(t.surface, Rgba(26, 28, 33, 244));
    assert_eq!(t.surface_top, Rgba(26, 28, 33, 244));
    assert_eq!(t.surface_bottom, Rgba(21, 23, 27, 244));
    assert_eq!(t.glass, Rgba(255, 255, 255, 22));
    assert_eq!(t.glass_strong, Rgba(255, 255, 255, 32));
    assert_eq!(t.glass_hover, Rgba(255, 255, 255, 46));
    assert_eq!(t.line, Rgba(255, 255, 255, 20));
    assert_eq!(t.border, Rgba(255, 255, 255, 22));
    assert_eq!(t.card, Rgba(0x1B, 0x1D, 0x23, 0xFF));
    assert_eq!(t.track, Rgba(0x33, 0x36, 0x3F, 0xFF));
    assert_eq!(t.text, Rgba(0xF5, 0xF6, 0xF8, 0xFF));
    assert_eq!(t.muted, Rgba(0x9A, 0xA3, 0xB2, 0xFF));
    assert_eq!(t.muted_faint, Rgba(0x8B, 0x94, 0xA5, 0xFF));
    assert_eq!(t.danger, Rgba(0xF8, 0x71, 0x71, 0xFF));
    assert_eq!(t.accent, ACCENT_DARK);
    assert_eq!(t.accent_soft, ACCENT_DARK.with_alpha(51));
    assert_eq!(t.load, LOAD_DARK);
    // El acento es claro (monocromo) y el texto encima, oscuro.
    assert!(luminance(t.accent) > 0.7);
    assert!(luminance(t.on_accent) < 0.05);
}

#[test]
fn paleta_clara() {
    let t = Theme::light();
    assert!(t.is_light);
    assert_eq!(t.surface, Rgba(247, 248, 250, 244));
    assert_eq!(t.surface_top, Rgba(247, 248, 250, 244));
    assert_eq!(t.surface_bottom, Rgba(240, 242, 245, 244));
    assert_eq!(t.glass, Rgba(0, 0, 0, 13));
    assert_eq!(t.glass_strong, Rgba(0, 0, 0, 22));
    assert_eq!(t.glass_hover, Rgba(0, 0, 0, 32));
    assert_eq!(t.line, Rgba(0, 0, 0, 18));
    assert_eq!(t.border, Rgba(0, 0, 0, 20));
    assert_eq!(t.text, Rgba(0x14, 0x14, 0x19, 0xFF));
    assert_eq!(t.muted, Rgba(0x5C, 0x62, 0x6E, 0xFF));
    assert_eq!(t.muted_faint, Rgba(0x64, 0x6E, 0x7C, 0xFF));
    assert!(luminance(t.text) < 0.05);
    assert_eq!(Theme::for_system(true), t);
    assert_eq!(Theme::for_system(false), Theme::dark());
}

#[test]
fn superficie_casi_opaca_con_degradado_sutil() {
    for t in [Theme::dark(), Theme::light()] {
        // Alfa 244 (96 %): el escritorio deja de leerse a través de la isla.
        assert_eq!(t.surface.3, 244);
        assert_eq!(t.surface_top.3, 244);
        assert_eq!(t.surface_bottom.3, 244);
        assert!((242..=246).contains(&t.surface_top.3));
        // La pill usa el extremo superior como color base.
        assert_eq!(t.surface, t.surface_top);
        // Degradado real: arriba más claro que abajo, con la misma opacidad.
        assert_ne!(t.surface_top, t.surface_bottom);
        assert!(luminance(t.surface_top) > luminance(t.surface_bottom));
    }
}

#[test]
fn vidrio_interior_con_presencia() {
    let dark = Theme::dark();
    assert!(
        (20..=26).contains(&dark.glass.3),
        "vidrio oscuro {:.1} %",
        dark.glass.3 as f32 / 2.55
    );
    assert!(dark.glass.0 == 255 && dark.glass.1 == 255 && dark.glass.2 == 255);
    let light = Theme::light();
    assert!(
        (10..=15).contains(&light.glass.3),
        "vidrio claro {:.1} %",
        light.glass.3 as f32 / 2.55
    );
    assert!(light.glass.0 == 0 && light.glass.1 == 0 && light.glass.2 == 0);
    for t in [dark, light] {
        // Jerarquía de superficies interiores: normal < resaltado < hover.
        assert!(t.glass.3 < t.glass_strong.3);
        assert!(t.glass_strong.3 < t.glass_hover.3);
    }
    // El tinte separa la tarjeta de la base: aclara en oscuro y oscurece en claro.
    let blend = |fg: Rgba, bg: Rgba| -> Rgba {
        let t = fg.3 as f32 / 255.0;
        let mix = |a: u8, b: u8| -> u8 { (a as f32 * t + b as f32 * (1.0 - t)).round() as u8 };
        Rgba(mix(fg.0, bg.0), mix(fg.1, bg.1), mix(fg.2, bg.2), 255)
    };
    let dark_card = blend(dark.glass, dark.surface_top);
    assert!(luminance(dark_card) > luminance(dark.surface_top));
    let light_card = blend(light.glass, light.surface_bottom);
    assert!(luminance(light_card) < luminance(light.surface_bottom));
}

#[test]
fn with_accent_recalcula_el_fondo_suave() {
    let t = Theme::dark().with_accent(Rgba(0xF4, 0x72, 0xB6, 10));
    assert_eq!(t.accent, Rgba(0xF4, 0x72, 0xB6, 255));
    assert_eq!(t.accent_soft, Rgba(0xF4, 0x72, 0xB6, 51));
    // No toca el resto de tokens.
    assert_eq!(t.window, Theme::dark().window);
    assert_eq!(t.glass_hover, Theme::dark().glass_hover);
}

#[test]
fn contraste_de_texto_legible() {
    for t in [Theme::dark(), Theme::light()] {
        assert!(contrast(t.text, t.window) >= 12.0);
        assert!(contrast(t.text, t.card) >= 12.0);
        assert!(contrast(t.muted, t.window) >= 4.5);
        assert!(contrast(t.muted, t.card) >= 4.5);
        assert!(contrast(t.text, t.surface_top) >= 10.0);
        assert!(contrast(t.text, t.surface_bottom) >= 10.0);
        // Texto secundario y terciario también sobre la base de la isla.
        assert!(contrast(t.muted, t.surface_top) >= 4.5);
        assert!(contrast(t.muted, t.surface_bottom) >= 4.5);
        // `muted_faint` es texto funcional (pistas, rutas, unidades): 4,5:1 o más.
        assert!(
            contrast(t.muted_faint, t.card) >= 4.5,
            "muted_faint sobre card: {:.2}",
            contrast(t.muted_faint, t.card)
        );
        assert!(
            contrast(t.muted_faint, t.window) >= 4.5,
            "muted_faint sobre window: {:.2}",
            contrast(t.muted_faint, t.window)
        );
        assert!(
            contrast(t.muted_faint, t.surface_top) >= 4.5,
            "muted_faint sobre surface_top: {:.2}",
            contrast(t.muted_faint, t.surface_top)
        );
        assert!(
            contrast(t.muted_faint, t.surface_bottom) >= 4.5,
            "muted_faint sobre surface_bottom: {:.2}",
            contrast(t.muted_faint, t.surface_bottom)
        );
        // Jerarquía: `muted_faint` sigue siendo más tenue que `muted`.
        assert!(contrast(t.muted_faint, t.card) < contrast(t.muted, t.card));
        assert!(contrast(t.muted_faint, t.window) < contrast(t.muted, t.window));
    }
}

#[test]
fn acentos_por_modulo() {
    // Paleta monocroma: todos los módulos comparten el mismo trazo claro/oscuro.
    let modulos = [
        ModuleAccent::Home,
        ModuleAccent::Running,
        ModuleAccent::Tools,
        ModuleAccent::Notes,
        ModuleAccent::Calendar,
        ModuleAccent::Search,
        ModuleAccent::Music,
        ModuleAccent::Performance,
        ModuleAccent::Downloads,
        ModuleAccent::ScreenTime,
        ModuleAccent::Ports,
        ModuleAccent::Extras,
        ModuleAccent::Settings,
    ];
    let color = Rgba(0xE5, 0xE7, 0xEB, 0xFF);
    let fondo = Theme::dark().card;
    for module in modulos {
        assert_eq!(module.color(), color);
        assert_eq!(accents::module_accent(module, false), color);
        assert_eq!(color.3, 255);
        assert!(
            contrast(color, fondo) >= 4.5,
            "{module:?} sin contraste sobre tarjeta oscura"
        );
        let light = accents::module_accent(module, true);
        assert_eq!(light.3, 255);
        assert!(luminance(light) < luminance(color));
        assert!(contrast(light, Rgba::WHITE) >= 3.0, "{module:?} en claro");
    }
    assert_eq!(accents::SUCCESS, Rgba(0x86, 0xEF, 0xAC, 0xFF));
    assert_eq!(accents::WARNING, Rgba(0xFC, 0xD3, 0x4D, 0xFF));
    assert_eq!(accents::ERROR, Rgba(0xF8, 0x71, 0x71, 0xFF));
}

#[test]
fn acentos_por_metrica() {
    let esperados = [
        (MetricAccent::Cpu, Rgba(0x7D, 0xD3, 0xFC, 0xFF)),
        (MetricAccent::Gpu, Rgba(0x86, 0xEF, 0xAC, 0xFF)),
        (MetricAccent::Fps, Rgba(0xFD, 0xE6, 0x8A, 0xFF)),
        (MetricAccent::Ram, Rgba(0xC4, 0xB5, 0xFD, 0xFF)),
        (MetricAccent::Vram, Rgba(0xF9, 0xA8, 0xD4, 0xFF)),
        (MetricAccent::Disk, Rgba(0xFC, 0xD3, 0x4D, 0xFF)),
        (MetricAccent::Net, Rgba(0x93, 0xC5, 0xFD, 0xFF)),
    ];
    let fondo = Theme::dark().card;
    for (metric, color) in esperados {
        assert_eq!(accents::metric_accent(metric, false), color);
        assert!(contrast(color, fondo) >= 4.5);
        let light = accents::metric_accent(metric, true);
        assert_eq!(light.3, 255);
        assert!(luminance(light) < luminance(color));
    }
}

/// Capturas manuales de la isla embebida (shell y tarjetas de vidrio sobre un escritorio con
/// texto) en `capturas-theme-r16/`: `cargo test -p dux-ui captura_tema_r16 -- --ignored`.
#[test]
#[ignore = "genera capturas PNG en capturas-theme-r16"]
fn captura_tema_r16() {
    use crate::paint_target;
    use crate::painter::{Align, Rect, TextStyle};
    use crate::pill::{Shape, ShellView, TabId, draw_shell};
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let out_dir =
        std::path::PathBuf::from(r"C:\Users\USUARIO\Documents\alfintodoenlocal\capturas-theme-r16");
    std::fs::create_dir_all(&out_dir).expect("crear carpeta de capturas");
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let shape = Shape::for_tab(TabId::Extras);
    let canvas = (shape.width + 40.0, shape.height + 20.0);
    let origin = (20.0_f32, 10.0_f32);
    let scale = 2.0_f32;

    for (name, theme) in [
        ("isla-oscuro.png", Theme::dark()),
        ("isla-claro.png", Theme::light()),
    ] {
        let target = BitmapTarget::new(
            (canvas.0 * scale).round() as u32,
            (canvas.1 * scale).round() as u32,
        )
        .expect("bitmap");
        target
            .draw(|rt| {
                paint_target(rt, &dwrite, scale, |painter| {
                    // Escritorio de mentira con texto oscuro de alto contraste: si la isla
                    // fuera transparente, se leería a través de ella.
                    painter.clear(Rgba(250, 250, 248, 255));
                    for line in 0..22 {
                        let text = "Texto del escritorio detras de la isla: The quick brown fox jumps over the lazy dog 0123456789";
                        painter.text(
                            text,
                            Rect::new(8.0, 6.0 + line as f32 * 19.0, canvas.0 - 16.0, 18.0),
                            TextStyle::new(12.5, 500, Rgba(24, 26, 32, 255), Align::Left),
                        )?;
                    }
                    painter.with_translate(origin.0, origin.1, |painter| {
                        let accent = theme.with_accent(TabId::Extras.accent(theme.is_light));
                        let mut shell = ShellView::new(TabId::Extras);
                        shell.title = "Varios";
                        shell.title_anim = 1.0;
                        let area = draw_shell(painter, &accent, shape, &shell)?;
                        painter.push_clip(area);
                        let result = painter.with_translate(area.x, area.y, |painter| {
                            let gap = 12.0_f32;
                            let card_w = (area.w - gap) / 2.0;
                            let left = Rect::new(0.0, 0.0, card_w, 112.0);
                            crate::glass_card(painter, &accent, left, 14.0, None)?;
                            painter.text(
                                "Clima",
                                Rect::new(left.x + 14.0, left.y + 10.0, left.w - 28.0, 18.0),
                                TextStyle::new(13.0, 700, accent.text, Align::Left),
                            )?;
                            painter.text(
                                "Lima · 25 °C",
                                Rect::new(left.x + 14.0, left.y + 34.0, left.w - 28.0, 28.0),
                                TextStyle::new(20.0, 600, accent.text, Align::Left),
                            )?;
                            painter.text(
                                "Llovizna ligera · humedad 78 %",
                                Rect::new(left.x + 14.0, left.y + 66.0, left.w - 28.0, 18.0),
                                TextStyle::new(12.0, 500, accent.muted, Align::Left),
                            )?;
                            painter.text(
                                "Actualizado hace 5 min",
                                Rect::new(left.x + 14.0, left.y + 86.0, left.w - 28.0, 16.0),
                                TextStyle::new(11.0, 500, accent.muted_faint, Align::Left),
                            )?;

                            let right = Rect::new(card_w + gap, 0.0, card_w, 112.0);
                            crate::glass_card(painter, &accent, right, 14.0, None)?;
                            painter.text(
                                "Temporizador de apagado",
                                Rect::new(right.x + 14.0, right.y + 10.0, right.w - 28.0, 18.0),
                                TextStyle::new(13.0, 700, accent.text, Align::Left),
                            )?;
                            painter.text(
                                "30 min",
                                Rect::new(right.x + 14.0, right.y + 34.0, right.w - 28.0, 28.0),
                                TextStyle::new(20.0, 600, accent.text, Align::Left),
                            )?;
                            painter.text(
                                "Apagar en 29:41",
                                Rect::new(right.x + 14.0, right.y + 66.0, right.w - 28.0, 18.0),
                                TextStyle::new(12.0, 500, accent.muted, Align::Left),
                            )?;
                            painter.text(
                                "Pulsa para cancelar",
                                Rect::new(right.x + 14.0, right.y + 86.0, right.w - 28.0, 16.0),
                                TextStyle::new(11.0, 500, accent.muted_faint, Align::Left),
                            )?;

                            let wide = Rect::new(0.0, 112.0 + gap, area.w, 84.0);
                            crate::glass_card(painter, &accent, wide, 14.0, None)?;
                            painter.text(
                                "Accesos directos",
                                Rect::new(wide.x + 14.0, wide.y + 10.0, wide.w - 28.0, 18.0),
                                TextStyle::new(13.0, 700, accent.text, Align::Left),
                            )?;
                            painter.text(
                                "Documentos",
                                Rect::new(wide.x + 14.0, wide.y + 32.0, wide.w - 28.0, 20.0),
                                TextStyle::new(14.0, 600, accent.text, Align::Left),
                            )?;
                            painter.text(
                                r"C:\Users\USUARIO\Documents",
                                Rect::new(wide.x + 14.0, wide.y + 54.0, wide.w - 28.0, 18.0),
                                TextStyle::new(11.5, 500, accent.muted_faint, Align::Left),
                            )?;
                            Ok(())
                        });
                        painter.pop_clip();
                        result
                    })?;
                    Ok(())
                })
            })
            .expect("dibujo de captura");
        target.save_png(&out_dir.join(name)).expect("guardar PNG");
    }
}
