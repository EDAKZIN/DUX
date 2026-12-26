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
    assert_eq!(t.surface_top, Rgba(18, 19, 23, 214));
    assert_eq!(t.surface_bottom, Rgba(18, 19, 23, 214));
    assert_eq!(t.glass, Rgba(255, 255, 255, 13));
    assert_eq!(t.glass_strong, Rgba(255, 255, 255, 23));
    assert_eq!(t.glass_hover, Rgba(255, 255, 255, 36));
    assert_eq!(t.line, Rgba(255, 255, 255, 20));
    assert_eq!(t.border, Rgba(255, 255, 255, 22));
    assert_eq!(t.card, Rgba(0x1B, 0x1D, 0x23, 0xFF));
    assert_eq!(t.track, Rgba(0x33, 0x36, 0x3F, 0xFF));
    assert_eq!(t.text, Rgba(0xF5, 0xF6, 0xF8, 0xFF));
    assert_eq!(t.muted, Rgba(0x9A, 0xA3, 0xB2, 0xFF));
    assert_eq!(t.muted_faint, Rgba(0x6B, 0x72, 0x80, 0xFF));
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
    assert_eq!(t.surface_top, Rgba(248, 249, 251, 226));
    assert_eq!(t.surface_bottom, Rgba(248, 249, 251, 226));
    assert_eq!(t.glass, Rgba(0, 0, 0, 9));
    assert_eq!(t.glass_strong, Rgba(0, 0, 0, 16));
    assert_eq!(t.glass_hover, Rgba(0, 0, 0, 26));
    assert_eq!(t.line, Rgba(0, 0, 0, 18));
    assert_eq!(t.border, Rgba(0, 0, 0, 20));
    assert_eq!(t.text, Rgba(0x14, 0x14, 0x19, 0xFF));
    assert_eq!(t.muted, Rgba(0x5C, 0x62, 0x6E, 0xFF));
    assert_eq!(t.muted_faint, Rgba(0x9A, 0xA0, 0xAA, 0xFF));
    assert!(luminance(t.text) < 0.05);
    assert_eq!(Theme::for_system(true), t);
    assert_eq!(Theme::for_system(false), Theme::dark());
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
    }
    assert!(contrast(Theme::dark().muted_faint, Theme::dark().window) >= 3.5);
    assert!(contrast(Theme::light().muted_faint, Theme::light().card) >= 2.5);
}

#[test]
fn acentos_por_modulo() {
    // Paleta monocroma: todos los módulos comparten el mismo trazo claro/oscuro.
    let modulos = [
        ModuleAccent::Home,
        ModuleAccent::Running,
        ModuleAccent::Tools,
        ModuleAccent::Notes,
        ModuleAccent::Todo,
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
