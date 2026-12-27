//! Conversores de unidades, temperatura y números romanos.

use std::sync::OnceLock;

use dux_contracts::tool::{
    Choice, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
};

use dux_core::i18n::t;

use super::{CATEGORIES, conversion_view, format_number, hero_view};

pub(super) fn tools() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(UnitConvert),
        Box::new(Temperature),
        Box::new(Weight),
        Box::new(Length),
        Box::new(Speed),
        Box::new(Storage),
        Box::new(Frequency),
        Box::new(Energy),
        Box::new(Roman),
    ]
}

#[derive(Clone, Copy)]
struct Unit {
    value: &'static str,
    symbol: &'static str,
    factor: f64,
}

/// Declara a la vez la tabla de factores y las opciones `Choice` de un conversor lineal.
macro_rules! linear_units {
    ($units:ident, $choices:ident, $id:literal, $($value:literal => $symbol:literal @ $factor:expr),+ $(,)?) => {
        const $units: &[Unit] = &[$(Unit { value: $value, symbol: $symbol, factor: $factor }),+];
        const $choices: &[Choice] = &[$(Choice {
            value: $value,
            label_key: concat!("tools.calc.", $id, ".opt.", $value),
        }),+];
    };
}

linear_units!(WEIGHT_UNITS, WEIGHT_CHOICES, "weight",
    "mg" => "mg" @ 0.000_001,
    "g" => "g" @ 0.001,
    "kg" => "kg" @ 1.0,
    "t" => "t" @ 1_000.0,
    "oz" => "oz" @ 0.028_349_523_125,
    "lb" => "lb" @ 0.453_592_37,
);

linear_units!(LENGTH_UNITS, LENGTH_CHOICES, "length",
    "mm" => "mm" @ 0.001,
    "cm" => "cm" @ 0.01,
    "m" => "m" @ 1.0,
    "km" => "km" @ 1_000.0,
    "in" => "in" @ 0.0254,
    "ft" => "ft" @ 0.3048,
    "yd" => "yd" @ 0.9144,
    "mi" => "mi" @ 1_609.344,
);

linear_units!(SPEED_UNITS, SPEED_CHOICES, "speed",
    "mps" => "m/s" @ 1.0,
    "kmh" => "km/h" @ 0.277_777_777_777_777_8,
    "mph" => "mph" @ 0.447_04,
    "kn" => "kn" @ 0.514_444_444_444_444_5,
);

linear_units!(FREQUENCY_UNITS, FREQUENCY_CHOICES, "frequency",
    "hz" => "Hz" @ 1.0,
    "khz" => "kHz" @ 1_000.0,
    "mhz" => "MHz" @ 1_000_000.0,
    "ghz" => "GHz" @ 1_000_000_000.0,
);

linear_units!(ENERGY_UNITS, ENERGY_CHOICES, "energy",
    "j" => "J" @ 1.0,
    "kj" => "kJ" @ 1_000.0,
    "cal" => "cal" @ 4.184,
    "kcal" => "kcal" @ 4_184.0,
    "wh" => "Wh" @ 3_600.0,
    "kwh" => "kWh" @ 3_600_000.0,
);

fn value_input(input: &ToolInput) -> Result<f64, ToolError> {
    if input.text("value").trim().is_empty() {
        return Err(ToolError::invalid("indica el valor a convertir"));
    }
    input.number("value")
}

fn find_unit<'a>(table: &'a [Unit], code: &str, role: &str) -> Result<&'a Unit, ToolError> {
    table
        .iter()
        .find(|unit| unit.value == code)
        .ok_or_else(|| ToolError::invalid(format!("unidad de {role} no válida: {code}")))
}

fn convert_linear(
    input: &ToolInput,
    table: &[Unit],
    default_from: &str,
    default_to: &str,
    value_label_key: &str,
) -> Result<ToolOutput, ToolError> {
    let value = value_input(input)?;
    let from = find_unit(
        table,
        input.choice("from").unwrap_or(default_from),
        "origen",
    )?;
    let to = find_unit(table, input.choice("to").unwrap_or(default_to), "destino")?;
    let result = value * from.factor / to.factor;
    let result_number = format_number(result);
    let result_text = format!("{result_number} {}", to.symbol);
    let view = conversion_view(
        value_label_key,
        format!("{} {}", format_number(value), from.symbol),
        result_number,
        to.symbol,
        None,
    );
    Ok(ToolOutput::text(&result_text).with_view(view))
}

/// Genera un conversor lineal con los campos `value`, `from` y `to`.
macro_rules! linear_converter {
    ($struct_name:ident, $id:literal, $table:ident, $choices:ident, $default_from:literal, $default_to:literal) => {
        struct $struct_name;

        impl Tool for $struct_name {
            fn descriptor(&self) -> ToolDescriptor {
                static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
                ToolDescriptor {
                    id: concat!("calc.", $id),
                    name_key: concat!("tools.calc.", $id, ".title"),
                    description_key: concat!("tools.calc.", $id, ".description"),
                    categories: CATEGORIES,
                    fields: FIELDS.get_or_init(|| {
                        vec![
                            ToolField::new(
                                "value",
                                FieldKind::Number,
                                concat!("tools.calc.", $id, ".field.value"),
                            )
                            .required(),
                            ToolField::new(
                                "from",
                                FieldKind::Choice($choices),
                                concat!("tools.calc.", $id, ".field.from"),
                            )
                            .default_value($default_from)
                            .required(),
                            ToolField::new(
                                "to",
                                FieldKind::Choice($choices),
                                concat!("tools.calc.", $id, ".field.to"),
                            )
                            .default_value($default_to)
                            .required(),
                        ]
                    }),
                    custom_view: false,
                    run_mode: RunMode::Live,
                }
            }

            fn run(
                &self,
                input: &ToolInput,
                _ctx: &dyn ToolRunContext,
            ) -> Result<ToolOutput, ToolError> {
                convert_linear(
                    input,
                    $table,
                    $default_from,
                    $default_to,
                    concat!("tools.calc.", $id, ".field.value"),
                )
            }
        }
    };
}

linear_converter!(Weight, "weight", WEIGHT_UNITS, WEIGHT_CHOICES, "kg", "lb");
linear_converter!(Length, "length", LENGTH_UNITS, LENGTH_CHOICES, "km", "mi");
linear_converter!(Speed, "speed", SPEED_UNITS, SPEED_CHOICES, "kmh", "mph");
linear_converter!(
    Frequency,
    "frequency",
    FREQUENCY_UNITS,
    FREQUENCY_CHOICES,
    "mhz",
    "ghz"
);
linear_converter!(Energy, "energy", ENERGY_UNITS, ENERGY_CHOICES, "kcal", "kj");

// ---------------------------------------------------------------------------
// Almacenamiento (base 1024 o 1000)
// ---------------------------------------------------------------------------

const STORAGE_UNITS: &[(&str, u32)] = &[("b", 0), ("kb", 1), ("mb", 2), ("gb", 3), ("tb", 4)];

const STORAGE_CHOICES: &[Choice] = &[
    Choice {
        value: "b",
        label_key: "tools.calc.storage.opt.b",
    },
    Choice {
        value: "kb",
        label_key: "tools.calc.storage.opt.kb",
    },
    Choice {
        value: "mb",
        label_key: "tools.calc.storage.opt.mb",
    },
    Choice {
        value: "gb",
        label_key: "tools.calc.storage.opt.gb",
    },
    Choice {
        value: "tb",
        label_key: "tools.calc.storage.opt.tb",
    },
];

const BASE_CHOICES: &[Choice] = &[
    Choice {
        value: "1024",
        label_key: "tools.calc.storage.opt.1024",
    },
    Choice {
        value: "1000",
        label_key: "tools.calc.storage.opt.1000",
    },
];

fn storage_symbol(code: &str) -> &'static str {
    match code {
        "b" => "B",
        "kb" => "KB",
        "mb" => "MB",
        "gb" => "GB",
        "tb" => "TB",
        _ => "",
    }
}

struct Storage;

impl Tool for Storage {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.storage",
            name_key: "tools.calc.storage.title",
            description_key: "tools.calc.storage.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("value", FieldKind::Number, "tools.calc.storage.field.value")
                        .required(),
                    ToolField::new(
                        "from",
                        FieldKind::Choice(STORAGE_CHOICES),
                        "tools.calc.storage.field.from",
                    )
                    .default_value("mb")
                    .required(),
                    ToolField::new(
                        "to",
                        FieldKind::Choice(STORAGE_CHOICES),
                        "tools.calc.storage.field.to",
                    )
                    .default_value("gb")
                    .required(),
                    ToolField::new(
                        "base",
                        FieldKind::Choice(BASE_CHOICES),
                        "tools.calc.storage.field.base",
                    )
                    .default_value("1024")
                    .hint("tools.calc.storage.field.base.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let value = value_input(input)?;
        let base_code = input.choice("base").unwrap_or("1024");
        let (base, base_option_key): (f64, &str) = match base_code {
            "1024" => (1024.0, "tools.calc.storage.opt.1024"),
            "1000" => (1000.0, "tools.calc.storage.opt.1000"),
            other => return Err(ToolError::invalid(format!("base no válida: {other}"))),
        };
        let from_code = input.choice("from").unwrap_or("mb");
        let to_code = input.choice("to").unwrap_or("gb");
        let exponent = |code: &str| -> Result<u32, ToolError> {
            STORAGE_UNITS
                .iter()
                .find(|(name, _)| *name == code)
                .map(|(_, power)| *power)
                .ok_or_else(|| ToolError::invalid(format!("unidad no válida: {code}")))
        };
        let from_power = exponent(from_code)?;
        let to_power = exponent(to_code)?;
        let result = value * base.powi(from_power as i32) / base.powi(to_power as i32);
        let result_number = format_number(result);
        let result_text = format!("{result_number} {}", storage_symbol(to_code));
        // La base forma parte del resultado: se muestra junto al valor de entrada.
        let base_label = format!(
            "{}: {}",
            t("tools.calc.storage.field.base"),
            t(base_option_key)
        );
        let view = conversion_view(
            "tools.calc.storage.field.value",
            format!("{} {}", format_number(value), storage_symbol(from_code)),
            result_number,
            storage_symbol(to_code),
            Some(&base_label),
        );
        Ok(ToolOutput::text(&result_text).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Temperatura
// ---------------------------------------------------------------------------

const TEMPERATURE_CHOICES: &[Choice] = &[
    Choice {
        value: "c",
        label_key: "tools.calc.temperature.opt.c",
    },
    Choice {
        value: "f",
        label_key: "tools.calc.temperature.opt.f",
    },
    Choice {
        value: "k",
        label_key: "tools.calc.temperature.opt.k",
    },
];

struct Temperature;

impl Tool for Temperature {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.temperature",
            name_key: "tools.calc.temperature.title",
            description_key: "tools.calc.temperature.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "value",
                        FieldKind::Number,
                        "tools.calc.temperature.field.value",
                    )
                    .required(),
                    ToolField::new(
                        "from",
                        FieldKind::Choice(TEMPERATURE_CHOICES),
                        "tools.calc.temperature.field.from",
                    )
                    .default_value("c")
                    .required(),
                    ToolField::new(
                        "to",
                        FieldKind::Choice(TEMPERATURE_CHOICES),
                        "tools.calc.temperature.field.to",
                    )
                    .default_value("f")
                    .required(),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let value = value_input(input)?;
        let from = input.choice("from").unwrap_or("c");
        let to = input.choice("to").unwrap_or("f");
        let (celsius, from_symbol) = match from {
            "c" => (value, "°C"),
            "f" => ((value - 32.0) * 5.0 / 9.0, "°F"),
            "k" => (value - 273.15, "K"),
            other => {
                return Err(ToolError::invalid(format!(
                    "unidad de origen no válida: {other}"
                )));
            }
        };
        let (result, symbol) = match to {
            "c" => (celsius, "°C"),
            "f" => (celsius * 9.0 / 5.0 + 32.0, "°F"),
            "k" => (celsius + 273.15, "K"),
            other => {
                return Err(ToolError::invalid(format!(
                    "unidad de destino no válida: {other}"
                )));
            }
        };
        let result_number = format_number(result);
        let result_text = format!("{result_number} {symbol}");
        let view = conversion_view(
            "tools.calc.temperature.field.value",
            format!("{} {}", format_number(value), from_symbol),
            result_number,
            symbol,
            None,
        );
        Ok(ToolOutput::text(&result_text).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Conversor general (longitud, peso, velocidad y almacenamiento en base 1024)
// ---------------------------------------------------------------------------

const GENERAL_CHOICES: &[Choice] = &[
    Choice {
        value: "length",
        label_key: "tools.calc.unit_convert.opt.length",
    },
    Choice {
        value: "weight",
        label_key: "tools.calc.unit_convert.opt.weight",
    },
    Choice {
        value: "speed",
        label_key: "tools.calc.unit_convert.opt.speed",
    },
    Choice {
        value: "storage",
        label_key: "tools.calc.unit_convert.opt.storage",
    },
];

const GENERAL_UNIT_CHOICES: &[Choice] = &[
    Choice {
        value: "mm",
        label_key: "tools.calc.unit_convert.opt.mm",
    },
    Choice {
        value: "cm",
        label_key: "tools.calc.unit_convert.opt.cm",
    },
    Choice {
        value: "m",
        label_key: "tools.calc.unit_convert.opt.m",
    },
    Choice {
        value: "km",
        label_key: "tools.calc.unit_convert.opt.km",
    },
    Choice {
        value: "in",
        label_key: "tools.calc.unit_convert.opt.in",
    },
    Choice {
        value: "ft",
        label_key: "tools.calc.unit_convert.opt.ft",
    },
    Choice {
        value: "yd",
        label_key: "tools.calc.unit_convert.opt.yd",
    },
    Choice {
        value: "mi",
        label_key: "tools.calc.unit_convert.opt.mi",
    },
    Choice {
        value: "mg",
        label_key: "tools.calc.unit_convert.opt.mg",
    },
    Choice {
        value: "g",
        label_key: "tools.calc.unit_convert.opt.g",
    },
    Choice {
        value: "kg",
        label_key: "tools.calc.unit_convert.opt.kg",
    },
    Choice {
        value: "t",
        label_key: "tools.calc.unit_convert.opt.t",
    },
    Choice {
        value: "oz",
        label_key: "tools.calc.unit_convert.opt.oz",
    },
    Choice {
        value: "lb",
        label_key: "tools.calc.unit_convert.opt.lb",
    },
    Choice {
        value: "mps",
        label_key: "tools.calc.unit_convert.opt.mps",
    },
    Choice {
        value: "kmh",
        label_key: "tools.calc.unit_convert.opt.kmh",
    },
    Choice {
        value: "mph",
        label_key: "tools.calc.unit_convert.opt.mph",
    },
    Choice {
        value: "kn",
        label_key: "tools.calc.unit_convert.opt.kn",
    },
    Choice {
        value: "b",
        label_key: "tools.calc.unit_convert.opt.b",
    },
    Choice {
        value: "kb",
        label_key: "tools.calc.unit_convert.opt.kb",
    },
    Choice {
        value: "mb",
        label_key: "tools.calc.unit_convert.opt.mb",
    },
    Choice {
        value: "gb",
        label_key: "tools.calc.unit_convert.opt.gb",
    },
    Choice {
        value: "tb",
        label_key: "tools.calc.unit_convert.opt.tb",
    },
];

struct UnitConvert;

impl Tool for UnitConvert {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.unit_convert",
            name_key: "tools.calc.unit_convert.title",
            description_key: "tools.calc.unit_convert.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "category",
                        FieldKind::Choice(GENERAL_CHOICES),
                        "tools.calc.unit_convert.field.category",
                    )
                    .default_value("length"),
                    ToolField::new(
                        "value",
                        FieldKind::Number,
                        "tools.calc.unit_convert.field.value",
                    )
                    .required(),
                    ToolField::new(
                        "from",
                        FieldKind::Choice(GENERAL_UNIT_CHOICES),
                        "tools.calc.unit_convert.field.from",
                    )
                    .default_value("m")
                    .required()
                    .hint("tools.calc.unit_convert.field.from.hint"),
                    ToolField::new(
                        "to",
                        FieldKind::Choice(GENERAL_UNIT_CHOICES),
                        "tools.calc.unit_convert.field.to",
                    )
                    .default_value("cm")
                    .required(),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let category = input.choice("category").unwrap_or("length");
        let (table, category_option_key): (&[Unit], &str) = match category {
            "length" => (LENGTH_UNITS, "tools.calc.unit_convert.opt.length"),
            "weight" => (WEIGHT_UNITS, "tools.calc.unit_convert.opt.weight"),
            "speed" => (SPEED_UNITS, "tools.calc.unit_convert.opt.speed"),
            "storage" => (&[], "tools.calc.unit_convert.opt.storage"),
            _ => {
                return Err(ToolError::invalid(format!(
                    "categoría no válida: {category}"
                )));
            }
        };
        // La categoría se muestra como contexto del resultado.
        let category_label = format!(
            "{}: {}",
            t("tools.calc.unit_convert.field.category"),
            t(category_option_key)
        );
        let value = value_input(input)?;
        let from_code = input.choice("from").unwrap_or("m");
        let to_code = input.choice("to").unwrap_or("cm");
        if category == "storage" {
            // Base 1024, igual que el resto de tamaños de DUX.
            let base = 1024.0_f64;
            let exponent = |code: &str| -> Result<u32, ToolError> {
                STORAGE_UNITS
                    .iter()
                    .find(|(name, _)| *name == code)
                    .map(|(_, power)| *power)
                    .ok_or_else(|| {
                        ToolError::invalid(format!(
                            "la unidad '{code}' no pertenece a la categoría '{category}'"
                        ))
                    })
            };
            let result = value * base.powi(exponent(from_code)? as i32)
                / base.powi(exponent(to_code)? as i32);
            let result_number = format_number(result);
            let result_text = format!("{result_number} {}", storage_symbol(to_code));
            let view = conversion_view(
                "tools.calc.unit_convert.field.value",
                format!("{} {}", format_number(value), storage_symbol(from_code)),
                result_number,
                storage_symbol(to_code),
                Some(&category_label),
            );
            return Ok(ToolOutput::text(&result_text).with_view(view));
        }
        let lookup = |code: &str| -> Result<&Unit, ToolError> {
            table.iter().find(|unit| unit.value == code).ok_or_else(|| {
                ToolError::invalid(format!(
                    "la unidad '{code}' no pertenece a la categoría '{category}'"
                ))
            })
        };
        let from = lookup(from_code)?;
        let to = lookup(to_code)?;
        let result = value * from.factor / to.factor;
        let result_number = format_number(result);
        let result_text = format!("{result_number} {}", to.symbol);
        let view = conversion_view(
            "tools.calc.unit_convert.field.value",
            format!("{} {}", format_number(value), from.symbol),
            result_number,
            to.symbol,
            Some(&category_label),
        );
        Ok(ToolOutput::text(&result_text).with_view(view))
    }
}

// ---------------------------------------------------------------------------
// Números romanos
// ---------------------------------------------------------------------------

const ROMAN_TABLE: [(u32, &str); 13] = [
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];

fn to_roman(mut number: u32) -> String {
    let mut out = String::new();
    for (value, symbol) in ROMAN_TABLE {
        while number >= value {
            out.push_str(symbol);
            number -= value;
        }
    }
    out
}

/// Solo acepta la forma canónica: `IIII` o `IC` se rechazan al no coincidir con `to_roman`.
fn from_roman(input: &str) -> Option<u32> {
    let normalized = input.trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return None;
    }
    let mut total = 0i32;
    let mut previous = 0i32;
    for ch in normalized.chars().rev() {
        let value = match ch {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return None,
        };
        if value < previous {
            total -= value;
        } else {
            total += value;
            previous = value;
        }
    }
    if !(1..=3999).contains(&total) {
        return None;
    }
    let total = total as u32;
    (to_roman(total) == normalized).then_some(total)
}

struct Roman;

impl Tool for Roman {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.roman",
            name_key: "tools.calc.roman.title",
            description_key: "tools.calc.roman.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("value", FieldKind::Text, "tools.calc.roman.field.value")
                        .required()
                        .placeholder("tools.calc.roman.field.value.placeholder")
                        .hint("tools.calc.roman.hint.value"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let raw = input.text("value").trim();
        if raw.is_empty() {
            return Err(ToolError::invalid("indica un número o un número romano"));
        }
        if let Ok(number) = raw.parse::<i64>() {
            if !(1..=3999).contains(&number) {
                return Err(ToolError::invalid("el número debe estar entre 1 y 3999"));
            }
            let roman = to_roman(number as u32);
            let detail = format!("{raw} → {roman}");
            let view = hero_view(
                t("tools.calc.roman.out.roman"),
                roman.clone(),
                None,
                Some(detail),
            );
            return Ok(ToolOutput::text(&roman).with_view(view));
        }
        if let Some(number) = from_roman(raw) {
            let arabic = number.to_string();
            let detail = format!("{} → {arabic}", raw.to_ascii_uppercase());
            let view = hero_view(
                t("tools.calc.roman.out.arabic"),
                arabic.clone(),
                None,
                Some(detail),
            );
            return Ok(ToolOutput::text(&arabic).with_view(view));
        }
        if raw.chars().all(|ch| ch.is_ascii_alphabetic()) {
            return Err(ToolError::invalid(format!(
                "número romano no válido: {raw} (solo se admite la forma canónica)"
            )));
        }
        Err(ToolError::invalid(
            "entrada no válida: escribe un número entre 1 y 3999 o un número romano",
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calc_units_tests.rs"]
mod tests;
