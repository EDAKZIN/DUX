//! Vistas tipadas de resultado de las herramientas.
//!
//! Una herramienta puede seguir devolviendo solo `text` (se pinta como hasta ahora) o
//! acompañarlo de una `ResultView` para que el panel elija un renderer propio. El texto
//! se conserva siempre como respaldo y para copiar o guardar.

/// Vista de resultado. El panel de Herramientas despacha por esta variante.
#[derive(Clone, Debug, PartialEq)]
pub enum ResultView {
    /// Tarjetas KPI (héroe + items).
    Stats(StatsView),
    /// Resultado del test de velocidad (medidor + cifras).
    SpeedTest(SpeedTestView),
    /// Lista de barras proporcionales.
    Bars(BarsView),
    /// Grupos clave/valor.
    KeyValues(KeyValuesView),
    /// Tabla con cabecera.
    Table(TableView),
    /// Texto monoespaciado con líneas.
    Code(CodeView),
    /// Diff unificado/simplificado.
    Diff(DiffView),
    /// Lista de archivos generados.
    Files(FilesView),
    /// Muestra de color + formatos.
    Color(ColorView),
    /// Paleta de colores con porcentajes.
    Palette(PaletteView),
}

/// Dato de una tarjeta KPI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatItem {
    pub label: String,
    pub value: String,
    pub unit: Option<String>,
    pub detail: Option<String>,
    /// Marca el dato destacado: se pinta primero y más grande.
    pub hero: bool,
}

impl StatItem {
    /// Item con etiqueta y valor; sin unidad, detalle ni héroe.
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            unit: None,
            detail: None,
            hero: false,
        }
    }

    /// Añade la unidad junto al valor.
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    /// Añade una línea de detalle bajo el valor.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Marca el item como el destacado (héroe).
    pub fn hero(mut self) -> Self {
        self.hero = true;
        self
    }
}

/// Vista de tarjetas KPI; debe tener al menos un item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatsView {
    pub items: Vec<StatItem>,
}

/// Resultado del test de velocidad.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpeedTestView {
    pub download_mbps: f32,
    pub upload_mbps: f32,
    pub latency_ms: f32,
    pub server: Option<String>,
}

/// Fila de una lista de barras proporcionales.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarRowView {
    pub label: String,
    pub value: String,
    /// Fracción 0..=1 del ancho de la barra.
    pub frac: f32,
}

/// Lista de barras con título opcional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarsView {
    pub title: Option<String>,
    pub rows: Vec<BarRowView>,
}

/// Par clave/valor de un grupo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyValueRow {
    pub key: String,
    pub value: String,
    /// Pinta el valor con fuente monoespaciada.
    pub mono: bool,
}

impl KeyValueRow {
    /// Par clave/valor en texto normal; encadena `.mono()` si el valor es técnico.
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            mono: false,
        }
    }

    /// Marca el valor como monoespaciado.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

/// Grupo de pares clave/valor con rótulo opcional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyValueGroup {
    pub title: String,
    pub rows: Vec<KeyValueRow>,
}

/// Vista de grupos clave/valor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyValuesView {
    pub groups: Vec<KeyValueGroup>,
}

/// Tabla de solo lectura con cabecera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableView {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Índices (0-based) de las columnas que se pintan en monoespaciada.
    pub mono_columns: Vec<usize>,
}

/// Texto monoespaciado con título opcional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeView {
    pub title: Option<String>,
    pub source: String,
}

/// Diff unificado (`--- `/`+++ `/`@@`) o simplificado (`= `, `- `, `+ `).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffView {
    pub title: Option<String>,
    pub unified: String,
}

/// Archivo de una lista de salida.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileItemView {
    pub name: String,
    /// Línea secundaria, p. ej. "1,2 MB · PNG".
    pub detail: String,
    /// Glifo de icono propio; si es `None` el renderer lo deduce por la extensión.
    pub glyph: Option<String>,
}

/// Lista de archivos generados y carpeta de salida opcional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilesView {
    pub items: Vec<FileItemView>,
    pub folder: Option<String>,
}

/// Muestra de color con sus formatos y filas extra opcionales.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColorView {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub hex: String,
    pub rgb: String,
    pub hsl: Option<String>,
    pub extra: Vec<KeyValueRow>,
}

/// Color de una paleta con su proporción (0..=100 %).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaletteColor {
    pub hex: String,
    pub rgb: [u8; 3],
    pub percent: f32,
}

/// Paleta de colores con título opcional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaletteView {
    pub title: Option<String>,
    pub colors: Vec<PaletteColor>,
}

#[cfg(test)]
#[path = "../tests/unit/result_tests.rs"]
mod tests;
