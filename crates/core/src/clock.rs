//! Formato configurable de la hora que muestra la isla.

use serde::{Deserialize, Serialize};

/// Formato horario de 24 o 12 horas (`[general] clock_format`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockFormat {
    #[default]
    #[serde(rename = "24h")]
    H24,
    #[serde(rename = "12h")]
    H12,
}

impl ClockFormat {
    /// Devuelve la hora como `HH:MM` (24 h) o `H:MM AM/PM` (12 h).
    pub fn format(self, hour: u32, minute: u32) -> String {
        match self {
            ClockFormat::H24 => format!("{hour:02}:{minute:02}"),
            ClockFormat::H12 => {
                let suffix = if hour < 12 { "AM" } else { "PM" };
                let hour = match hour % 12 {
                    0 => 12,
                    value => value,
                };
                format!("{hour}:{minute:02} {suffix}")
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/clock_tests.rs"]
mod tests;
