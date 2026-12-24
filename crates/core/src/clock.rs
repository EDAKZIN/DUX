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
mod tests {
    use super::*;

    #[test]
    fn formato_24_horas() {
        assert_eq!(ClockFormat::H24.format(0, 5), "00:05");
        assert_eq!(ClockFormat::H24.format(16, 7), "16:07");
        assert_eq!(ClockFormat::H24.format(23, 59), "23:59");
    }

    #[test]
    fn formato_12_horas() {
        assert_eq!(ClockFormat::H12.format(0, 5), "12:05 AM");
        assert_eq!(ClockFormat::H12.format(11, 59), "11:59 AM");
        assert_eq!(ClockFormat::H12.format(12, 0), "12:00 PM");
        assert_eq!(ClockFormat::H12.format(13, 7), "1:07 PM");
        assert_eq!(ClockFormat::H12.format(23, 59), "11:59 PM");
    }

    #[test]
    fn valores_toml_legibles() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Wrapper {
            clock_format: ClockFormat,
        }

        let parse =
            |text: &str| toml::from_str::<Wrapper>(text).map(|wrapper| wrapper.clock_format);
        assert_eq!(parse("clock_format = \"24h\"").unwrap(), ClockFormat::H24);
        assert_eq!(parse("clock_format = \"12h\"").unwrap(), ClockFormat::H12);
        assert!(parse("clock_format = \"36h\"").is_err());
        let written = toml::to_string(&Wrapper {
            clock_format: ClockFormat::H12,
        })
        .unwrap();
        assert_eq!(written.trim(), "clock_format = \"12h\"");
    }
}
