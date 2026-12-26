//! Calculadoras y conversores: expresión, porcentajes, descuentos, regla de tres, unidades y fechas.

mod dates;
mod expr;
mod units;

use std::sync::OnceLock;

use dux_contracts::result::{
    KeyValueGroup, KeyValueRow, KeyValuesView, ResultView, StatItem, StatsView,
};
use dux_contracts::tool::{
    Category, Choice, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput,
    ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;

pub(crate) const CATEGORIES: &[Category] = &[Category::Calc];

pub fn tools() -> Vec<Box<dyn Tool>> {
    let mut tools: Vec<Box<dyn Tool>> = vec![
        Box::new(CalcBasic),
        Box::new(CalcScientific),
        Box::new(CalcPercentage),
        Box::new(CalcDiscount),
        Box::new(CalcRuleOfThree),
    ];
    tools.extend(units::tools());
    tools.extend(dates::tools());
    tools
}

/// Número legible con hasta 10 decimales y sin ceros finales.
pub(crate) fn format_number(value: f64) -> String {
    format_rounded(value, 10)
}

/// Redondea a `decimals` decimales, recorta ceros y usa notación científica en extremos.
pub(crate) fn format_rounded(value: f64, decimals: usize) -> String {
    if !value.is_finite() || value == 0.0 {
        return "0".to_string();
    }
    let absolute = value.abs();
    if !(1e-9..1e15).contains(&absolute) {
        return format!("{value:e}");
    }
    let factor = 10f64.powi(decimals as i32);
    let rounded = (value * factor).round() / factor;
    if rounded == 0.0 {
        return "0".to_string();
    }
    let mut text = format!("{rounded:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

/// Vista clave/valor de una sola fila con el valor en monoespaciada.
pub(super) fn mono_kv(label_key: &str, value: impl Into<String>) -> ResultView {
    ResultView::KeyValues(KeyValuesView {
        groups: vec![KeyValueGroup {
            title: String::new(),
            rows: vec![KeyValueRow::new(t(label_key), value).mono()],
        }],
    })
}

/// Vista clave/valor de una conversión: valor de entrada y resultado, ambos en monoespaciada.
pub(super) fn conversion_view(value_label_key: &str, from: String, result: String) -> ResultView {
    ResultView::KeyValues(KeyValuesView {
        groups: vec![KeyValueGroup {
            title: String::new(),
            rows: vec![
                KeyValueRow::new(t(value_label_key), from).mono(),
                KeyValueRow::new(t("tools.calc.out.result"), result).mono(),
            ],
        }],
    })
}

fn required_expression(input: &ToolInput) -> Result<&str, ToolError> {
    let expression = input.text("expression").trim();
    if expression.is_empty() {
        return Err(ToolError::invalid("escribe una expresión"));
    }
    Ok(expression)
}

fn required_number(input: &ToolInput, key: &str, label: &str) -> Result<f64, ToolError> {
    if input.text(key).trim().is_empty() {
        return Err(ToolError::invalid(format!("indica el valor de {label}")));
    }
    input.number(key)
}

struct CalcBasic;

impl Tool for CalcBasic {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.basic",
            name_key: "tools.calc.basic.title",
            description_key: "tools.calc.basic.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "expression",
                        FieldKind::Text,
                        "tools.calc.basic.field.expression",
                    )
                    .required()
                    .placeholder("tools.calc.basic.field.expression.placeholder")
                    .hint("tools.calc.basic.field.expression.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let expression = required_expression(input)?;
        let value = expr::evaluate(
            expression,
            expr::EvalOptions {
                scientific: false,
                degrees: false,
            },
        )?;
        let result = format_number(value);
        let detail = format!("{}: {expression}", t("tools.calc.basic.field.expression"));
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.out.result"), result.clone())
                    .detail(detail)
                    .hero(),
            ],
        });
        Ok(ToolOutput::text(&result).with_view(view))
    }
}

struct CalcScientific;

impl Tool for CalcScientific {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.scientific",
            name_key: "tools.calc.scientific.title",
            description_key: "tools.calc.scientific.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "expression",
                        FieldKind::Text,
                        "tools.calc.scientific.field.expression",
                    )
                    .required()
                    .placeholder("tools.calc.scientific.field.expression.placeholder")
                    .hint("tools.calc.scientific.field.expression.hint"),
                    ToolField::new(
                        "angle",
                        FieldKind::Choice(ANGLE_CHOICES),
                        "tools.calc.scientific.field.angle",
                    )
                    .default_value("deg")
                    .hint("tools.calc.scientific.field.angle.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let expression = required_expression(input)?;
        let degrees = match input.choice("angle").unwrap_or("deg") {
            "deg" => true,
            "rad" => false,
            other => {
                return Err(ToolError::invalid(format!(
                    "unidad de ángulo no válida: {other}"
                )));
            }
        };
        let value = expr::evaluate(
            expression,
            expr::EvalOptions {
                scientific: true,
                degrees,
            },
        )?;
        let result = format_number(value);
        let detail = format!(
            "{}: {expression}",
            t("tools.calc.scientific.field.expression")
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.out.result"), result.clone())
                    .detail(detail)
                    .hero(),
            ],
        });
        Ok(ToolOutput::text(&result).with_view(view))
    }
}

const ANGLE_CHOICES: &[Choice] = &[
    Choice {
        value: "deg",
        label_key: "tools.calc.scientific.opt.deg",
    },
    Choice {
        value: "rad",
        label_key: "tools.calc.scientific.opt.rad",
    },
];

const PERCENT_MODES: &[Choice] = &[
    Choice {
        value: "of",
        label_key: "tools.calc.percentage.opt.of",
    },
    Choice {
        value: "is",
        label_key: "tools.calc.percentage.opt.is",
    },
    Choice {
        value: "base",
        label_key: "tools.calc.percentage.opt.base",
    },
];

struct CalcPercentage;

impl Tool for CalcPercentage {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.percentage",
            name_key: "tools.calc.percentage.title",
            description_key: "tools.calc.percentage.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "mode",
                        FieldKind::Choice(PERCENT_MODES),
                        "tools.calc.percentage.field.mode",
                    )
                    .default_value("of"),
                    ToolField::new("x", FieldKind::Number, "tools.calc.percentage.field.x")
                        .required()
                        .hint("tools.calc.percentage.field.x.hint"),
                    ToolField::new("y", FieldKind::Number, "tools.calc.percentage.field.y")
                        .required()
                        .hint("tools.calc.percentage.field.y.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let x = required_number(input, "x", "X")?;
        let y = required_number(input, "y", "Y")?;
        let mode = input.choice("mode").unwrap_or("of");
        let output = match mode {
            "of" => format_number(x / 100.0 * y),
            "is" => {
                if y == 0.0 {
                    return Err(ToolError::invalid(
                        "no se puede calcular el porcentaje con Y = 0",
                    ));
                }
                format!("{}%", format_number(x / y * 100.0))
            }
            "base" => {
                if x == 0.0 {
                    return Err(ToolError::invalid(
                        "no se puede calcular el total con X = 0",
                    ));
                }
                format_number(y / (x / 100.0))
            }
            other => return Err(ToolError::invalid(format!("modo no válido: {other}"))),
        };
        let detail = format!(
            "{} = {} · {} = {}",
            t("tools.calc.percentage.field.x"),
            input.text("x").trim(),
            t("tools.calc.percentage.field.y"),
            input.text("y").trim(),
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.out.result"), output.clone())
                    .detail(detail)
                    .hero(),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
    }
}

struct CalcDiscount;

impl Tool for CalcDiscount {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.discount",
            name_key: "tools.calc.discount.title",
            description_key: "tools.calc.discount.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "price",
                        FieldKind::Number,
                        "tools.calc.discount.field.price",
                    )
                    .required()
                    .placeholder("tools.calc.discount.field.price.placeholder"),
                    ToolField::new(
                        "discount",
                        FieldKind::Number,
                        "tools.calc.discount.field.discount",
                    )
                    .required()
                    .placeholder("tools.calc.discount.field.discount.placeholder"),
                    ToolField::new("tax", FieldKind::Number, "tools.calc.discount.field.tax")
                        .default_value("0")
                        .hint("tools.calc.discount.field.tax.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let price = required_number(input, "price", "precio")?;
        let discount = required_number(input, "discount", "descuento")?;
        let tax = if input.text("tax").trim().is_empty() {
            0.0
        } else {
            input.number("tax")?
        };
        if price < 0.0 {
            return Err(ToolError::invalid("el precio no puede ser negativo"));
        }
        if !(0.0..=100.0).contains(&discount) {
            return Err(ToolError::invalid("el descuento debe estar entre 0 y 100"));
        }
        if tax < 0.0 {
            return Err(ToolError::invalid("el impuesto no puede ser negativo"));
        }
        let saving = price * discount / 100.0;
        let taxed_base = price - saving;
        let tax_amount = taxed_base * tax / 100.0;
        let final_price = taxed_base + tax_amount;
        let final_text = format_number(final_price);
        let saving_text = format_number(saving);
        let tax_text = format_number(tax_amount);
        let output = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.calc.discount.out.final"),
            final_text,
            t("tools.calc.discount.out.saving"),
            saving_text,
            t("tools.calc.discount.out.tax"),
            tax_text,
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.discount.out.final"), final_text).hero(),
                StatItem::new(t("tools.calc.discount.out.saving"), saving_text),
                StatItem::new(t("tools.calc.discount.out.tax"), tax_text),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
    }
}

struct CalcRuleOfThree;

impl Tool for CalcRuleOfThree {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "calc.rule_of_three",
            name_key: "tools.calc.rule_of_three.title",
            description_key: "tools.calc.rule_of_three.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new("a", FieldKind::Number, "tools.calc.rule_of_three.field.a")
                        .required()
                        .placeholder("tools.calc.rule_of_three.field.a.placeholder"),
                    ToolField::new("b", FieldKind::Number, "tools.calc.rule_of_three.field.b")
                        .required()
                        .placeholder("tools.calc.rule_of_three.field.b.placeholder"),
                    ToolField::new("c", FieldKind::Number, "tools.calc.rule_of_three.field.c")
                        .required()
                        .placeholder("tools.calc.rule_of_three.field.c.placeholder"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let a = required_number(input, "a", "A")?;
        let b = required_number(input, "b", "B")?;
        let c = required_number(input, "c", "C")?;
        if a == 0.0 {
            return Err(ToolError::invalid("A no puede ser 0"));
        }
        // a / b = c / x  =>  x = b * c / a
        let output = format_number(b * c / a);
        let detail = format!(
            "{} = {} · {} = {} · {} = {}",
            t("tools.calc.rule_of_three.field.a"),
            input.text("a").trim(),
            t("tools.calc.rule_of_three.field.b"),
            input.text("b").trim(),
            t("tools.calc.rule_of_three.field.c"),
            input.text("c").trim(),
        );
        let view = ResultView::Stats(StatsView {
            items: vec![
                StatItem::new(t("tools.calc.out.result"), output.clone())
                    .detail(detail)
                    .hero(),
            ],
        });
        Ok(ToolOutput::text(&output).with_view(view))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/calc_tests.rs"]
mod tests;
