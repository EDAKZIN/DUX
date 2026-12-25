//! Monitor de rendimiento: ajustes persistentes, lógica de muestreo y formato de valores.

pub mod history;
pub mod overlay;
pub mod palette;
pub mod panel;
pub mod storage;
pub use history::{HISTORY_LEN, History};
pub use overlay::{
    OVERLAY_HEIGHT, OverlayField, draw_overlay, draws_pill_background, overlay_bg_alpha,
    overlay_fields, overlay_label, overlay_size,
};
pub use panel::{
    HUD_BUTTON, HUD_POPOVER, METRIC_TOGGLE, METRICS_BUTTON, MetricAlert, MetricGroup,
    OVERLAY_ANCHOR, OVERLAY_ANCHORS, OVERLAY_LABELS_WHITE, OVERLAY_METRIC, OVERLAY_METRICS_BUTTON,
    OVERLAY_TOGGLE, OVERLAY_TRANSPARENCIES, OVERLAY_TRANSPARENCY, PanelAction, PerformancePanel,
    VIEW_COMPACT, VIEW_EXTENDED, metric_alert, metric_group,
};
pub use storage::{
    STORAGE_ALERT_PERCENT, STORAGE_REFRESH, STORAGE_REFRESH_INTERVAL, STORAGE_ROW, StorageDrive,
    StorageKind, StoragePanel, StorageSummary, bar_color, collect_drives, format_percent,
    format_storage_bytes, format_storage_bytes_localized, summarize, summary_line, used_fraction,
    used_percent,
};

use std::path::Path;

use dux_contracts::metrics::{MetricKind, MetricSample, MetricsProvider};
use dux_core::config::MIN_REFRESH_MS;
use dux_core::{logging, storage as core_storage};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Refresco máximo aceptado; por encima se acota para no dejar el monitor congelado.
pub const MAX_REFRESH_MS: u32 = 60_000;
/// Texto fijo para valores no disponibles (clave i18n `performance.na`).
pub const NA: &str = "N/D";
/// Opacidad interna mínima del fondo de la superposición (%): 0 = totalmente transparente.
pub const OVERLAY_OPACITY_MIN: u8 = 0;
/// Opacidad interna máxima del fondo de la superposición (%): 100 = fondo sólido.
pub const OVERLAY_OPACITY_MAX: u8 = 100;
/// Opacidad por defecto del fondo de la superposición (%): 88 = 12 % de transparencia.
pub const OVERLAY_OPACITY_DEFAULT: u8 = 88;

/// Orden canónico de las métricas, el mismo del catálogo y de la vista.
pub const METRIC_ORDER: [MetricKind; 22] = [
    MetricKind::CpuUsage,
    MetricKind::CpuTemperature,
    MetricKind::CpuPower,
    MetricKind::CpuFrequency,
    MetricKind::GpuUsage,
    MetricKind::GpuTemperature,
    MetricKind::GpuPower,
    MetricKind::GpuFan,
    MetricKind::GpuClock,
    MetricKind::Fps,
    MetricKind::RamUsage,
    MetricKind::VramUsage,
    MetricKind::SwapUsage,
    MetricKind::DiskUsage,
    MetricKind::DiskRead,
    MetricKind::DiskWrite,
    MetricKind::NetDown,
    MetricKind::NetUp,
    MetricKind::Ping,
    MetricKind::ProcessCount,
    MetricKind::Battery,
    MetricKind::Uptime,
];

/// Métricas activas de fábrica en la superposición: el conjunto tipo Afterburner (CPU y GPU
/// con uso, temperatura y consumo, FPS, RAM y VRAM). El resto de métricas se pueden activar
/// en el selector de la superposición.
pub fn default_overlay_visible() -> Vec<MetricKind> {
    vec![
        MetricKind::CpuUsage,
        MetricKind::CpuTemperature,
        MetricKind::CpuPower,
        MetricKind::GpuUsage,
        MetricKind::GpuTemperature,
        MetricKind::GpuPower,
        MetricKind::Fps,
        MetricKind::RamUsage,
        MetricKind::VramUsage,
    ]
}

/// Nombre estable de una métrica para el JSON de ajustes.
pub fn metric_key(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::CpuUsage => "cpu_usage",
        MetricKind::CpuTemperature => "cpu_temperature",
        MetricKind::CpuPower => "cpu_power",
        MetricKind::CpuFrequency => "cpu_frequency",
        MetricKind::GpuUsage => "gpu_usage",
        MetricKind::GpuTemperature => "gpu_temperature",
        MetricKind::GpuPower => "gpu_power",
        MetricKind::GpuFan => "gpu_fan",
        MetricKind::GpuClock => "gpu_clock",
        MetricKind::Fps => "fps",
        MetricKind::RamUsage => "ram_usage",
        MetricKind::VramUsage => "vram_usage",
        MetricKind::SwapUsage => "swap_usage",
        MetricKind::DiskUsage => "disk_usage",
        MetricKind::DiskRead => "disk_read",
        MetricKind::DiskWrite => "disk_write",
        MetricKind::NetDown => "net_down",
        MetricKind::NetUp => "net_up",
        MetricKind::Ping => "ping",
        MetricKind::ProcessCount => "process_count",
        MetricKind::Battery => "battery",
        MetricKind::Uptime => "uptime",
    }
}

/// Inversa de `metric_key`; `None` si el nombre no se reconoce.
pub fn metric_from_key(key: &str) -> Option<MetricKind> {
    METRIC_ORDER
        .iter()
        .copied()
        .find(|kind| metric_key(*kind) == key)
}

/// Clave i18n del nombre visible de una métrica.
pub fn metric_label_key(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::CpuUsage => "performance.metric.cpu_usage",
        MetricKind::CpuTemperature => "performance.metric.cpu_temperature",
        MetricKind::CpuPower => "performance.metric.cpu_power",
        MetricKind::CpuFrequency => "performance.metric.cpu_frequency",
        MetricKind::GpuUsage => "performance.metric.gpu_usage",
        MetricKind::GpuTemperature => "performance.metric.gpu_temperature",
        MetricKind::GpuPower => "performance.metric.gpu_power",
        MetricKind::GpuFan => "performance.metric.gpu_fan",
        MetricKind::GpuClock => "performance.metric.gpu_clock",
        MetricKind::Fps => "performance.metric.fps",
        MetricKind::RamUsage => "performance.metric.ram_usage",
        MetricKind::VramUsage => "performance.metric.vram_usage",
        MetricKind::SwapUsage => "performance.metric.swap_usage",
        MetricKind::DiskUsage => "performance.metric.disk_usage",
        MetricKind::DiskRead => "performance.metric.disk_read",
        MetricKind::DiskWrite => "performance.metric.disk_write",
        MetricKind::NetDown => "performance.metric.net_down",
        MetricKind::NetUp => "performance.metric.net_up",
        MetricKind::Ping => "performance.metric.ping",
        MetricKind::ProcessCount => "performance.metric.process_count",
        MetricKind::Battery => "performance.metric.battery",
        MetricKind::Uptime => "performance.metric.uptime",
    }
}

/// Unidad por defecto de cada métrica cuando el proveedor no entrega muestra.
pub fn default_unit(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::CpuUsage
        | MetricKind::GpuUsage
        | MetricKind::GpuFan
        | MetricKind::RamUsage
        | MetricKind::VramUsage
        | MetricKind::SwapUsage
        | MetricKind::DiskUsage
        | MetricKind::Battery => "%",
        MetricKind::CpuTemperature | MetricKind::GpuTemperature => "°C",
        MetricKind::CpuPower | MetricKind::GpuPower => "W",
        MetricKind::CpuFrequency | MetricKind::GpuClock => "MHz",
        MetricKind::Fps => "FPS",
        MetricKind::Ping => "ms",
        MetricKind::NetDown | MetricKind::NetUp | MetricKind::DiskRead | MetricKind::DiskWrite => {
            "MB/s"
        }
        MetricKind::ProcessCount => "",
        // Segundos desde el arranque; la UI los formatea como "3 h 20 min".
        MetricKind::Uptime => "",
    }
}

/// Deduplica y ordena según el catálogo.
fn normalize_visible(kinds: impl IntoIterator<Item = MetricKind>) -> Vec<MetricKind> {
    let wanted: Vec<MetricKind> = kinds.into_iter().collect();
    METRIC_ORDER
        .iter()
        .copied()
        .filter(|kind| wanted.contains(kind))
        .collect()
}

fn serialize_visible<S: Serializer>(
    visible: &[MetricKind],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut seq = serializer.serialize_seq(Some(visible.len()))?;
    for kind in visible {
        seq.serialize_element(metric_key(*kind))?;
    }
    seq.end()
}

fn deserialize_visible<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<MetricKind>, D::Error> {
    let keys = Vec::<String>::deserialize(deserializer)?;
    Ok(normalize_visible(
        keys.iter().filter_map(|key| metric_from_key(key)),
    ))
}

/// Anclaje de la superposición en pantalla.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayAnchor {
    #[default]
    TopCenter,
    TopRight,
    BottomRight,
    BottomLeft,
}

/// Acepta las variantes en mayúsculas/minúsculas y con guiones bajos; un valor
/// desconocido cae en `TopCenter` para no invalidar el resto del JSON.
impl<'de> Deserialize<'de> for OverlayAnchor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer).unwrap_or_default();
        Ok(
            match raw
                .trim()
                .to_ascii_lowercase()
                .replace(['-', ' '], "_")
                .as_str()
            {
                "top_right" | "topright" => Self::TopRight,
                "bottom_right" | "bottomright" => Self::BottomRight,
                "bottom_left" | "bottomleft" => Self::BottomLeft,
                _ => Self::TopCenter,
            },
        )
    }
}

/// Ajustes del monitor, persistidos en su propio JSON (`data/performance.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSettings {
    /// Métricas visibles; se guardan como nombres (`"cpu_usage"`, ...) y en orden canónico.
    #[serde(
        serialize_with = "serialize_visible",
        deserialize_with = "deserialize_visible"
    )]
    pub visible: Vec<MetricKind>,
    /// `true` vista compacta, `false` vista extendida.
    pub compact: bool,
    /// Intervalo de refresco en milisegundos, acotado a `MIN_REFRESH_MS..=MAX_REFRESH_MS`.
    pub refresh_ms: u32,
    /// Posición opcional `(x, y)` en píxeles de pantalla.
    pub position: Option<(i32, i32)>,
    /// Tamaño opcional `(ancho, alto)` en píxeles.
    pub size: Option<(u32, u32)>,
    /// `true` muestra la superposición tipo Afterburner para juegos.
    pub overlay: bool,
    /// Anclaje de la superposición en pantalla.
    pub overlay_anchor: OverlayAnchor,
    /// Métricas visibles en la superposición; se guardan como nombres y en orden canónico.
    #[serde(
        serialize_with = "serialize_visible",
        deserialize_with = "deserialize_visible"
    )]
    pub overlay_visible: Vec<MetricKind>,
    /// Opacidad interna del fondo de la superposición (0..=100 %): 0 = transparente,
    /// 100 = fondo sólido. Es el valor que se guarda en el JSON como `overlay_opacity`;
    /// la UI muestra la inversa, [`PerformanceSettings::overlay_transparency`].
    pub overlay_opacity: u8,
    /// `true` pinta las etiquetas de métricas en blanco en vez de su color.
    pub overlay_labels_white: bool,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            visible: METRIC_ORDER.to_vec(),
            // Por defecto vista extendida: con todas las métricas visibles es la más legible.
            compact: false,
            refresh_ms: Self::DEFAULT_REFRESH_MS,
            position: None,
            size: None,
            overlay: false,
            overlay_anchor: OverlayAnchor::TopCenter,
            overlay_visible: default_overlay_visible(),
            overlay_opacity: OVERLAY_OPACITY_DEFAULT,
            overlay_labels_white: false,
        }
    }
}

impl PerformanceSettings {
    pub const DEFAULT_REFRESH_MS: u32 = 1000;

    /// Carga los ajustes; si el archivo no existe, está corrupto o tiene valores fuera de
    /// rango, devuelve unos ajustes válidos (el archivo corrupto se aparta a `.bad`).
    pub fn load(path: &Path) -> Self {
        let result = core_storage::load_or_recover::<Self>(path);
        if let Some(error) = result.error() {
            logging::warn(&format!(
                "performance: ajustes no validos en {}: {error}",
                path.display()
            ));
        }
        result.data.normalized()
    }

    /// Guarda los ajustes de forma atómica (`.tmp` + renombrado).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        core_storage::save(path, &self.clone().normalized()).map_err(|error| error.to_string())
    }

    /// Corrige los valores fuera de rango o fuera de orden.
    pub fn normalize(&mut self) {
        self.refresh_ms = self.refresh_ms.clamp(MIN_REFRESH_MS, MAX_REFRESH_MS);
        self.visible = normalize_visible(self.visible.iter().copied());
        self.overlay_visible = normalize_visible(self.overlay_visible.iter().copied());
        self.overlay_opacity = self
            .overlay_opacity
            .clamp(OVERLAY_OPACITY_MIN, OVERLAY_OPACITY_MAX);
    }

    pub fn normalized(mut self) -> Self {
        self.normalize();
        self
    }

    pub fn is_visible(&self, kind: MetricKind) -> bool {
        self.visible.contains(&kind)
    }

    /// Añade la métrica en su posición canónica o la quita si ya estaba.
    pub fn toggle_metric(&mut self, kind: MetricKind) {
        if let Some(index) = self.visible.iter().position(|item| *item == kind) {
            self.visible.remove(index);
        } else {
            self.visible.push(kind);
        }
        self.visible = normalize_visible(self.visible.iter().copied());
    }

    pub fn set_compact(&mut self, compact: bool) {
        self.compact = compact;
    }

    pub fn set_refresh_ms(&mut self, refresh_ms: u32) {
        self.refresh_ms = refresh_ms.clamp(MIN_REFRESH_MS, MAX_REFRESH_MS);
    }

    pub fn set_position(&mut self, position: Option<(i32, i32)>) {
        self.position = position;
    }

    pub fn set_size(&mut self, size: Option<(u32, u32)>) {
        self.size = size;
    }

    pub fn set_overlay(&mut self, overlay: bool) {
        self.overlay = overlay;
    }

    pub fn set_overlay_anchor(&mut self, anchor: OverlayAnchor) {
        self.overlay_anchor = anchor;
    }

    pub fn is_overlay_visible(&self, kind: MetricKind) -> bool {
        self.overlay_visible.contains(&kind)
    }

    /// Añade la métrica a la superposición en su posición canónica o la quita si ya estaba.
    pub fn toggle_overlay_metric(&mut self, kind: MetricKind) {
        if let Some(index) = self.overlay_visible.iter().position(|item| *item == kind) {
            self.overlay_visible.remove(index);
        } else {
            self.overlay_visible.push(kind);
        }
        self.overlay_visible = normalize_visible(self.overlay_visible.iter().copied());
    }

    /// Reemplaza las métricas de la superposición, ordenadas, sin duplicados y sin desconocidas.
    pub fn set_overlay_visible(&mut self, kinds: Vec<MetricKind>) {
        self.overlay_visible = normalize_visible(kinds);
    }

    /// Fija la opacidad interna del fondo de la superposición (acotada a 0..=100 %; 0 es
    /// totalmente transparente y 100 fondo sólido).
    pub fn set_overlay_opacity(&mut self, opacity: u8) {
        self.overlay_opacity = opacity.clamp(OVERLAY_OPACITY_MIN, OVERLAY_OPACITY_MAX);
    }

    /// Transparencia visible del fondo de la superposición (0..=100 %): 100 = transparente
    /// (alfa 0, solo textos), 0 = fondo negro sólido (alfa 255). Inversa de `overlay_opacity`.
    pub fn overlay_transparency(&self) -> u8 {
        100u8.saturating_sub(self.overlay_opacity)
    }

    /// Fija la transparencia visible (0..=100 %); guarda `overlay_opacity = 100 - t`.
    pub fn set_overlay_transparency(&mut self, transparency: u8) {
        self.set_overlay_opacity(100 - transparency.min(100));
    }

    /// Alterna las etiquetas blancas de la superposición.
    pub fn toggle_overlay_labels_white(&mut self) {
        self.overlay_labels_white = !self.overlay_labels_white;
    }

    pub fn set_overlay_labels_white(&mut self, white: bool) {
        self.overlay_labels_white = white;
    }
}

/// Envuelve un proveedor de métricas y decide cuándo muestrear según los ajustes.
pub struct Monitor {
    provider: Box<dyn MetricsProvider>,
    settings: PerformanceSettings,
    paused: bool,
    last_sample_ms: Option<u64>,
}

impl Monitor {
    pub fn new(provider: Box<dyn MetricsProvider>, settings: PerformanceSettings) -> Self {
        Self {
            provider,
            settings: settings.normalized(),
            paused: false,
            last_sample_ms: None,
        }
    }

    /// Indica si toca muestrear en `now_ms`; al devolver `true` fija ese instante como muestra.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.paused {
            return false;
        }
        let due = match self.last_sample_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) >= u64::from(self.settings.refresh_ms),
        };
        if due {
            self.last_sample_ms = Some(now_ms);
        }
        due
    }

    /// Muestrea el proveedor y devuelve solo las métricas visibles en orden canónico.
    /// Si el proveedor omite una métrica visible, se entrega con valor `None`.
    pub fn sample(&self) -> Vec<MetricSample> {
        let raw = self.provider.sample();
        let mut samples = Vec::with_capacity(self.settings.visible.len());
        for kind in METRIC_ORDER {
            if !self.settings.is_visible(kind) {
                continue;
            }
            let sample = raw
                .iter()
                .find(|sample| sample.kind == kind)
                .cloned()
                .unwrap_or_else(|| MetricSample::new(kind, None, default_unit(kind)));
            samples.push(sample);
        }
        samples
    }

    /// Pausa el muestreo (por ejemplo, con una aplicación en pantalla completa).
    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_settings(&mut self, settings: PerformanceSettings) {
        self.settings = settings.normalized();
    }

    pub fn settings(&self) -> &PerformanceSettings {
        &self.settings
    }

    pub fn last_sample_ms(&self) -> Option<u64> {
        self.last_sample_ms
    }
}

/// Valor listo para mostrar: `"42%"`, `"45°C"`, `"35.2 W"`, `"3600 MHz"`, `"12.34 MB/s"`,
/// `"312"`, `"144 FPS"`, `"12 ms"` (`"<1 ms"` por debajo de 1), `"8.2 GB"`, `"3 h 20 min"` o `"N/D"`.
pub fn display_value(sample: &MetricSample) -> String {
    let Some(value) = sample.value.filter(|value| value.is_finite()) else {
        return NA.to_string();
    };
    if sample.kind == MetricKind::Uptime {
        return format_uptime(value);
    }
    match sample.unit {
        "%" => format!("{}%", trim_number(value, 1)),
        "°C" => format!("{}°C", trim_number(value, 1)),
        "W" => format!("{} W", trim_number(value, 1)),
        "FPS" | "fps" => format!("{:.0} FPS", value.max(0.0)),
        "ms" => format_ping_ms(value),
        "MHz" => format!("{:.0} MHz", value.max(0.0)),
        "MB/s" => format!("{} MB/s", format_mb_per_s(value)),
        "" => format!("{:.0}", value.max(0.0)),
        "GB" | "MB" => format!("{} {}", trim_number(value, 1), sample.unit),
        other => format!("{} {}", trim_number(value, 1), other),
    }
}

/// Descompone segundos encendidos en (días, horas, minutos), saneando valores raros.
fn uptime_parts(seconds: f32) -> (u64, u64, u64) {
    let secs = if seconds.is_finite() {
        seconds.max(0.0).floor() as u64
    } else {
        0
    };
    (secs / 86_400, (secs % 86_400) / 3600, (secs % 3600) / 60)
}

/// Tiempo encendido legible: `"42 min"`, `"3 h 20 min"`, `"2 d 4 h"`.
pub fn format_uptime(seconds: f32) -> String {
    let (days, hours, minutes) = uptime_parts(seconds);
    if days > 0 {
        if hours > 0 {
            format!("{days} d {hours} h")
        } else {
            format!("{days} d")
        }
    } else if hours > 0 {
        if minutes > 0 {
            format!("{hours} h {minutes} min")
        } else {
            format!("{hours} h")
        }
    } else {
        format!("{minutes} min")
    }
}

/// Tiempo encendido compacto para tarjetas y superposición: `"42m"`, `"3h20m"`, `"2d4h"`.
pub fn format_uptime_short(seconds: f32) -> String {
    let (days, hours, minutes) = uptime_parts(seconds);
    if days > 0 {
        if hours > 0 {
            format!("{days}d{hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        if minutes > 0 {
            format!("{hours}h{minutes}m")
        } else {
            format!("{hours}h")
        }
    } else {
        format!("{minutes}m")
    }
}

/// Latencia en milisegundos sin decimales: `"12 ms"`, y `"<1 ms"` por debajo de 1 ms.
pub fn format_ping_ms(value: f32) -> String {
    if value < 1.0 {
        "<1 ms".to_string()
    } else {
        format!("{:.0} ms", value)
    }
}

/// Número de una tasa en MB/s (sin unidad): dos decimales por debajo de 100 y uno desde ahí.
pub(crate) fn format_mb_per_s(value: f32) -> String {
    let value = value.max(0.0);
    if value < 100.0 {
        format!("{value:.2}")
    } else {
        format!("{value:.1}")
    }
}

pub(crate) fn trim_number(value: f32, decimals: usize) -> String {
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".into()
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dux-performance-{name}-{nanos}"));
        dir.join("performance.json")
    }

    struct FakeProvider {
        calls: Arc<AtomicUsize>,
        samples: Vec<MetricSample>,
    }

    impl FakeProvider {
        fn new(calls: Arc<AtomicUsize>, samples: Vec<MetricSample>) -> Self {
            Self { calls, samples }
        }
    }

    impl MetricsProvider for FakeProvider {
        fn sample(&self) -> Vec<MetricSample> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.samples.clone()
        }
    }

    fn provider_with(samples: Vec<MetricSample>) -> (Arc<AtomicUsize>, Box<dyn MetricsProvider>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = Box::new(FakeProvider::new(calls.clone(), samples));
        (calls, provider)
    }

    #[test]
    fn ajustes_por_defecto() {
        // El orden de la vista sigue siempre al catálogo de contratos (crece con él).
        assert_eq!(METRIC_ORDER.as_slice(), MetricKind::ALL);
        let settings = PerformanceSettings::default();
        assert_eq!(settings.visible, METRIC_ORDER.to_vec());
        assert!(METRIC_ORDER.len() >= 22);
        assert!(!settings.compact);
        assert_eq!(settings.refresh_ms, 1000);
        assert_eq!(settings.position, None);
        assert_eq!(settings.size, None);
        assert!(!settings.overlay);
        assert_eq!(settings.overlay_anchor, OverlayAnchor::TopCenter);
        // La superposición arranca con el conjunto tipo Afterburner (9 métricas).
        assert_eq!(settings.overlay_visible, default_overlay_visible());
        assert_eq!(settings.overlay_visible.len(), 9);
        assert_eq!(settings.overlay_opacity, 88);
        assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_DEFAULT);
        assert!(!settings.overlay_labels_white);
    }

    #[test]
    fn apariencia_de_la_superposicion_serde_defaults_y_clamps() {
        let path = temp_file("overlay-apariencia");
        fs::create_dir_all(path.parent().unwrap()).unwrap();

        // Ausentes: defaults tolerantes (opacidad 88 = 12 % de transparencia).
        fs::write(&path, r#"{"compact": true}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.overlay_opacity, 88);
        assert_eq!(loaded.overlay_transparency(), 12);
        assert!(!loaded.overlay_labels_white);

        // Valores en rango 0..=100 se respetan; los booleanos también.
        fs::write(
            &path,
            r#"{"overlay_opacity": 5, "overlay_labels_white": true}"#,
        )
        .unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.overlay_opacity, 5);
        assert_eq!(loaded.overlay_transparency(), 95);
        assert!(loaded.overlay_labels_white);

        // El extremo 0 (transparencia 100 %) es válido y se conserva.
        fs::write(&path, r#"{"overlay_opacity": 0}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.overlay_opacity, 0);
        assert_eq!(loaded.overlay_transparency(), 100);

        // Los ajustes guardados antiguos 100/88/70/50 siguen siendo válidos.
        for (opacity, transparency) in [(100, 0), (88, 12), (70, 30), (50, 50)] {
            fs::write(&path, format!(r#"{{"overlay_opacity": {opacity}}}"#)).unwrap();
            let loaded = PerformanceSettings::load(&path);
            assert_eq!(loaded.overlay_transparency(), transparency);
        }

        // El antiguo `overlay_clock` se ignora sin invalidar el archivo.
        fs::write(
            &path,
            r#"{"overlay_labels_white": true, "overlay_clock": true}"#,
        )
        .unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert!(loaded.overlay_labels_white);
        assert!(!path.with_file_name("performance.json.bad").exists());

        fs::write(&path, r#"{"overlay_opacity": 250}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.overlay_opacity, OVERLAY_OPACITY_MAX);
        assert!(!loaded.overlay_labels_white);

        // Roundtrip completo con los nombres estables del JSON, sin resucitar el reloj.
        let mut settings = PerformanceSettings::default();
        settings.set_overlay_opacity(70);
        settings.toggle_overlay_labels_white();
        settings.save(&path).unwrap();
        assert_eq!(PerformanceSettings::load(&path), settings);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"overlay_opacity\": 70"));
        assert!(text.contains("\"overlay_labels_white\": true"));
        assert!(!text.contains("overlay_clock"));
    }

    #[test]
    fn setters_de_apariencia_de_la_superposicion() {
        let mut settings = PerformanceSettings::default();
        assert_eq!(settings.overlay_transparency(), 12);

        settings.set_overlay_opacity(10);
        assert_eq!(settings.overlay_opacity, 10);
        assert_eq!(settings.overlay_transparency(), 90);
        settings.set_overlay_opacity(100);
        assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MAX);
        settings.set_overlay_opacity(0);
        assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MIN);
        assert_eq!(settings.overlay_transparency(), 100);
        settings.set_overlay_opacity(64);
        assert_eq!(settings.overlay_opacity, 64);
        settings.set_overlay_opacity(u8::MAX);
        assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MAX);

        // Transparencia visible: 100 = transparente (opacidad 0), 0 = negro sólido (100).
        settings.set_overlay_transparency(0);
        assert_eq!(settings.overlay_transparency(), 0);
        assert_eq!(settings.overlay_opacity, 100);
        settings.set_overlay_transparency(12);
        assert_eq!(settings.overlay_opacity, 88);
        settings.set_overlay_transparency(30);
        assert_eq!(settings.overlay_opacity, 70);
        settings.set_overlay_transparency(50);
        assert_eq!(settings.overlay_opacity, 50);
        settings.set_overlay_transparency(100);
        assert_eq!(settings.overlay_transparency(), 100);
        assert_eq!(settings.overlay_opacity, 0);
        settings.set_overlay_transparency(200);
        assert_eq!(settings.overlay_transparency(), 100);
        assert_eq!(settings.overlay_opacity, 0);

        settings.toggle_overlay_labels_white();
        assert!(settings.overlay_labels_white);
        settings.toggle_overlay_labels_white();
        assert!(!settings.overlay_labels_white);
        settings.set_overlay_labels_white(true);
        assert!(settings.overlay_labels_white);

        // normalize corrige una opacidad manipulada fuera de rango (0 es válido).
        settings.overlay_opacity = 0;
        settings.normalize();
        assert_eq!(settings.overlay_opacity, 0);
        settings.overlay_opacity = 255;
        settings.normalize();
        assert_eq!(settings.overlay_opacity, OVERLAY_OPACITY_MAX);
    }

    #[test]
    fn overlay_visible_serde_tolerante() {
        let path = temp_file("overlay-visible");
        fs::create_dir_all(path.parent().unwrap()).unwrap();

        // Ausente: por defecto el conjunto tipo Afterburner.
        fs::write(&path, r#"{"compact": true}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.overlay_visible, default_overlay_visible());
        assert_eq!(
            loaded.overlay_visible,
            vec![
                MetricKind::CpuUsage,
                MetricKind::CpuTemperature,
                MetricKind::CpuPower,
                MetricKind::GpuUsage,
                MetricKind::GpuTemperature,
                MetricKind::GpuPower,
                MetricKind::Fps,
                MetricKind::RamUsage,
                MetricKind::VramUsage,
            ]
        );

        // Desconocidas se ignoran; duplicadas y desordenadas se normalizan.
        fs::write(
            &path,
            r#"{"overlay_visible": ["vram_usage", "cpu_usage", "desconocida", "cpu_usage"]}"#,
        )
        .unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(
            loaded.overlay_visible,
            vec![MetricKind::CpuUsage, MetricKind::VramUsage]
        );

        // Lista vacia se respeta (no vuelve a las por defecto).
        fs::write(&path, r#"{"overlay_visible": []}"#).unwrap();
        assert!(PerformanceSettings::load(&path).overlay_visible.is_empty());

        // Roundtrip con nombres estables, sin variantes Rust.
        let mut settings = PerformanceSettings::default();
        settings.toggle_overlay_metric(MetricKind::RamUsage);
        settings.set_overlay(true);
        settings.set_overlay_anchor(OverlayAnchor::BottomRight);
        settings.save(&path).unwrap();
        assert_eq!(PerformanceSettings::load(&path), settings);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"overlay_visible\""));
        assert!(!text.contains("RamUsage"));
    }

    #[test]
    fn toggle_y_set_de_metricas_de_superposicion() {
        let mut settings = PerformanceSettings::default();
        let base = default_overlay_visible();
        assert!(settings.is_overlay_visible(MetricKind::RamUsage));

        settings.toggle_overlay_metric(MetricKind::RamUsage);
        assert!(!settings.is_overlay_visible(MetricKind::RamUsage));
        assert_eq!(settings.overlay_visible.len(), base.len() - 1);

        settings.toggle_overlay_metric(MetricKind::RamUsage);
        assert!(settings.is_overlay_visible(MetricKind::RamUsage));
        assert_eq!(settings.overlay_visible, base);

        // Quitar una del medio y reactivarla la devuelve a su posicion canonica.
        settings.toggle_overlay_metric(MetricKind::Fps);
        assert!(!settings.is_overlay_visible(MetricKind::Fps));
        settings.toggle_overlay_metric(MetricKind::CpuUsage);
        assert!(!settings.is_overlay_visible(MetricKind::CpuUsage));
        settings.toggle_overlay_metric(MetricKind::Fps);
        settings.toggle_overlay_metric(MetricKind::CpuUsage);
        assert_eq!(settings.overlay_visible, base);

        // Una metrica fuera del conjunto por defecto se anade en su posicion canonica.
        settings.toggle_overlay_metric(MetricKind::SwapUsage);
        assert!(settings.is_overlay_visible(MetricKind::SwapUsage));
        let mut esperado = base.clone();
        esperado.push(MetricKind::SwapUsage);
        assert_eq!(settings.overlay_visible, normalize_visible(esperado));
        settings.toggle_overlay_metric(MetricKind::SwapUsage);
        assert_eq!(settings.overlay_visible, base);

        // set_overlay_visible ordena, deduplica e ignora nada (solo recibe MetricKind).
        settings.set_overlay_visible(vec![
            MetricKind::VramUsage,
            MetricKind::CpuUsage,
            MetricKind::VramUsage,
        ]);
        assert_eq!(
            settings.overlay_visible,
            vec![MetricKind::CpuUsage, MetricKind::VramUsage]
        );

        // normalize corrige una lista manipulada directamente.
        settings.overlay_visible = vec![MetricKind::RamUsage, MetricKind::CpuUsage];
        settings.normalize();
        assert_eq!(
            settings.overlay_visible,
            vec![MetricKind::CpuUsage, MetricKind::RamUsage]
        );
    }

    #[test]
    fn anclaje_y_superposicion_serde_y_defaults() {
        assert_eq!(OverlayAnchor::default(), OverlayAnchor::TopCenter);
        let text = serde_json::to_string(&OverlayAnchor::BottomRight).unwrap();
        assert_eq!(text, "\"bottom_right\"");
        for (raw, expected) in [
            ("\"top_center\"", OverlayAnchor::TopCenter),
            ("\"TopRight\"", OverlayAnchor::TopRight),
            ("\"bottom-left\"", OverlayAnchor::BottomLeft),
            ("\"desconocido\"", OverlayAnchor::TopCenter),
        ] {
            let parsed: OverlayAnchor = serde_json::from_str(raw).unwrap();
            assert_eq!(parsed, expected, "valor {raw}");
        }

        let path = temp_file("overlay-json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"overlay": true, "overlay_anchor": "bottom-left"}"#,
        )
        .unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert!(loaded.overlay);
        assert_eq!(loaded.overlay_anchor, OverlayAnchor::BottomLeft);
        assert_eq!(loaded.visible, METRIC_ORDER.to_vec());
        assert!(!loaded.compact);

        // JSON antiguo sin los campos nuevos: defaults tolerantes.
        fs::write(&path, r#"{"compact": true}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert!(loaded.compact);
        assert!(!loaded.overlay);
        assert_eq!(loaded.overlay_anchor, OverlayAnchor::TopCenter);

        // Anclaje inválido no invalida el archivo.
        fs::write(&path, r#"{"overlay": true, "overlay_anchor": 42}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert!(loaded.overlay);
        assert_eq!(loaded.overlay_anchor, OverlayAnchor::TopCenter);
        assert!(!path.with_file_name("performance.json.bad").exists());

        let mut settings = PerformanceSettings::default();
        settings.set_overlay(true);
        settings.set_overlay_anchor(OverlayAnchor::BottomLeft);
        settings.save(&path).unwrap();
        assert_eq!(PerformanceSettings::load(&path), settings);
    }

    #[test]
    fn toggle_mantiene_orden_canonico() {
        let mut settings = PerformanceSettings::default();

        settings.toggle_metric(MetricKind::GpuUsage);
        assert!(!settings.is_visible(MetricKind::GpuUsage));
        assert_eq!(settings.visible.len(), METRIC_ORDER.len() - 1);

        settings.toggle_metric(MetricKind::GpuUsage);
        assert!(settings.is_visible(MetricKind::GpuUsage));
        assert_eq!(settings.visible, METRIC_ORDER.to_vec());

        let mut solo_ram = PerformanceSettings {
            visible: Vec::new(),
            ..PerformanceSettings::default()
        };
        solo_ram.toggle_metric(MetricKind::VramUsage);
        solo_ram.toggle_metric(MetricKind::CpuUsage);
        solo_ram.toggle_metric(MetricKind::Fps);
        assert_eq!(
            solo_ram.visible,
            vec![MetricKind::CpuUsage, MetricKind::Fps, MetricKind::VramUsage]
        );

        solo_ram.toggle_metric(MetricKind::Fps);
        assert_eq!(
            solo_ram.visible,
            vec![MetricKind::CpuUsage, MetricKind::VramUsage]
        );
    }

    #[test]
    fn setters_y_validacion() {
        let mut settings = PerformanceSettings::default();

        settings.set_compact(true);
        assert!(settings.compact);

        settings.set_refresh_ms(10);
        assert_eq!(settings.refresh_ms, MIN_REFRESH_MS);
        settings.set_refresh_ms(MIN_REFRESH_MS);
        assert_eq!(settings.refresh_ms, MIN_REFRESH_MS);
        settings.set_refresh_ms(1500);
        assert_eq!(settings.refresh_ms, 1500);
        settings.set_refresh_ms(u32::MAX);
        assert_eq!(settings.refresh_ms, MAX_REFRESH_MS);

        settings.set_position(Some((120, -40)));
        assert_eq!(settings.position, Some((120, -40)));
        settings.set_position(None);
        assert_eq!(settings.position, None);

        settings.set_size(Some((320, 180)));
        assert_eq!(settings.size, Some((320, 180)));

        // normalize corrige refresh y visible manipulados directamente.
        settings.refresh_ms = 1;
        settings.visible = vec![
            MetricKind::VramUsage,
            MetricKind::CpuUsage,
            MetricKind::VramUsage,
        ];
        settings.normalize();
        assert_eq!(settings.refresh_ms, MIN_REFRESH_MS);
        assert_eq!(
            settings.visible,
            vec![MetricKind::CpuUsage, MetricKind::VramUsage]
        );
    }

    #[test]
    fn claves_de_metricas_ida_y_vuelta() {
        for kind in METRIC_ORDER {
            let key = metric_key(kind);
            assert_eq!(metric_from_key(key), Some(kind));
            assert!(metric_label_key(kind).starts_with("performance.metric."));
            if matches!(kind, MetricKind::ProcessCount | MetricKind::Uptime) {
                // Los procesos no llevan unidad visible; el uptime va en segundos y se formatea.
                assert_eq!(default_unit(kind), "");
            } else {
                assert!(!default_unit(kind).is_empty());
            }
        }
        assert_eq!(metric_from_key("desconocida"), None);
        assert_eq!(metric_key(MetricKind::CpuUsage), "cpu_usage");
        assert_eq!(metric_key(MetricKind::Fps), "fps");
        assert_eq!(metric_key(MetricKind::VramUsage), "vram_usage");
        for (kind, key, label_key, unit) in [
            (
                MetricKind::CpuFrequency,
                "cpu_frequency",
                "performance.metric.cpu_frequency",
                "MHz",
            ),
            (
                MetricKind::GpuFan,
                "gpu_fan",
                "performance.metric.gpu_fan",
                "%",
            ),
            (
                MetricKind::GpuClock,
                "gpu_clock",
                "performance.metric.gpu_clock",
                "MHz",
            ),
            (
                MetricKind::SwapUsage,
                "swap_usage",
                "performance.metric.swap_usage",
                "%",
            ),
            (
                MetricKind::DiskUsage,
                "disk_usage",
                "performance.metric.disk_usage",
                "%",
            ),
            (
                MetricKind::DiskRead,
                "disk_read",
                "performance.metric.disk_read",
                "MB/s",
            ),
            (
                MetricKind::DiskWrite,
                "disk_write",
                "performance.metric.disk_write",
                "MB/s",
            ),
            (
                MetricKind::NetDown,
                "net_down",
                "performance.metric.net_down",
                "MB/s",
            ),
            (
                MetricKind::NetUp,
                "net_up",
                "performance.metric.net_up",
                "MB/s",
            ),
            (MetricKind::Ping, "ping", "performance.metric.ping", "ms"),
            (
                MetricKind::ProcessCount,
                "process_count",
                "performance.metric.process_count",
                "",
            ),
            (
                MetricKind::Battery,
                "battery",
                "performance.metric.battery",
                "%",
            ),
            (
                MetricKind::Uptime,
                "uptime",
                "performance.metric.uptime",
                "",
            ),
        ] {
            assert_eq!(metric_key(kind), key);
            assert_eq!(metric_from_key(key), Some(kind));
            assert_eq!(metric_label_key(kind), label_key);
            assert_eq!(default_unit(kind), unit);
        }
    }

    #[test]
    fn json_parcial_usa_los_defaults_del_campo_ausente() {
        let path = temp_file("json-parcial");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"compact": true, "refresh_ms": 2000}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded.visible, METRIC_ORDER.to_vec());
        assert!(loaded.compact);
        assert_eq!(loaded.refresh_ms, 2000);
        assert_eq!(loaded.position, None);
        assert_eq!(loaded.size, None);

        fs::write(&path, r#"{"visible": []}"#).unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert!(loaded.visible.is_empty());
        assert!(!loaded.compact);
        assert_eq!(loaded.refresh_ms, PerformanceSettings::DEFAULT_REFRESH_MS);
    }

    #[test]
    fn persistencia_roundtrip() {
        let path = temp_file("roundtrip");
        let mut settings = PerformanceSettings::default();
        settings.toggle_metric(MetricKind::GpuUsage);
        settings.set_compact(true);
        settings.set_refresh_ms(750);
        settings.set_position(Some((10, 20)));
        settings.set_size(Some((280, 160)));
        settings.save(&path).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"cpu_usage\""));
        assert!(text.contains("\"vram_usage\""));
        assert!(!text.contains("GpuUsage"));
        assert!(!path.with_extension("json.tmp").exists());

        assert_eq!(PerformanceSettings::load(&path), settings);
    }

    #[test]
    fn carga_archivo_ausente_o_con_valores_invalidos() {
        let path = temp_file("ausente");
        assert_eq!(
            PerformanceSettings::load(&path),
            PerformanceSettings::default()
        );

        let path = temp_file("parcial");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{
                "visible": ["gpu_usage", "cpu_usage", "cpu_usage", "inexistente"],
                "compact": true,
                "refresh_ms": 5,
                "position": [100, 200]
            }"#,
        )
        .unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(
            loaded.visible,
            vec![MetricKind::CpuUsage, MetricKind::GpuUsage]
        );
        assert!(loaded.compact);
        assert_eq!(loaded.refresh_ms, MIN_REFRESH_MS);
        assert_eq!(loaded.position, Some((100, 200)));
        assert_eq!(loaded.size, None);
    }

    #[test]
    fn archivo_corrupto_se_aparta_y_devuelve_defaults() {
        let path = temp_file("corrupto");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ esto no es json").unwrap();
        let loaded = PerformanceSettings::load(&path);
        assert_eq!(loaded, PerformanceSettings::default());
        let backup = path.with_file_name("performance.json.bad");
        assert!(backup.exists());
        assert!(!path.exists());
    }

    #[test]
    fn tick_respeta_el_refresco() {
        let (calls, provider) = provider_with(Vec::new());
        let mut settings = PerformanceSettings::default();
        settings.set_refresh_ms(500);
        let mut monitor = Monitor::new(provider, settings);

        assert!(monitor.tick(1000));
        assert_eq!(monitor.last_sample_ms(), Some(1000));
        assert!(!monitor.tick(1200));
        assert!(!monitor.tick(1499));
        assert!(monitor.tick(1500));
        assert!(monitor.tick(2000));
        // Un reloj que retrocede no dispara una muestra.
        assert!(!monitor.tick(100));
        assert_eq!(monitor.last_sample_ms(), Some(2000));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn pausa_detiene_el_muestreo_y_reanuda() {
        let (calls, provider) = provider_with(Vec::new());
        let mut monitor = Monitor::new(provider, PerformanceSettings::default());
        assert!(monitor.tick(0));
        assert!(!monitor.tick(500));

        monitor.pause();
        assert!(monitor.is_paused());
        assert!(!monitor.tick(5000));

        monitor.resume();
        assert!(!monitor.is_paused());
        assert!(monitor.tick(5000));
        assert!(monitor.sample().len() == METRIC_ORDER.len());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn sample_filtra_ordena_y_rellena_ausentes() {
        let raw = vec![
            MetricSample::new(MetricKind::CpuUsage, Some(25.5), "%"),
            MetricSample::new(MetricKind::GpuUsage, Some(40.0), "%"),
            MetricSample::new(MetricKind::RamUsage, Some(62.0), "%").with_detail("10 GB / 16 GB"),
            MetricSample::new(MetricKind::VramUsage, None, "%"),
            // Fps no viene: se rellena con None y su unidad por defecto.
        ];
        let (calls, provider) = provider_with(raw);
        let mut settings = PerformanceSettings::default();
        settings.toggle_metric(MetricKind::CpuTemperature);
        let monitor = Monitor::new(provider, settings);

        let samples = monitor.sample();
        let total = METRIC_ORDER.len();
        assert_eq!(samples.len(), total - 1, "se oculto CpuTemperature");
        let kinds: Vec<MetricKind> = samples.iter().map(|sample| sample.kind).collect();
        let expected: Vec<MetricKind> = METRIC_ORDER
            .iter()
            .copied()
            .filter(|kind| *kind != MetricKind::CpuTemperature)
            .collect();
        assert_eq!(kinds, expected);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let by_kind = |kind: MetricKind| samples.iter().find(|sample| sample.kind == kind).unwrap();
        assert_eq!(by_kind(MetricKind::CpuUsage).value, Some(25.5));
        assert_eq!(by_kind(MetricKind::CpuPower).value, None);
        assert_eq!(by_kind(MetricKind::CpuPower).unit, "W");
        assert_eq!(by_kind(MetricKind::CpuFrequency).value, None);
        assert_eq!(by_kind(MetricKind::CpuFrequency).unit, "MHz");
        assert_eq!(by_kind(MetricKind::GpuUsage).value, Some(40.0));
        assert_eq!(by_kind(MetricKind::VramUsage).value, None);
        assert_eq!(by_kind(MetricKind::VramUsage).unit, "%");
        assert_eq!(
            by_kind(MetricKind::RamUsage).detail.as_deref(),
            Some("10 GB / 16 GB")
        );
        let fps = by_kind(MetricKind::Fps);
        assert_eq!(fps.value, None);
        assert_eq!(fps.unit, "FPS");
        assert_eq!(display_value(fps), "N/D");
        // Las nuevas ausentes se rellenan con su unidad por defecto.
        for (kind, unit) in [
            (MetricKind::SwapUsage, "%"),
            (MetricKind::DiskUsage, "%"),
            (MetricKind::DiskRead, "MB/s"),
            (MetricKind::DiskWrite, "MB/s"),
            (MetricKind::NetDown, "MB/s"),
            (MetricKind::NetUp, "MB/s"),
            (MetricKind::Ping, "ms"),
            (MetricKind::ProcessCount, ""),
            (MetricKind::GpuFan, "%"),
            (MetricKind::GpuClock, "MHz"),
            (MetricKind::Battery, "%"),
            (MetricKind::Uptime, ""),
        ] {
            let sample = by_kind(kind);
            assert_eq!(sample.value, None, "{kind:?}");
            assert_eq!(sample.unit, unit, "{kind:?}");
            assert_eq!(display_value(sample), "N/D");
        }
    }

    #[test]
    fn set_settings_normaliza_y_aplica_al_siguiente_tick() {
        let (calls, provider) = provider_with(vec![MetricSample::new(
            MetricKind::RamUsage,
            Some(50.0),
            "%",
        )]);
        let mut monitor = Monitor::new(provider, PerformanceSettings::default());
        assert!(monitor.tick(0));

        let mut settings = PerformanceSettings {
            visible: vec![MetricKind::RamUsage],
            compact: true,
            refresh_ms: 1,
            ..PerformanceSettings::default()
        };
        monitor.set_settings(settings.clone());
        assert_eq!(monitor.settings().refresh_ms, MIN_REFRESH_MS);
        assert_eq!(monitor.settings().visible, vec![MetricKind::RamUsage]);

        // El refresco nuevo es 250 ms.
        assert!(!monitor.tick(249));
        assert!(monitor.tick(250));

        settings.visible.clear();
        monitor.set_settings(settings);
        assert!(monitor.sample().is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn formato_de_valores() {
        let sample = |value: Option<f32>, unit: &'static str| {
            display_value(&MetricSample::new(MetricKind::CpuUsage, value, unit))
        };
        assert_eq!(sample(Some(42.0), "%"), "42%");
        assert_eq!(sample(Some(42.46), "%"), "42.5%");
        assert_eq!(sample(Some(0.0), "%"), "0%");
        assert_eq!(sample(Some(45.0), "°C"), "45°C");
        assert_eq!(sample(Some(45.3), "°C"), "45.3°C");
        assert_eq!(sample(Some(35.26), "W"), "35.3 W");
        assert_eq!(sample(Some(144.4), "FPS"), "144 FPS");
        assert_eq!(sample(Some(60.0), "fps"), "60 FPS");
        // Ping: milisegundos sin decimales y "<1 ms" por debajo de 1.
        assert_eq!(sample(Some(12.0), "ms"), "12 ms");
        assert_eq!(sample(Some(12.6), "ms"), "13 ms");
        assert_eq!(sample(Some(1.0), "ms"), "1 ms");
        assert_eq!(sample(Some(0.4), "ms"), "<1 ms");
        assert_eq!(sample(Some(0.0), "ms"), "<1 ms");
        assert_eq!(sample(None, "ms"), "N/D");
        assert_eq!(
            display_value(&MetricSample::new(MetricKind::Ping, Some(12.0), "ms")),
            "12 ms"
        );
        assert_eq!(format_ping_ms(0.0), "<1 ms");
        assert_eq!(sample(Some(8.24), "GB"), "8.2 GB");
        assert_eq!(sample(Some(512.0), "MB"), "512 MB");
        assert_eq!(sample(Some(-0.01), "%"), "0%");
        // Nuevas unidades: MHz, MB/s (dos decimales bajo 100, uno desde 100) y procesos sin unidad.
        assert_eq!(sample(Some(3599.6), "MHz"), "3600 MHz");
        assert_eq!(sample(Some(3400.0), "MHz"), "3400 MHz");
        assert_eq!(sample(Some(0.0), "MHz"), "0 MHz");
        assert_eq!(sample(Some(0.845), "MB/s"), "0.85 MB/s");
        assert_eq!(sample(Some(12.3), "MB/s"), "12.30 MB/s");
        assert_eq!(sample(Some(99.999), "MB/s"), "100.00 MB/s");
        assert_eq!(sample(Some(100.0), "MB/s"), "100.0 MB/s");
        assert_eq!(sample(Some(123.45), "MB/s"), "123.4 MB/s");
        assert_eq!(sample(Some(-1.0), "MB/s"), "0.00 MB/s");
        assert_eq!(sample(Some(312.0), ""), "312");
        assert_eq!(sample(Some(312.7), ""), "313");
        assert_eq!(sample(Some(-3.0), ""), "0");
        assert_eq!(sample(None, "%"), "N/D");
        assert_eq!(sample(Some(f32::NAN), "%"), "N/D");
        assert_eq!(sample(Some(f32::INFINITY), "W"), "N/D");
        assert_eq!(sample(Some(f32::NAN), "MB/s"), "N/D");
        assert_eq!(sample(None, ""), "N/D");
    }

    #[test]
    fn formato_del_tiempo_encendido() {
        assert_eq!(format_uptime(0.0), "0 min");
        assert_eq!(format_uptime(42.0 * 60.0 + 30.0), "42 min");
        assert_eq!(
            format_uptime(3.0 * 3600.0 + 20.0 * 60.0 + 5.0),
            "3 h 20 min"
        );
        assert_eq!(format_uptime(2.0 * 3600.0), "2 h");
        assert_eq!(
            format_uptime(2.0 * 86_400.0 + 4.0 * 3600.0 + 59.0 * 60.0),
            "2 d 4 h"
        );
        assert_eq!(format_uptime(3.0 * 86_400.0), "3 d");
        // Valores raros se sanean a 0 min.
        assert_eq!(format_uptime(-5.0), "0 min");
        assert_eq!(format_uptime(f32::NAN), "0 min");

        assert_eq!(format_uptime_short(42.0 * 60.0), "42m");
        assert_eq!(format_uptime_short(3.0 * 3600.0 + 20.0 * 60.0), "3h20m");
        assert_eq!(format_uptime_short(2.0 * 3600.0), "2h");
        assert_eq!(
            format_uptime_short(2.0 * 86_400.0 + 4.0 * 3600.0 + 30.0 * 60.0),
            "2d4h"
        );
        assert_eq!(format_uptime_short(3.0 * 86_400.0), "3d");

        // display_value usa el formato largo para Uptime y N/D si falta el dato.
        let sample = MetricSample::new(MetricKind::Uptime, Some(12_000.0), "");
        assert_eq!(display_value(&sample), "3 h 20 min");
        let ausente = MetricSample::new(MetricKind::Uptime, None, "");
        assert_eq!(display_value(&ausente), "N/D");
        let no_finito = MetricSample::new(MetricKind::Uptime, Some(f32::INFINITY), "");
        assert_eq!(display_value(&no_finito), "N/D");
    }
}
