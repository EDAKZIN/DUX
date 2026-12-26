//! Monitor de rendimiento: ajustes persistentes, lógica de muestreo y formato de valores.

pub mod history;
pub mod overlay;
pub mod palette;
pub mod panel;
pub mod storage;
pub use history::{HISTORY_LEN, History};
pub use overlay::{
    OVERLAY_HEIGHT, OVERLAY_MAX_WIDTH, OVERLAY_ROW_GAP, OverlayField, draw_overlay,
    draws_pill_background, layout_overlay_rows, overlay_bg_alpha, overlay_fields, overlay_label,
    overlay_size,
};
pub use panel::{
    FPS_ERROR_MAX_CHARS, FpsSource, FpsUiState, HUD_BUTTON, HUD_POPOVER, METRIC_TOGGLE,
    METRICS_BUTTON, MetricAlert, MetricGroup, OVERLAY_ADD, OVERLAY_ANCHOR, OVERLAY_ANCHORS,
    OVERLAY_LABELS_WHITE, OVERLAY_METRIC, OVERLAY_METRICS_BUTTON, OVERLAY_ORDER_CLOSE,
    OVERLAY_ORDER_POPUP, OVERLAY_ORDER_ROW, OVERLAY_REMOVE, OVERLAY_TOGGLE, OVERLAY_TRANSPARENCIES,
    OVERLAY_TRANSPARENCY, PanelAction, PerformancePanel, VIEW_COMPACT, VIEW_EXTENDED,
    fps_error_key, fps_failure_text, metric_alert, metric_group,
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
/// Versión actual del catálogo de métricas visibles. Los JSON anteriores a la migración
/// no guardan `metrics_version` (carga como 0) y al normalizarse reciben las métricas nuevas.
pub const METRICS_VERSION: u32 = 1;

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

/// Deduplica y ordena según el catálogo (rejilla del panel).
fn normalize_visible(kinds: impl IntoIterator<Item = MetricKind>) -> Vec<MetricKind> {
    let wanted: Vec<MetricKind> = kinds.into_iter().collect();
    METRIC_ORDER
        .iter()
        .copied()
        .filter(|kind| wanted.contains(kind))
        .collect()
}

/// Deduplica preservando el orden de primera aparición (métricas de la superposición).
fn normalize_overlay_visible(kinds: impl IntoIterator<Item = MetricKind>) -> Vec<MetricKind> {
    let mut order = Vec::new();
    for kind in kinds {
        if !order.contains(&kind) {
            order.push(kind);
        }
    }
    order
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

fn deserialize_overlay_visible<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<MetricKind>, D::Error> {
    let keys = Vec::<String>::deserialize(deserializer)?;
    Ok(normalize_overlay_visible(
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
    /// Versión del catálogo con la que se guardó `visible`; ausente en JSON antiguos (0).
    #[serde(default)]
    pub metrics_version: u32,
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
    /// Métricas visibles en la superposición en el orden elegido por el usuario; se guardan
    /// como nombres y el HUD las dibuja en este mismo orden.
    #[serde(
        serialize_with = "serialize_visible",
        deserialize_with = "deserialize_overlay_visible"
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
            metrics_version: METRICS_VERSION,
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

    /// Corrige los valores fuera de rango; ordena la rejilla y deduplica la superposición
    /// conservando el orden elegido.
    pub fn normalize(&mut self) {
        self.refresh_ms = self.refresh_ms.clamp(MIN_REFRESH_MS, MAX_REFRESH_MS);
        if self.metrics_version < METRICS_VERSION {
            // Migración de JSON antiguos: suma las métricas nuevas del catálogo a `visible`
            // sin tocar `overlay_visible` (se respeta el orden y la elección del HUD).
            self.visible.extend(METRIC_ORDER.iter().copied());
            self.metrics_version = METRICS_VERSION;
        }
        self.visible = normalize_visible(self.visible.iter().copied());
        self.overlay_visible = normalize_overlay_visible(self.overlay_visible.iter().copied());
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

    /// La captura de FPS solo se hace con la superposición activa y FPS entre sus métricas.
    pub fn wants_fps_capture(&self) -> bool {
        self.overlay && self.is_overlay_visible(MetricKind::Fps)
    }

    /// Añade la métrica al final de la superposición o la quita si ya estaba (el resto
    /// conserva su orden).
    pub fn toggle_overlay_metric(&mut self, kind: MetricKind) {
        if let Some(index) = self.overlay_visible.iter().position(|item| *item == kind) {
            self.overlay_visible.remove(index);
        } else {
            self.overlay_visible.push(kind);
        }
    }

    /// Reemplaza las métricas de la superposición conservando el orden recibido, sin
    /// duplicados.
    pub fn set_overlay_visible(&mut self, kinds: Vec<MetricKind>) {
        self.overlay_visible = normalize_overlay_visible(kinds);
    }

    /// Alias de [`Self::set_overlay_visible`] para dejar claro que fija el orden del HUD.
    pub fn set_overlay_order(&mut self, order: Vec<MetricKind>) {
        self.set_overlay_visible(order);
    }

    /// Mueve una métrica de la superposición `delta` posiciones (negativo hacia arriba,
    /// positivo hacia abajo), acotando en los extremos. Devuelve `true` si cambió de sitio.
    pub fn move_overlay_metric(&mut self, kind: MetricKind, delta: i32) -> bool {
        let Some(index) = self.overlay_visible.iter().position(|item| *item == kind) else {
            return false;
        };
        let last = self.overlay_visible.len().saturating_sub(1) as i64;
        let target = (index as i64 + i64::from(delta)).clamp(0, last) as usize;
        if target == index {
            return false;
        }
        let moved = self.overlay_visible.remove(index);
        self.overlay_visible.insert(target, moved);
        true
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

/// Resumen compacto de los cinco indicadores de Inicio (estilo Administrador de tareas):
/// CPU, memoria, disco (uso y E/S), red (bajada y subida) y GPU.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetricsSummary {
    /// Uso de CPU en %.
    pub cpu: Option<f32>,
    /// Uso de memoria en %.
    pub ram: Option<f32>,
    /// Detalle de memoria (`usada / total`) si el proveedor lo entrega.
    pub ram_detail: Option<String>,
    /// Uso de disco en %.
    pub disk: Option<f32>,
    /// Lectura de disco en MB/s.
    pub disk_read: Option<f32>,
    /// Escritura de disco en MB/s.
    pub disk_write: Option<f32>,
    /// Bajada de red en MB/s.
    pub net_down: Option<f32>,
    /// Subida de red en MB/s.
    pub net_up: Option<f32>,
    /// Uso de GPU en %.
    pub gpu: Option<f32>,
}

impl MetricsSummary {
    /// Extrae el resumen de una lista de muestras. Una métrica ausente o con valor no
    /// finito queda en `None`; si una métrica se repite manda la primera muestra.
    pub fn from_samples(samples: &[MetricSample]) -> Self {
        let value = |kind: MetricKind| -> Option<f32> {
            samples
                .iter()
                .find(|sample| sample.kind == kind)
                .and_then(|sample| sample.value)
                .filter(|value| value.is_finite())
        };
        let ram_detail = samples
            .iter()
            .find(|sample| sample.kind == MetricKind::RamUsage)
            .and_then(|sample| sample.detail.clone());
        Self {
            cpu: value(MetricKind::CpuUsage),
            ram: value(MetricKind::RamUsage),
            ram_detail,
            disk: value(MetricKind::DiskUsage),
            disk_read: value(MetricKind::DiskRead),
            disk_write: value(MetricKind::DiskWrite),
            net_down: value(MetricKind::NetDown),
            net_up: value(MetricKind::NetUp),
            gpu: value(MetricKind::GpuUsage),
        }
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
#[path = "../tests/unit/lib_tests.rs"]
mod tests;
