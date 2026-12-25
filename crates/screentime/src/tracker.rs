//! Lógica pura del seguimiento de tiempo de uso por aplicación.

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

/// Umbral de inactividad del usuario por defecto (segundos).
pub const DEFAULT_IDLE_THRESHOLD_SECS: u64 = 60;

/// Días de historial archivado que se conservan como máximo.
pub const HISTORY_DAYS: usize = 60;

/// Resumen de uso de un día.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayUsage {
    /// Segundos por aplicación (clave normalizada: minúsculas y sin `.exe`).
    pub usage: BTreeMap<String, u64>,
    /// Segundos con el usuario inactivo.
    pub idle_secs: u64,
}

impl DayUsage {
    pub fn total_secs(&self) -> u64 {
        self.usage.values().copied().sum()
    }

    /// Aplicaciones ordenadas por segundos descendentes (empate por nombre), hasta `n`.
    pub fn top(&self, n: usize) -> Vec<(String, u64)> {
        let mut items: Vec<(String, u64)> = self
            .usage
            .iter()
            .map(|(name, secs)| (name.clone(), *secs))
            .collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        items.truncate(n);
        items
    }
}

/// Normaliza un nombre de ejecutable a clave de uso: sin ruta, minúsculas y sin `.exe`.
pub fn app_key(name: &str) -> String {
    let trimmed = name.trim();
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    let lowered = base.to_lowercase();
    lowered
        .strip_suffix(".exe")
        .unwrap_or(&lowered)
        .trim()
        .to_string()
}

/// Acumulador de uso por día con historial de los últimos [`HISTORY_DAYS`] días cerrados.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Tracker {
    day: NaiveDate,
    enabled: bool,
    usage: BTreeMap<String, u64>,
    idle_secs: u64,
    history: BTreeMap<NaiveDate, DayUsage>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            day: NaiveDate::from_ymd_opt(1970, 1, 1).expect("fecha valida"),
            enabled: true,
            usage: BTreeMap::new(),
            idle_secs: 0,
            history: BTreeMap::new(),
        }
    }
}

impl Tracker {
    pub fn new(day: NaiveDate, enabled: bool) -> Self {
        Self {
            day,
            enabled,
            ..Self::default()
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Día en curso del tracker.
    pub fn day(&self) -> NaiveDate {
        self.day
    }

    /// Días cerrados archivados.
    pub fn history(&self) -> &BTreeMap<NaiveDate, DayUsage> {
        &self.history
    }

    fn current(&self) -> DayUsage {
        DayUsage {
            usage: self.usage.clone(),
            idle_secs: self.idle_secs,
        }
    }

    /// Rota el día en curso si cambió: archiva el actual (si tiene datos) y poda el historial.
    /// Si la fecha retrocede (cambio de reloj), descarta el día en curso sin archivarlo.
    pub fn roll_to(&mut self, day: NaiveDate) {
        if day == self.day {
            return;
        }
        if day > self.day && (!self.usage.is_empty() || self.idle_secs > 0) {
            self.history.insert(self.day, self.current());
        }
        self.day = day;
        self.usage.clear();
        self.idle_secs = 0;
        while self.history.len() > HISTORY_DAYS {
            let Some(oldest) = self.history.keys().next().copied() else {
                break;
            };
            self.history.remove(&oldest);
        }
    }

    /// Registra `delta_secs` segundos del intervalo terminado en `now`.
    /// - Desactivado: no suma nada (pero mantiene el día al corriente).
    /// - Inactivo (`user_idle_secs > idle_threshold_secs`): suma a `idle_secs`, no a la app.
    /// - Activo: suma a la app normalizada (si `app` es `None` o vacío, no suma).
    pub fn record(
        &mut self,
        now: NaiveDateTime,
        app: Option<&str>,
        delta_secs: u64,
        user_idle_secs: u64,
        idle_threshold_secs: u64,
    ) {
        self.roll_to(now.date());
        if !self.enabled || delta_secs == 0 {
            return;
        }
        if user_idle_secs > idle_threshold_secs {
            self.idle_secs = self.idle_secs.saturating_add(delta_secs);
            return;
        }
        let Some(app) = app else {
            return;
        };
        let key = app_key(app);
        if key.is_empty() {
            return;
        }
        let entry = self.usage.entry(key).or_insert(0);
        *entry = entry.saturating_add(delta_secs);
    }

    /// Resumen de un día: el actual si coincide o el archivado en el historial.
    pub fn summary(&self, day: NaiveDate) -> Option<DayUsage> {
        if day == self.day {
            Some(self.current())
        } else {
            self.history.get(&day).cloned()
        }
    }

    /// Resumen del día de `now` (vacío si no hay datos).
    pub fn today(&self, now: NaiveDateTime) -> DayUsage {
        self.summary(now.date()).unwrap_or_default()
    }

    /// Aplicaciones con más uso de un día, ordenadas de mayor a menor.
    pub fn top(&self, day: NaiveDate, n: usize) -> Vec<(String, u64)> {
        self.summary(day)
            .map(|summary| summary.top(n))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration as ChronoDuration, NaiveDate};

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 1, day).unwrap()
    }

    fn at(day: u32, hour: u32) -> NaiveDateTime {
        date(day).and_hms_opt(hour, 0, 0).unwrap()
    }

    #[test]
    fn normaliza_la_clave_de_aplicacion() {
        assert_eq!(app_key(r"C:\Program Files\Google\Chrome.exe"), "chrome");
        assert_eq!(app_key("Spotify.EXE"), "spotify");
        assert_eq!(app_key("  Code  "), "code");
        assert_eq!(app_key("   "), "");
    }

    #[test]
    fn suma_por_aplicacion_y_separa_inactividad() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.record(
            at(10, 9),
            Some("Chrome.exe"),
            5,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some(r"C:\Apps\Code.EXE"),
            3,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some("chrome"),
            2,
            59,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // Inactivo por encima del umbral: no suma a la app.
        tracker.record(
            at(10, 10),
            Some("chrome"),
            7,
            61,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // Sin aplicación en primer plano: no suma a ninguna app.
        tracker.record(at(10, 10), None, 4, 0, DEFAULT_IDLE_THRESHOLD_SECS);
        // Intervalo cero: no hace nada.
        tracker.record(
            at(10, 10),
            Some("chrome"),
            0,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );

        let today = tracker.today(at(10, 11));
        assert_eq!(today.usage.get("chrome"), Some(&7));
        assert_eq!(today.usage.get("code"), Some(&3));
        assert_eq!(today.usage.len(), 2);
        assert_eq!(today.idle_secs, 7);
        assert_eq!(today.total_secs(), 10);
        assert_eq!(tracker.summary(date(10)), Some(today));
        assert_eq!(tracker.summary(date(9)), None);
    }

    #[test]
    fn desactivado_no_suma_nada() {
        let mut tracker = Tracker::new(date(10), false);
        tracker.record(
            at(10, 9),
            Some("chrome.exe"),
            30,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some("chrome.exe"),
            30,
            120,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        let today = tracker.today(at(10, 10));
        assert!(today.usage.is_empty());
        assert_eq!(today.idle_secs, 0);
        assert_eq!(today.total_secs(), 0);

        tracker.set_enabled(true);
        assert!(tracker.enabled());
        tracker.record(
            at(10, 10),
            Some("chrome.exe"),
            30,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        assert_eq!(tracker.today(at(10, 10)).usage.get("chrome"), Some(&30));
    }

    #[test]
    fn rota_el_dia_y_ordena_el_top() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.record(at(10, 23), Some("chrome"), 100, 0, 60);
        tracker.record(at(10, 23), Some("code"), 250, 0, 60);
        tracker.record(at(10, 23), Some("spotify"), 100, 0, 60);
        tracker.record(at(10, 23), Some("code"), 10, 90, 60);

        // Al día siguiente se archiva el día anterior y el actual empieza limpio.
        tracker.record(at(11, 8), Some("explorer"), 45, 0, 60);
        let day10 = tracker.summary(date(10)).expect("dia archivado");
        assert_eq!(day10.usage.get("code"), Some(&250));
        assert_eq!(day10.idle_secs, 10);
        assert_eq!(tracker.today(at(11, 9)).usage.get("explorer"), Some(&45));
        assert!(!tracker.today(at(11, 9)).usage.contains_key("chrome"));

        assert_eq!(
            tracker.top(date(10), 2),
            vec![("code".to_string(), 250), ("chrome".to_string(), 100)]
        );
        let day10_all = tracker.top(date(10), 10);
        assert_eq!(day10_all.len(), 3);
        assert_eq!(day10_all[1], ("chrome".to_string(), 100));
        assert_eq!(day10_all[2], ("spotify".to_string(), 100));
        assert_eq!(tracker.top(date(11), 5), vec![("explorer".to_string(), 45)]);
        assert!(tracker.top(date(9), 5).is_empty());
    }

    #[test]
    fn historial_conserva_solo_los_ultimos_dias() {
        let mut tracker = Tracker::new(date(1), true);
        for offset in 0..(HISTORY_DAYS as i64 + 5) {
            let day = date(1) + ChronoDuration::days(offset);
            let noon = day.and_hms_opt(12, 0, 0).unwrap();
            tracker.record(noon, Some("app.exe"), 10, 0, 60);
        }
        // El día en curso es el último visitado; los anteriores quedan archivados y podados.
        let last = date(1) + ChronoDuration::days(HISTORY_DAYS as i64 + 4);
        assert_eq!(tracker.day(), last);
        assert_eq!(tracker.history().len(), HISTORY_DAYS);
        let oldest_kept = last - ChronoDuration::days(HISTORY_DAYS as i64);
        assert!(tracker.summary(oldest_kept).is_some());
        assert!(
            tracker
                .summary(oldest_kept - ChronoDuration::days(1))
                .is_none()
        );
        assert_eq!(tracker.top(last, 1), vec![("app".to_string(), 10)]);
    }

    #[test]
    fn dia_archivado_se_puede_consultar_aunque_no_haya_datos_nuevos() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.record(at(10, 12), Some("chrome"), 20, 0, 60);
        // Simula el arranque del día siguiente antes de la primera muestra.
        tracker.roll_to(date(11));
        assert_eq!(
            tracker.summary(date(10)).unwrap().usage.get("chrome"),
            Some(&20)
        );
        assert_eq!(tracker.today(at(11, 0)).total_secs(), 0);
        // Un día sin uso no crea resumen archivado.
        tracker.roll_to(date(12));
        assert!(tracker.summary(date(11)).is_none());
    }
}
