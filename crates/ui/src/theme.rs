//! Tema de DUX: paleta oscura y clara compartida por la isla y las ventanas.

/// Color RGBA de 8 bits por canal (alfa recto; Direct2D lo premultiplica al pintar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const WHITE: Self = Self(255, 255, 255, 255);
    pub const BLACK: Self = Self(0, 0, 0, 255);

    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self(self.0, self.1, self.2, alpha)
    }
}

/// Paleta de la interfaz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Fondo de la pill (puede ser translúcido).
    pub surface: Rgba,
    /// Fondo sólido de ventanas y paneles.
    pub window: Rgba,
    /// Tarjetas, sidebar e interruptores apagados.
    pub card: Rgba,
    /// Pista de controles (segmentados, barras).
    pub track: Rgba,
    /// Texto principal.
    pub text: Rgba,
    /// Texto secundario.
    pub muted: Rgba,
    /// Color de acento e indicadores.
    pub accent: Rgba,
    /// Texto y controles sobre el color de acento.
    pub on_accent: Rgba,
    /// Separadores y líneas.
    pub line: Rgba,
    /// Errores y acciones destructivas.
    pub danger: Rgba,
    /// Tarjetas translúcidas sobre superficies con vidrio (isla, barras de herramientas).
    pub glass: Rgba,
    /// Elemento translúcido resaltado o pulsado dentro de una superficie con vidrio.
    pub glass_strong: Rgba,
    /// Fondo suave del color de acento (insignias, círculos de icono).
    pub accent_soft: Rgba,
    /// Indicador de tema oscuro del sistema.
    pub is_light: bool,
}

impl Theme {
    /// Tema oscuro con fondo ligeramente translúcido.
    pub const fn dark() -> Self {
        Self {
            surface: Rgba(18, 18, 22, 235),
            window: Rgba(17, 17, 20, 255),
            card: Rgba(30, 31, 36, 255),
            track: Rgba(58, 61, 70, 255),
            text: Rgba(245, 245, 247, 255),
            muted: Rgba(158, 164, 176, 255),
            accent: Rgba(110, 168, 254, 255),
            on_accent: Rgba(12, 16, 24, 255),
            line: Rgba(255, 255, 255, 40),
            danger: Rgba(255, 107, 107, 255),
            glass: Rgba(255, 255, 255, 14),
            glass_strong: Rgba(255, 255, 255, 30),
            accent_soft: Rgba(110, 168, 254, 52),
            is_light: false,
        }
    }

    /// Tema claro con fondo ligeramente translúcido.
    pub const fn light() -> Self {
        Self {
            surface: Rgba(250, 250, 252, 240),
            window: Rgba(246, 247, 250, 255),
            card: Rgba(255, 255, 255, 255),
            track: Rgba(219, 222, 229, 255),
            text: Rgba(20, 20, 24, 255),
            muted: Rgba(92, 98, 110, 255),
            accent: Rgba(37, 99, 235, 255),
            on_accent: Rgba(255, 255, 255, 255),
            line: Rgba(0, 0, 0, 36),
            danger: Rgba(196, 43, 43, 255),
            glass: Rgba(0, 0, 0, 10),
            glass_strong: Rgba(0, 0, 0, 20),
            accent_soft: Rgba(37, 99, 235, 34),
            is_light: true,
        }
    }

    /// Tema del sistema según `AppsUseLightTheme`.
    pub const fn for_system(light: bool) -> Self {
        if light { Self::light() } else { Self::dark() }
    }
}
