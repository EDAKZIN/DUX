//! Pestaña Varios: clima, apagado, cronómetro, recordatorios y accesos directos.

pub mod panel;
pub mod shutdown;
pub mod stopwatch;
pub mod store;
pub mod weather;

pub use panel::{
    ExtrasPanel, OPEN_SETTINGS, OPEN_SETTINGS_TARGET, PanelAction, REMINDERS_ADD, REMINDERS_ADJUST,
    REMINDERS_CANCEL, REMINDERS_DISMISS, REMINDERS_PRESET, REMINDERS_TEXT_FIELD,
    SHORTCUT_DELETE_CONFIRM_SECS, SHORTCUT_NOTICE_SECS, SHORTCUTS_ADD, SHORTCUTS_BROWSE,
    SHORTCUTS_CANCEL, SHORTCUTS_DELETE, SHORTCUTS_DELETE_CANCEL, SHORTCUTS_EDIT,
    SHORTCUTS_NAME_FIELD, SHORTCUTS_OPEN, SHORTCUTS_ROW, SHORTCUTS_SAVE, SHORTCUTS_TARGET_FIELD,
    SHUTDOWN_ADJUST, SHUTDOWN_CANCEL, SHUTDOWN_PRESET, SHUTDOWN_START, STOPWATCH_LAP,
    STOPWATCH_LAPS, STOPWATCH_RESET, STOPWATCH_TOGGLE, WEATHER_CITY_AUTO, WEATHER_CITY_CANCEL,
    WEATHER_CITY_EDIT, WEATHER_CITY_FIELD, WEATHER_CITY_SAVE, WEATHER_REFRESH,
};
pub use shutdown::{
    ADJUST_STEP_SECS, ActiveShutdown, DEFAULT_SECS, MAX_SECS, MIN_SECS, PRESETS_MIN,
    SHUTDOWN_COMMENT, ShutdownError, ShutdownRunner, ShutdownTimer, SystemRunner, clamp_duration,
    format_countdown, format_deadline_hms, format_duration_short,
};
pub use stopwatch::{Lap, Stopwatch, format_stopwatch};
pub use store::{ExtrasStore, Reminder, Shortcut, load_store, save_store};
pub use weather::{
    DailyForecast, GeoLocation, REFRESH_INTERVAL, REFRESH_INTERVAL_SECS, WeatherCondition,
    WeatherData, cache_age_minutes, cache_is_fresh, condition_from_code, fetch_forecast,
    fetch_ip_location, geocode_city, load_cache, load_weather, save_cache,
};

/// Traduce una clave nueva con respaldo en español mientras no esté en los locales.
pub(crate) fn tr(key: &str, fallback: &str) -> String {
    let value = dux_core::i18n::t(key);
    if value == key {
        fallback.to_string()
    } else {
        value
    }
}

#[cfg(test)]
#[path = "../tests/unit/lib_tests.rs"]
mod tests;
