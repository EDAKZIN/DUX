//! Lógica pura del seguimiento de tiempo de uso por aplicación.
//!
//! Semántica del tiempo:
//! - `DayUsage::total_secs` es el tiempo activo real (reloj): cada intervalo activo suma una vez.
//! - `DayUsage::usage` guarda segundos por aplicación; si varias apps están activas a la vez
//!   (por ejemplo música en segundo plano mientras se usa otra app), cada una suma el intervalo,
//!   así que la suma por app puede superar al tiempo activo real.
//! - `idle_secs` es tiempo con el usuario inactivo y no suma a ninguna app.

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
    /// Con apps simultáneas puede superar al tiempo activo real del día.
    pub usage: BTreeMap<String, u64>,
    /// Segundos con el usuario inactivo.
    pub idle_secs: u64,
    /// Tiempo activo real (reloj) en segundos. `None` en archivos antiguos: se aproxima
    /// con la suma de segundos por aplicación.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_secs: Option<u64>,
}

impl DayUsage {
    /// Tiempo activo real del día (reloj). En datos antiguos sin `active_secs` es la suma
    /// de segundos por aplicación.
    pub fn total_secs(&self) -> u64 {
        self.active_secs.unwrap_or_else(|| self.usage_total_secs())
    }

    /// Suma de los segundos de todas las aplicaciones (puede superar a [`Self::total_secs`]
    /// si hubo apps activas a la vez).
    pub fn usage_total_secs(&self) -> u64 {
        self.usage.values().copied().fold(0u64, u64::saturating_add)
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

/// Normaliza una lista de apps a claves de uso: minúsculas, sin ruta ni `.exe`, sin
/// vacías, ordenada alfabéticamente y sin duplicados.
pub fn normalize_hidden_apps<I>(apps: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    let mut keys: Vec<String> = apps
        .into_iter()
        .map(|app| app_key(&app))
        .filter(|key| !key.is_empty())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Acumulador de uso por día con historial de los últimos [`HISTORY_DAYS`] días cerrados.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Tracker {
    day: NaiveDate,
    enabled: bool,
    usage: BTreeMap<String, u64>,
    idle_secs: u64,
    /// `None` en archivos antiguos (compatibilidad); en un tracker nuevo es `Some(0)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    active_secs: Option<u64>,
    history: BTreeMap<NaiveDate, DayUsage>,
    /// Apps ocultas normalizadas: no suman tiempo ni aparecen en los resúmenes.
    /// `#[serde(default)]` del contenedor deja la lista vacía en archivos antiguos.
    hidden_apps: Vec<String>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            day: NaiveDate::from_ymd_opt(1970, 1, 1).expect("fecha valida"),
            enabled: true,
            usage: BTreeMap::new(),
            idle_secs: 0,
            active_secs: None,
            history: BTreeMap::new(),
            hidden_apps: Vec::new(),
        }
    }
}

impl Tracker {
    pub fn new(day: NaiveDate, enabled: bool) -> Self {
        Self {
            day,
            enabled,
            active_secs: Some(0),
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

    /// Días cerrados archivados con sus datos en bruto (incluyen apps que luego se
    /// ocultaron). Para leer un día filtrado por apps ocultas usar [`Self::summary`].
    pub fn history(&self) -> &BTreeMap<NaiveDate, DayUsage> {
        &self.history
    }

    /// Apps ocultas normalizadas: no suman tiempo ni aparecen en los resúmenes.
    pub fn hidden_apps(&self) -> &[String] {
        &self.hidden_apps
    }

    /// Reemplaza la lista de apps ocultas (se normaliza, ordena y deduplica). Los datos
    /// históricos de esas apps no se destruyen: si se vuelven a mostrar, reaparecen.
    pub fn set_hidden_apps(&mut self, apps: &[String]) {
        self.hidden_apps = normalize_hidden_apps(apps.iter().cloned());
    }

    fn is_hidden(&self, key: &str) -> bool {
        self.hidden_apps.iter().any(|hidden| hidden == key)
    }

    /// Datos completos del día en curso, sin filtrar apps ocultas (para archivar).
    fn raw_current(&self) -> DayUsage {
        DayUsage {
            usage: self.usage.clone(),
            idle_secs: self.idle_secs,
            active_secs: self.active_secs,
        }
    }

    /// Aplica la lista de apps ocultas a un resumen: quita sus entradas de `usage` y, si
    /// ese día había tiempo de apps ocultas, aproxima el reloj activo al tiempo visible
    /// (`min` entre el reloj guardado y la suma de apps visibles) para que el total no
    /// incluya tiempo de apps ocultas.
    fn filtered_usage(
        &self,
        usage: &BTreeMap<String, u64>,
        idle_secs: u64,
        active_secs: Option<u64>,
    ) -> DayUsage {
        if self.hidden_apps.is_empty() {
            return DayUsage {
                usage: usage.clone(),
                idle_secs,
                active_secs,
            };
        }
        let mut visible = usage.clone();
        let mut removed = false;
        for hidden in &self.hidden_apps {
            if visible.remove(hidden).is_some() {
                removed = true;
            }
        }
        let active_secs = active_secs.map(|stored| {
            if removed {
                let visible_sum = visible.values().copied().fold(0u64, u64::saturating_add);
                stored.min(visible_sum)
            } else {
                stored
            }
        });
        DayUsage {
            usage: visible,
            idle_secs,
            active_secs,
        }
    }

    fn current(&self) -> DayUsage {
        self.filtered_usage(&self.usage, self.idle_secs, self.active_secs)
    }

    /// Rota el día en curso si cambió: archiva el actual (si tiene datos) y poda el historial.
    /// Si la fecha retrocede (cambio de reloj), descarta el día en curso sin archivarlo.
    pub fn roll_to(&mut self, day: NaiveDate) {
        if day == self.day {
            return;
        }
        let has_data = !self.usage.is_empty()
            || self.idle_secs > 0
            || self.active_secs.is_some_and(|secs| secs > 0);
        if day > self.day && has_data {
            // Se archiva el día en bruto para no perder las apps que luego se oculten.
            self.history.insert(self.day, self.raw_current());
        }
        self.day = day;
        self.usage.clear();
        self.idle_secs = 0;
        self.active_secs = Some(0);
        while self.history.len() > HISTORY_DAYS {
            let Some(oldest) = self.history.keys().next().copied() else {
                break;
            };
            self.history.remove(&oldest);
        }
    }

    /// Registra `delta_secs` segundos del intervalo terminado en `now`.
    /// - Desactivado: no suma nada (pero mantiene el día al corriente).
    /// - Inactivo (`user_idle_secs > idle_threshold_secs`): suma a `idle_secs` y no a las apps.
    /// - Activo: suma una vez al tiempo activo real y `delta_secs` a cada app visible de
    ///   `app` (primer plano) y `background` (audio/medios en segundo plano).
    /// - Apps ocultas: no suman a `usage`; si todas las apps identificadas del intervalo
    ///   están ocultas, el intervalo no suma nada (tampoco al reloj activo).
    pub fn record(
        &mut self,
        now: NaiveDateTime,
        app: Option<&str>,
        background: &[String],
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

        // Apps activas: primer plano y fondo. Se normaliza la clave, se quitan duplicados
        // y las apps ocultas.
        let mut any_identified = false;
        let mut keys: Vec<String> = Vec::new();
        let names = app
            .iter()
            .copied()
            .chain(background.iter().map(String::as_str));
        for name in names {
            let key = app_key(name);
            if key.is_empty() {
                continue;
            }
            any_identified = true;
            if self.is_hidden(&key) || keys.contains(&key) {
                continue;
            }
            keys.push(key);
        }
        // Todas las apps del intervalo están ocultas: no se cuenta nada.
        if any_identified && keys.is_empty() {
            return;
        }

        // Tiempo activo real: un solo incremento por intervalo aunque haya varias apps.
        let baseline = self
            .active_secs
            .unwrap_or_else(|| self.usage.values().copied().fold(0u64, u64::saturating_add));
        self.active_secs = Some(baseline.saturating_add(delta_secs));
        for key in keys {
            let entry = self.usage.entry(key).or_insert(0);
            *entry = entry.saturating_add(delta_secs);
        }
    }

    /// Resumen de un día filtrado por las apps ocultas: el actual si coincide o el
    /// archivado en el historial.
    pub fn summary(&self, day: NaiveDate) -> Option<DayUsage> {
        if day == self.day {
            Some(self.current())
        } else {
            self.history
                .get(&day)
                .map(|usage| self.filtered_usage(&usage.usage, usage.idle_secs, usage.active_secs))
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

    /// Tiempo total acumulado por app en el día en curso y el historial retenido, de
    /// mayor a menor uso (empate por nombre). Incluye apps ocultas para que Ajustes
    /// pueda listarlas y volver a mostrarlas.
    pub fn app_totals(&self) -> Vec<(String, u64)> {
        let mut totals: BTreeMap<String, u64> = self.usage.clone();
        for day in self.history.values() {
            for (app, secs) in &day.usage {
                let entry = totals.entry(app.clone()).or_insert(0);
                *entry = entry.saturating_add(*secs);
            }
        }
        let mut items: Vec<(String, u64)> = totals
            .into_iter()
            .filter(|(app, secs)| !app.is_empty() && *secs > 0)
            .collect();
        items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        items
    }

    /// Claves de apps con tiempo registrado (incluidas las ocultas), ordenadas por uso
    /// total descendente. Útil para el gestor de apps ocultas de Ajustes.
    pub fn known_apps(&self) -> Vec<String> {
        self.app_totals().into_iter().map(|(app, _)| app).collect()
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
            &[],
            5,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some(r"C:\Apps\Code.EXE"),
            &[],
            3,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some("chrome"),
            &[],
            2,
            59,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // Inactivo por encima del umbral: no suma a la app.
        tracker.record(
            at(10, 10),
            Some("chrome"),
            &[],
            7,
            61,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // Sin aplicación en primer plano: no suma a ninguna app, pero sí al tiempo activo.
        tracker.record(at(10, 10), None, &[], 4, 0, DEFAULT_IDLE_THRESHOLD_SECS);
        // Intervalo cero: no hace nada.
        tracker.record(
            at(10, 10),
            Some("chrome"),
            &[],
            0,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );

        let today = tracker.today(at(10, 11));
        assert_eq!(today.usage.get("chrome"), Some(&7));
        assert_eq!(today.usage.get("code"), Some(&3));
        assert_eq!(today.usage.len(), 2);
        assert_eq!(today.idle_secs, 7);
        assert_eq!(today.active_secs, Some(14));
        assert_eq!(today.total_secs(), 14);
        assert_eq!(today.usage_total_secs(), 10);
        assert_eq!(tracker.summary(date(10)), Some(today));
        assert_eq!(tracker.summary(date(9)), None);
    }

    #[test]
    fn app_de_fondo_suma_sin_duplicar_el_primer_plano() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.record(
            at(10, 9),
            Some("chrome"),
            &["Spotify.exe".to_string(), "chrome.exe".to_string()],
            10,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        // El fondo repetido con otras mayúsculas o extensión cuenta una sola vez.
        tracker.record(
            at(10, 9),
            Some("Code"),
            &[
                "SPOTIFY".to_string(),
                "spotify.exe".to_string(),
                "discord.exe".to_string(),
            ],
            5,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        let today = tracker.today(at(10, 10));
        assert_eq!(today.usage.get("chrome"), Some(&10));
        assert_eq!(today.usage.get("code"), Some(&5));
        assert_eq!(today.usage.get("spotify"), Some(&15));
        assert_eq!(today.usage.get("discord"), Some(&5));
        // El reloj activo solo suma una vez por intervalo: 10 + 5.
        assert_eq!(today.active_secs, Some(15));
        assert_eq!(today.total_secs(), 15);
        // La suma por app incluye el solapamiento: (10+10) + (5+5+5) = 35.
        assert_eq!(today.usage_total_secs(), 35);
        assert_eq!(today.idle_secs, 0);
    }

    #[test]
    fn inactivo_no_suma_apps_de_fondo() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.record(
            at(10, 9),
            Some("chrome"),
            &[],
            20,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some("chrome"),
            &["Spotify.exe".to_string()],
            30,
            120,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        let today = tracker.today(at(10, 10));
        assert_eq!(today.usage.get("chrome"), Some(&20));
        assert!(!today.usage.contains_key("spotify"));
        assert_eq!(today.idle_secs, 30);
        assert_eq!(today.total_secs(), 20);
        assert_eq!(today.usage_total_secs(), 20);
    }

    #[test]
    fn desactivado_no_suma_nada() {
        let mut tracker = Tracker::new(date(10), false);
        tracker.record(
            at(10, 9),
            Some("chrome.exe"),
            &["spotify.exe".to_string()],
            30,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        tracker.record(
            at(10, 9),
            Some("chrome.exe"),
            &[],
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
            &[],
            30,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        assert_eq!(tracker.today(at(10, 10)).usage.get("chrome"), Some(&30));
    }

    #[test]
    fn rota_el_dia_y_ordena_el_top() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.record(at(10, 23), Some("chrome"), &[], 100, 0, 60);
        tracker.record(at(10, 23), Some("code"), &[], 250, 0, 60);
        tracker.record(at(10, 23), Some("spotify"), &[], 100, 0, 60);
        tracker.record(at(10, 23), Some("code"), &[], 10, 90, 60);

        // Al día siguiente se archiva el día anterior y el actual empieza limpio.
        tracker.record(at(11, 8), Some("explorer"), &[], 45, 0, 60);
        let day10 = tracker.summary(date(10)).expect("dia archivado");
        assert_eq!(day10.usage.get("code"), Some(&250));
        assert_eq!(day10.idle_secs, 10);
        assert_eq!(day10.total_secs(), 450);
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
            tracker.record(noon, Some("app.exe"), &[], 10, 0, 60);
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
        tracker.record(at(10, 12), Some("chrome"), &[], 20, 0, 60);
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

    #[test]
    fn json_antiguo_carga_y_se_migra_al_registrar() {
        // Formato anterior sin `active_secs` (ni en el día en curso ni en el historial).
        let legacy = r#"{
            "day": "2026-01-10",
            "enabled": true,
            "usage": { "chrome": 120, "code": 30 },
            "idle_secs": 15,
            "history": {
                "2026-01-09": { "usage": { "spotify": 60 }, "idle_secs": 5 }
            }
        }"#;
        let mut tracker: Tracker = serde_json::from_str(legacy).expect("json antiguo valido");
        // Sin `hidden_apps` en el archivo antiguo la lista queda vacía.
        assert!(tracker.hidden_apps().is_empty());
        let today = tracker.today(at(10, 12));
        assert_eq!(today.active_secs, None);
        // Sin `active_secs` el total activo se aproxima con la suma por app.
        assert_eq!(today.total_secs(), 150);
        assert_eq!(today.idle_secs, 15);
        assert_eq!(today.usage.get("chrome"), Some(&120));
        let archived = tracker.summary(date(9)).expect("historial antiguo");
        assert_eq!(archived.active_secs, None);
        assert_eq!(archived.total_secs(), 60);

        // Al primer intervalo activo se toma la suma existente como base del reloj.
        tracker.record(
            at(10, 12),
            Some("chrome"),
            &["spotify.exe".to_string()],
            10,
            0,
            DEFAULT_IDLE_THRESHOLD_SECS,
        );
        let migrated = tracker.today(at(10, 12));
        assert_eq!(migrated.active_secs, Some(160));
        assert_eq!(migrated.total_secs(), 160);
        assert_eq!(migrated.usage.get("chrome"), Some(&130));
        assert_eq!(migrated.usage.get("spotify"), Some(&10));
        assert_eq!(migrated.usage_total_secs(), 170);

        // El JSON nuevo conserva `active_secs` y el antiguo sigue cargando tras serializar.
        let json = serde_json::to_string(&tracker).expect("serializar tracker");
        let reloaded: Tracker = serde_json::from_str(&json).expect("recargar tracker");
        assert_eq!(reloaded.today(at(10, 12)).active_secs, Some(160));
        assert_eq!(reloaded.summary(date(9)).unwrap().total_secs(), 60);
    }

    #[test]
    fn normalizacion_de_apps_ocultas() {
        let mut tracker = Tracker::new(date(10), true);
        tracker.set_hidden_apps(&[
            " Spotify.EXE ".to_string(),
            "spotify".to_string(),
            r"C:\Program Files\Google\Chrome.exe".to_string(),
            String::new(),
            "   ".to_string(),
            "Discord".to_string(),
        ]);
        assert_eq!(
            tracker.hidden_apps(),
            &[
                "chrome".to_string(),
                "discord".to_string(),
                "spotify".to_string()
            ]
        );
        assert_eq!(
            normalize_hidden_apps(vec![
                "B.EXE".to_string(),
                "a".to_string(),
                r"C:\x\A.exe".to_string(),
                "  ".to_string(),
            ]),
            vec!["a".to_string(), "b".to_string()]
        );
        // La lista de ocultas sobrevive a la serialización del tracker.
        let json = serde_json::to_string(&tracker).expect("serializar tracker");
        let reloaded: Tracker = serde_json::from_str(&json).expect("recargar tracker");
        assert_eq!(reloaded.hidden_apps(), tracker.hidden_apps());
    }

    #[test]
    fn ocultar_apps_deja_de_sumar_y_filtrar_resumenes() {
        let mut tracker = Tracker::new(date(10), true);
        let bg = vec!["Spotify.exe".to_string()];
        tracker.record(at(10, 9), Some("chrome"), &bg, 10, 0, 60);
        let initial = tracker.today(at(10, 10));
        assert_eq!(initial.usage.get("chrome"), Some(&10));
        assert_eq!(initial.usage.get("spotify"), Some(&10));
        assert_eq!(initial.total_secs(), 10);

        // Ocultar Spotify: desaparece del resumen y su tiempo deja de contar en el total.
        tracker.set_hidden_apps(&["Spotify.exe".to_string()]);
        let filtered = tracker.today(at(10, 10));
        assert_eq!(filtered.usage.get("chrome"), Some(&10));
        assert!(!filtered.usage.contains_key("spotify"));
        assert_eq!(filtered.top(10), vec![("chrome".to_string(), 10)]);
        assert_eq!(filtered.total_secs(), 10);
        assert_eq!(tracker.top(date(10), 10), vec![("chrome".to_string(), 10)]);

        // Con Spotify oculto como fondo, Chrome sigue sumando y Spotify no.
        tracker.record(at(10, 9), Some("chrome"), &bg, 5, 0, 60);
        let after = tracker.today(at(10, 10));
        assert_eq!(after.usage.get("chrome"), Some(&15));
        assert!(!after.usage.contains_key("spotify"));
        assert_eq!(after.total_secs(), 15);

        // Ocultar también Chrome: todas las apps del intervalo están ocultas y no suma
        // nada, ni siquiera al reloj activo.
        tracker.set_hidden_apps(&["spotify".to_string(), "chrome".to_string()]);
        let empty = tracker.today(at(10, 10));
        assert!(empty.usage.is_empty());
        assert_eq!(empty.total_secs(), 0);
        assert!(tracker.top(date(10), 10).is_empty());
        tracker.record(at(10, 9), Some("Chrome.exe"), &bg, 7, 0, 60);
        let still_empty = tracker.today(at(10, 10));
        assert!(still_empty.usage.is_empty());
        assert_eq!(still_empty.total_secs(), 0);

        // Primer plano oculto (Chrome) con fondo visible (Spotify): el fondo sí suma y
        // reaparece su tiempo anterior al volver a mostrarlo.
        tracker.set_hidden_apps(&["chrome".to_string()]);
        tracker.record(at(10, 9), Some("chrome"), &bg, 6, 0, 60);
        let mixed = tracker.today(at(10, 10));
        assert!(!mixed.usage.contains_key("chrome"));
        assert_eq!(mixed.usage.get("spotify"), Some(&16));
        assert_eq!(mixed.total_secs(), 16);

        // Volver a mostrar todo: reaparecen los datos guardados y se vuelve a sumar.
        tracker.set_hidden_apps(&[]);
        tracker.record(at(10, 9), Some("chrome"), &bg, 4, 0, 60);
        let restored = tracker.today(at(10, 10));
        assert_eq!(restored.usage.get("chrome"), Some(&19));
        assert_eq!(restored.usage.get("spotify"), Some(&20));
        assert_eq!(restored.total_secs(), 25);
        assert_eq!(restored.usage_total_secs(), 39);
    }

    #[test]
    fn apps_conocidas_y_totales_incluyen_ocultas_y_historial() {
        let mut tracker = Tracker::new(date(9), true);
        tracker.record(at(9, 10), Some("chrome"), &[], 30, 0, 60);
        tracker.record(at(9, 10), Some("code"), &["spotify".to_string()], 20, 0, 60);
        // Al cambiar de día se archiva el día 9 con sus datos en bruto.
        tracker.record(at(10, 10), Some("spotify"), &[], 100, 0, 60);
        tracker.record(at(10, 10), Some("discord"), &[], 10, 0, 60);
        let expected = vec![
            ("spotify".to_string(), 120),
            ("chrome".to_string(), 30),
            ("code".to_string(), 20),
            ("discord".to_string(), 10),
        ];
        assert_eq!(tracker.app_totals(), expected);
        assert_eq!(
            tracker.known_apps(),
            vec![
                "spotify".to_string(),
                "chrome".to_string(),
                "code".to_string(),
                "discord".to_string()
            ]
        );

        // Ocultar apps no las quita de known_apps/app_totals: Ajustes debe poder volver
        // a mostrarlas; sí desaparecen de los resúmenes y totales de cada día.
        tracker.set_hidden_apps(&["chrome.exe".to_string(), "SPOTIFY".to_string()]);
        assert_eq!(tracker.app_totals(), expected);
        assert_eq!(tracker.known_apps().len(), 4);
        assert_eq!(tracker.top(date(10), 10), vec![("discord".to_string(), 10)]);
        let day10 = tracker.summary(date(10)).expect("dia actual");
        assert_eq!(day10.total_secs(), 10);
        let day9 = tracker.summary(date(9)).expect("dia archivado");
        assert_eq!(day9.top(10), vec![("code".to_string(), 20)]);
        assert_eq!(day9.total_secs(), 20);
    }
}
