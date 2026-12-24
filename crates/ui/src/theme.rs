//! Tema mínimo de DUX: colores claros y oscuros.

/// Color RGBA de 8 bits por canal (alfa recto; Direct2D lo premultiplica al pintar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const WHITE: Self = Self(255, 255, 255, 255);

    pub const fn with_alpha(self, alpha: u8) -> Self {
        Self(self.0, self.1, self.2, alpha)
    }
}

/// Paleta de la interfaz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Fondo de la pill y de los paneles.
    pub surface: Rgba,
    /// Texto principal.
    pub text: Rgba,
    /// Texto secundario.
    pub muted: Rgba,
    /// Color de acento e indicadores.
    pub accent: Rgba,
    /// Separadores y líneas.
    pub line: Rgba,
}

impl Theme {
    /// Tema oscuro con fondo ligeramente translúcido.
    pub const fn dark() -> Self {
        Self {
            surface: Rgba(18, 18, 22, 235),
            text: Rgba(245, 245, 247, 255),
            muted: Rgba(158, 164, 176, 255),
            accent: Rgba(110, 168, 254, 255),
            line: Rgba(255, 255, 255, 40),
        }
    }

    /// Tema claro con fondo ligeramente translúcido.
    pub const fn light() -> Self {
        Self {
            surface: Rgba(250, 250, 252, 240),
            text: Rgba(20, 20, 24, 255),
            muted: Rgba(92, 98, 110, 255),
            accent: Rgba(37, 99, 235, 255),
            line: Rgba(0, 0, 0, 36),
        }
    }
}
