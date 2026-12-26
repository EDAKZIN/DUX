//! Tema de DUX: paleta oscura y clara compartida por la isla y las ventanas.

/// Color RGBA de 8 bits por canal (alfa recto; Direct2D lo premultiplica al pintar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Default for Rgba {
    fn default() -> Self {
        Self::TRANSPARENT
    }
}

impl Rgba {
    pub const WHITE: Self = Self(255, 255, 255, 255);
    pub const BLACK: Self = Self(0, 0, 0, 255);
    pub const TRANSPARENT: Self = Self(0, 0, 0, 0);

    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self(self.0, self.1, self.2, alpha)
    }

    /// Interpola linealmente entre dos colores (`t` 0 = self, 1 = other; se limita a 0..=1).
    /// Un `t` no finito devuelve `self`.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        if !t.is_finite() {
            return self;
        }
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self(
            mix(self.0, other.0),
            mix(self.1, other.1),
            mix(self.2, other.2),
            mix(self.3, other.3),
        )
    }

    /// Luminancia relativa sRGB (0 = negro, 1 = blanco); ignora el alfa.
    pub fn luminance(self) -> f32 {
        fn channel(value: u8) -> f32 {
            let c = value as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// Color de texto legible sobre este color de fondo: tinta oscura si es claro, blanca si no.
    pub fn readable_ink(self) -> Self {
        if self.luminance() > 0.42 {
            Self(17, 19, 24, 255)
        } else {
            Self(255, 255, 255, 255)
        }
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
    /// Texto terciario (pistas, rutas, unidades y datos sin valor); mantiene contraste
    /// >= 4,5:1 sobre `card` y `window` en ambos temas.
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
    /// Tema oscuro con isla de vidrio. La superficie de la isla va casi opaca (alfa 244,
    /// 96 %) con un degradado vertical sutil para que el escritorio no se lea a través.
    pub const fn dark() -> Self {
        Self {
            surface: Rgba(26, 28, 33, 244),
            surface_top: Rgba(26, 28, 33, 244),
            surface_bottom: Rgba(21, 23, 27, 244),
            window: Rgba(15, 16, 19, 255),
            card: Rgba(27, 29, 35, 255),
            track: Rgba(51, 54, 63, 255),
            text: Rgba(245, 246, 248, 255),
            muted: Rgba(154, 163, 178, 255),
            // 5,5:1 sobre card y 6,2:1 sobre window (antes 3,48:1 / 3,94:1).
            muted_faint: Rgba(0x8B, 0x94, 0xA5, 255),
            accent: ACCENT_DARK,
            on_accent: Rgba(17, 19, 24, 255),
            line: Rgba(255, 255, 255, 20),
            border: Rgba(255, 255, 255, 22),
            danger: Rgba(0xF8, 0x71, 0x71, 255),
            // Tarjetas interiores al 8,6 % de blanco para distinguirse sobre la base opaca.
            glass: Rgba(255, 255, 255, 22),
            glass_strong: Rgba(255, 255, 255, 32),
            glass_hover: Rgba(255, 255, 255, 46),
            accent_soft: ACCENT_DARK.with_alpha(ACCENT_SOFT_ALPHA),
            load: LOAD_DARK,
            is_light: false,
        }
    }

    /// Tema claro con isla de vidrio. Superficie casi opaca (alfa 244) con degradado sutil.
    pub const fn light() -> Self {
        Self {
            surface: Rgba(247, 248, 250, 244),
            surface_top: Rgba(247, 248, 250, 244),
            surface_bottom: Rgba(240, 242, 245, 244),
            window: Rgba(246, 247, 250, 255),
            card: Rgba(255, 255, 255, 255),
            track: Rgba(219, 222, 229, 255),
            text: Rgba(20, 20, 25, 255),
            muted: Rgba(92, 98, 110, 255),
            // 5,2:1 sobre card y 4,8:1 sobre window (antes 2,63:1 / 2,46:1).
            muted_faint: Rgba(0x64, 0x6E, 0x7C, 255),
            accent: ACCENT_LIGHT,
            on_accent: Rgba(255, 255, 255, 255),
            line: Rgba(0, 0, 0, 18),
            border: Rgba(0, 0, 0, 20),
            danger: Rgba(0xDC, 0x26, 0x26, 255),
            // Tarjetas interiores al 5,1 % de negro para marcar presencia sobre la base clara.
            glass: Rgba(0, 0, 0, 13),
            glass_strong: Rgba(0, 0, 0, 22),
            glass_hover: Rgba(0, 0, 0, 32),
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

    /// Color de éxito legible sobre el tema (pastel en oscuro, tinta oscurecida en claro).
    pub const fn success(&self) -> Rgba {
        if self.is_light {
            accents::ink_on_light(accents::SUCCESS)
        } else {
            accents::SUCCESS
        }
    }

    /// Color de aviso legible sobre el tema (pastel en oscuro, tinta oscurecida en claro).
    pub const fn warning(&self) -> Rgba {
        if self.is_light {
            accents::ink_on_light(accents::WARNING)
        } else {
            accents::WARNING
        }
    }

    /// Color informativo (azul de carga) legible sobre el tema.
    pub const fn info(&self) -> Rgba {
        self.load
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
        Calendar,
        Search,
        Music,
        Performance,
        Downloads,
        ScreenTime,
        Ports,
        Extras,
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
    pub(crate) const fn ink_on_light(color: Rgba) -> Rgba {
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
#[path = "../tests/unit/theme_tests.rs"]
mod tests;
