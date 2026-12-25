//! Tema de DUX: paleta oscura y clara compartida por la isla y las ventanas.

/// Color RGBA de 8 bits por canal (alfa recto; Direct2D lo premultiplica al pintar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const WHITE: Self = Self(255, 255, 255, 255);
    pub const BLACK: Self = Self(0, 0, 0, 255);
    pub const TRANSPARENT: Self = Self(0, 0, 0, 0);

    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self(self.0, self.1, self.2, alpha)
    }
}

/// Alfa del fondo suave de acento: ~20 %.
const ACCENT_SOFT_ALPHA: u8 = 51;

/// Acento base de la interfaz en tema oscuro (azul).
pub const ACCENT_DARK: Rgba = Rgba(0xE5, 0xE7, 0xEB, 255);
/// Color de las barras de carga (único sitio donde el color es protagonista).
pub const LOAD_DARK: Rgba = Rgba(0x7D, 0xD3, 0xFC, 255);
pub const LOAD_LIGHT: Rgba = Rgba(0x3B, 0x82, 0xF6, 255);
/// Acento base de la interfaz en tema claro (azul oscuro).
pub const ACCENT_LIGHT: Rgba = Rgba(0x18, 0x18, 0x1B, 255);

/// Paleta de la interfaz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Fondo de la pill (puede ser translúcido).
    pub surface: Rgba,
    /// Extremo superior del degradado de la isla (`surface_top` → `surface_bottom`).
    pub surface_top: Rgba,
    /// Extremo inferior del degradado de la isla.
    pub surface_bottom: Rgba,
    /// Fondo sólido de ventanas y paneles.
    pub window: Rgba,
    /// Tarjetas de ventana (opacas) e interruptores apagados.
    pub card: Rgba,
    /// Pista de controles (segmentados, barras) en ventanas.
    pub track: Rgba,
    /// Texto principal.
    pub text: Rgba,
    /// Texto secundario.
    pub muted: Rgba,
    /// Texto deshabilitado, unidades y datos sin valor.
    pub muted_faint: Rgba,
    /// Color de acento e indicadores.
    pub accent: Rgba,
    /// Texto y controles sobre el color de acento.
    pub on_accent: Rgba,
    /// Separadores y líneas.
    pub line: Rgba,
    /// Borde interior de 1 DIP de la isla, tarjetas de vidrio y controles.
    pub border: Rgba,
    /// Errores y acciones destructivas.
    pub danger: Rgba,
    /// Tarjetas translúcidas sobre superficies con vidrio (isla, barras de herramientas).
    pub glass: Rgba,
    /// Elemento translúcido resaltado o pulsado dentro de una superficie con vidrio.
    pub glass_strong: Rgba,
    /// Hover de botones, pestañas y filas sobre vidrio.
    pub glass_hover: Rgba,
    /// Fondo suave del color de acento (insignias, círculos de icono).
    pub accent_soft: Rgba,
    /// Color de barras de carga y progreso.
    pub load: Rgba,
    /// Indicador de tema claro del sistema.
    pub is_light: bool,
}

impl Theme {
    /// Tema oscuro con isla de vidrio.
    pub const fn dark() -> Self {
        Self {
            surface: Rgba(18, 19, 23, 214),
            surface_top: Rgba(18, 19, 23, 214),
            surface_bottom: Rgba(18, 19, 23, 214),
            window: Rgba(15, 16, 19, 255),
            card: Rgba(27, 29, 35, 255),
            track: Rgba(51, 54, 63, 255),
            text: Rgba(245, 246, 248, 255),
            muted: Rgba(154, 163, 178, 255),
            muted_faint: Rgba(107, 114, 128, 255),
            accent: ACCENT_DARK,
            on_accent: Rgba(17, 19, 24, 255),
            line: Rgba(255, 255, 255, 20),
            border: Rgba(255, 255, 255, 22),
            danger: Rgba(0xF8, 0x71, 0x71, 255),
            glass: Rgba(255, 255, 255, 13),
            glass_strong: Rgba(255, 255, 255, 23),
            glass_hover: Rgba(255, 255, 255, 36),
            accent_soft: ACCENT_DARK.with_alpha(ACCENT_SOFT_ALPHA),
            load: LOAD_DARK,
            is_light: false,
        }
    }

    /// Tema claro con isla de vidrio.
    pub const fn light() -> Self {
        Self {
            surface: Rgba(248, 249, 251, 226),
            surface_top: Rgba(248, 249, 251, 226),
            surface_bottom: Rgba(248, 249, 251, 226),
            window: Rgba(246, 247, 250, 255),
            card: Rgba(255, 255, 255, 255),
            track: Rgba(219, 222, 229, 255),
            text: Rgba(20, 20, 25, 255),
            muted: Rgba(92, 98, 110, 255),
            muted_faint: Rgba(154, 160, 170, 255),
            accent: ACCENT_LIGHT,
            on_accent: Rgba(255, 255, 255, 255),
            line: Rgba(0, 0, 0, 18),
            border: Rgba(0, 0, 0, 20),
            danger: Rgba(0xDC, 0x26, 0x26, 255),
            glass: Rgba(0, 0, 0, 9),
            glass_strong: Rgba(0, 0, 0, 16),
            glass_hover: Rgba(0, 0, 0, 26),
            accent_soft: ACCENT_LIGHT.with_alpha(ACCENT_SOFT_ALPHA),
            load: LOAD_LIGHT,
            is_light: true,
        }
    }

    /// Tema del sistema según `AppsUseLightTheme`.
    pub const fn for_system(light: bool) -> Self {
        if light { Self::light() } else { Self::dark() }
    }

    /// Devuelve el tema con otro acento y recalcula `accent_soft` al ~20 % de alfa.
    pub const fn with_accent(mut self, accent: Rgba) -> Self {
        let accent = accent.with_alpha(255);
        self.accent = accent;
        self.accent_soft = accent.with_alpha(ACCENT_SOFT_ALPHA);
        self
    }
}

/// Acentos por módulo y por métrica, con su tinta legible en tema claro.
pub mod accents {
    use super::Rgba;

    /// Acento de cada módulo o pestaña de la isla.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ModuleAccent {
        Home,
        Running,
        Tools,
        Notes,
        Todo,
        Calendar,
        Search,
        Music,
        Performance,
        Downloads,
        ScreenTime,
        Settings,
    }

    /// Acento de cada métrica de Rendimiento y de las sparklines.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum MetricAccent {
        Cpu,
        Gpu,
        Fps,
        Ram,
        Vram,
        Disk,
        Net,
    }

    /// Éxito (indicadores y estados completados).
    pub const SUCCESS: Rgba = Rgba(0x86, 0xEF, 0xAC, 0xFF);
    /// Aviso.
    pub const WARNING: Rgba = Rgba(0xFC, 0xD3, 0x4D, 0xFF);
    /// Error.
    pub const ERROR: Rgba = Rgba(0xF8, 0x71, 0x71, 0xFF);

    /// Oscurece un color al 70 % para usarlo como texto o icono sobre fondo claro.
    const fn ink_on_light(color: Rgba) -> Rgba {
        Rgba(
            (color.0 as u16 * 58 / 100) as u8,
            (color.1 as u16 * 58 / 100) as u8,
            (color.2 as u16 * 58 / 100) as u8,
            255,
        )
    }

    impl ModuleAccent {
        /// Color base del módulo, saturado y legible sobre vidrio oscuro.
        pub const fn color(self) -> Rgba {
            // Paleta monocroma: el color queda para datos (barras, avisos, gráficas).
            Rgba(0xE5, 0xE7, 0xEB, 0xFF)
        }

        /// Tinta para texto e iconos: el color base, oscurecido ~30 % en tema claro.
        pub const fn ink(self, is_light: bool) -> Rgba {
            if is_light {
                ink_on_light(self.color())
            } else {
                self.color()
            }
        }
    }

    impl MetricAccent {
        /// Color base de la métrica.
        pub const fn color(self) -> Rgba {
            match self {
                MetricAccent::Cpu => Rgba(0x7D, 0xD3, 0xFC, 0xFF),
                MetricAccent::Gpu => Rgba(0x86, 0xEF, 0xAC, 0xFF),
                MetricAccent::Fps => Rgba(0xFD, 0xE6, 0x8A, 0xFF),
                MetricAccent::Ram => Rgba(0xC4, 0xB5, 0xFD, 0xFF),
                MetricAccent::Vram => Rgba(0xF9, 0xA8, 0xD4, 0xFF),
                MetricAccent::Disk => Rgba(0xFC, 0xD3, 0x4D, 0xFF),
                MetricAccent::Net => Rgba(0x93, 0xC5, 0xFD, 0xFF),
            }
        }

        /// Tinta para texto e iconos: el color base, oscurecido ~30 % en tema claro.
        pub const fn ink(self, is_light: bool) -> Rgba {
            if is_light {
                ink_on_light(self.color())
            } else {
                self.color()
            }
        }
    }

    /// Acento del módulo para tema oscuro o claro.
    pub const fn module_accent(module: ModuleAccent, is_light: bool) -> Rgba {
        module.ink(is_light)
    }

    /// Acento de la métrica para tema oscuro o claro.
    pub const fn metric_accent(metric: MetricAccent, is_light: bool) -> Rgba {
        metric.ink(is_light)
    }
}

#[cfg(test)]
mod tests {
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
}
