//! Lógica pura del seguimiento de tiempo de uso por aplicación.
//!
//! Semántica del tiempo:
//! - `DayUsage::total_secs` es el tiempo activo real (reloj): cada intervalo activo suma una vez.
//! - `DayUsage::usage` guarda segundos totales por aplicación (primer plano + segundo plano);
//!   si varias apps están activas a la vez (por ejemplo música en segundo plano mientras se usa
//!   otra app), cada una suma el intervalo, así que la suma por app puede superar al tiempo
//!   activo real.
//! - `DayUsage::background` guarda la parte de `usage` que ocurrió en segundo plano (audio o
//!   medios); el primer plano de una app es `usage - background`.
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
    /// Segundos totales por aplicación (clave normalizada: minúsculas y sin `.exe`),
    /// sumando primer plano y segundo plano. Con apps simultáneas puede superar al tiempo
    /// activo real del día.
    pub usage: BTreeMap<String, u64>,
    /// Parte de `usage` que ocurrió en segundo plano (audio o medios). Un archivo antiguo
    /// sin este mapa deja todo `usage` como primer plano.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub background: BTreeMap<String, u64>,
    /// Segundos con el usuario inactivo.
    pub idle_secs: u64,
    /// Tiempo activo real (reloj) en segundos. `None` en archivos antiguos: se aproxima
    /// con la suma de segundos por aplicación.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_secs: Option<u64>,
}

/// Tiempo de una aplicación en un día, separado en primer plano y segundo plano.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUsage {
    /// Clave normalizada de la aplicación.
    pub app: String,
    /// Segundos en primer plano.
    pub front_secs: u64,
    /// Segundos en segundo plano (audio o medios), incluidos en el total de `usage`.
    pub background_secs: u64,
}

impl DayUsage {
    /// Tiempo activo real del día (reloj). En datos antiguos sin `active_secs` es la suma
    /// de segundos por aplicación.
    pub fn total_secs(&self) -> u64 {
        self.active_secs.unwrap_or_else(|| self.usage_total_secs())
    }

    /// Suma de los segundos de todas las aplicaciones, primer plano y segundo plano (puede
    /// superar a [`Self::total_secs`] si hubo apps activas a la vez).
    pub fn usage_total_secs(&self) -> u64 {
        self.usage.values().copied().fold(0u64, u64::saturating_add)
    }

    /// Segundos en segundo plano de una aplicación (0 si no tuvo). Nunca supera su total.
    pub fn background_secs(&self, app: &str) -> u64 {
        let total = self.usage.get(app).copied().unwrap_or(0);
        self.background.get(app).copied().unwrap_or(0).min(total)
    }

    /// Segundos en primer plano de una aplicación: total menos segundo plano.
    pub fn front_secs(&self, app: &str) -> u64 {
        let total = self.usage.get(app).copied().unwrap_or(0);
        total.saturating_sub(self.background_secs(app))
    }

    /// Suma de los segundos en segundo plano de todas las aplicaciones.
    pub fn background_total_secs(&self) -> u64 {
        self.background
            .keys()
            .map(|app| self.background_secs(app))
            .fold(0u64, u64::saturating_add)
    }

    /// Aplicaciones del día con su tiempo separado en primer plano y segundo plano,
    /// ordenadas por primer plano descendente, luego segundo plano descendente y, por
    /// último, por nombre.
    pub fn apps_breakdown(&self) -> Vec<AppUsage> {
        let mut items: Vec<AppUsage> = self
            .usage
            .iter()
            .map(|(app, total)| {
                let background_secs = self.background_secs(app);
                AppUsage {
                    app: app.clone(),
                    front_secs: total.saturating_sub(background_secs),
                    background_secs,
                }
            })
            .collect();
        items.sort_by(|a, b| {
            b.front_secs
                .cmp(&a.front_secs)
                .then_with(|| b.background_secs.cmp(&a.background_secs))
                .then_with(|| a.app.cmp(&b.app))
        });
        items
    }

    /// Aplicaciones ordenadas por segundos totales descendentes (empate por nombre), hasta `n`.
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
    /// Segundos en segundo plano por app; siempre un subconjunto de `usage`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    background: BTreeMap<String, u64>,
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
            background: BTreeMap::new(),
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
            background: self.background.clone(),
            idle_secs: self.idle_secs,
            active_secs: self.active_secs,
        }
    }

    /// Aplica la lista de apps ocultas a un resumen: quita sus entradas de `usage` y
    /// `background` y, si ese día había tiempo de apps ocultas, aproxima el reloj activo al
    /// tiempo visible (`min` entre el reloj guardado y la suma de apps visibles) para que el
    /// total no incluya tiempo de apps ocultas.
    fn filtered_usage(
        &self,
        usage: &BTreeMap<String, u64>,
        background: &BTreeMap<String, u64>,
        idle_secs: u64,
        active_secs: Option<u64>,
    ) -> DayUsage {
        if self.hidden_apps.is_empty() {
            return DayUsage {
                usage: usage.clone(),
                background: background.clone(),
                idle_secs,
                active_secs,
            };
        }
        let mut visible = usage.clone();
        let mut visible_background = background.clone();
        let mut removed = false;
        for hidden in &self.hidden_apps {
            if visible.remove(hidden).is_some() {
                removed = true;
            }
            visible_background.remove(hidden);
        }
        // El segundo plano solo tiene sentido para apps visibles del resumen.
        visible_background.retain(|app, secs| *secs > 0 && visible.contains_key(app));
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
            background: visible_background,
            idle_secs,
            active_secs,
        }
    }

    fn current(&self) -> DayUsage {
        self.filtered_usage(
            &self.usage,
            &self.background,
            self.idle_secs,
            self.active_secs,
        )
    }

    /// Rota el día en curso si cambió: archiva el actual (si tiene datos) y poda el historial.
    /// Si la fecha retrocede (cambio de reloj), descarta el día en curso sin archivarlo.
    pub fn roll_to(&mut self, day: NaiveDate) {
        if day == self.day {
            return;
        }
        let has_data = !self.usage.is_empty()
            || !self.background.is_empty()
            || self.idle_secs > 0
            || self.active_secs.is_some_and(|secs| secs > 0);
        if day > self.day && has_data {
            // Se archiva el día en bruto para no perder las apps que luego se oculten.
            self.history.insert(self.day, self.raw_current());
        }
        self.day = day;
        self.usage.clear();
        self.background.clear();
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
    /// - Activo: suma una vez al tiempo activo real; a cada app visible de `app` (primer
    ///   plano) le suma `delta_secs` a `usage`, y a cada app visible de `background`
    ///   (audio/medios) le suma `delta_secs` a `usage` y también a `background` hasta un
    ///   máximo de `usage` (el primer plano manda si la misma app aparece en ambos).
    /// - Apps ocultas: no suman ni a `usage` ni a `background`; si todas las apps
    ///   identificadas del intervalo están ocultas, el intervalo no suma nada (tampoco al
    ///   reloj activo).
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

        // Primer plano: clave normalizada si no está vacía. Si está oculta, no cuenta ni
        // aquí ni como fondo.
        let front = app
            .map(app_key)
            .filter(|key| !key.is_empty())
            .filter(|key| !self.is_hidden(key));
        // Fondo: claves válidas, sin repetir, distintas del primer plano y no ocultas.
        let mut background_keys: Vec<String> = Vec::new();
        for name in background {
            let key = app_key(name);
            if key.is_empty()
                || Some(&key) == front.as_ref()
                || background_keys.contains(&key)
                || self.is_hidden(&key)
            {
                continue;
            }
            background_keys.push(key);
        }
        // Apps identificadas (aunque estén ocultas) para decidir si el reloj activo suma.
        let any_identified = app.map(|name| !app_key(name).is_empty()).unwrap_or(false)
            || background.iter().any(|name| !app_key(name).is_empty());
        // Todas las apps del intervalo están ocultas: no se cuenta nada.
        if any_identified && front.is_none() && background_keys.is_empty() {
            return;
        }

        // Tiempo activo real: un solo incremento por intervalo aunque haya varias apps.
        let baseline = self
            .active_secs
            .unwrap_or_else(|| self.usage.values().copied().fold(0u64, u64::saturating_add));
        self.active_secs = Some(baseline.saturating_add(delta_secs));
        if let Some(key) = front {
            let entry = self.usage.entry(key).or_insert(0);
            *entry = entry.saturating_add(delta_secs);
        }
        for key in background_keys {
            let usage = self.usage.entry(key.clone()).or_insert(0);
            *usage = usage.saturating_add(delta_secs);
            let total = *usage;
            // La parte de fondo nunca supera el total de la app.
            let background = self.background.entry(key).or_insert(0);
            *background = background.saturating_add(delta_secs).min(total);
        }
    }

    /// Resumen de un día filtrado por las apps ocultas: el actual si coincide o el
    /// archivado en el historial.
    pub fn summary(&self, day: NaiveDate) -> Option<DayUsage> {
        if day == self.day {
            Some(self.current())
        } else {
            self.history.get(&day).map(|usage| {
                self.filtered_usage(
                    &usage.usage,
                    &usage.background,
                    usage.idle_secs,
                    usage.active_secs,
                )
            })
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
#[path = "../tests/unit/tracker_tests.rs"]
mod tests;
