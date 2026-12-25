//! Calculadoras y conversores: expresión, porcentajes, descuentos, regla de tres, unidades y fechas.

mod dates;
mod expr;
mod units;

use std::sync::OnceLock;

use dux_contracts::tool::{
    Category, Choice, FieldKind, Tool, ToolDescriptor, ToolError, ToolField, ToolInput, ToolOutput,
    ToolRunContext,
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
        Ok(ToolOutput::text(&format_number(value)))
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
        Ok(ToolOutput::text(&format_number(value)))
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
        Ok(ToolOutput::text(&output))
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
        let output = format!(
            "{}: {}\n{}: {}\n{}: {}",
            t("tools.calc.discount.out.final"),
            format_number(final_price),
            t("tools.calc.discount.out.saving"),
            format_number(saving),
            t("tools.calc.discount.out.tax"),
            format_number(tax_amount),
        );
        Ok(ToolOutput::text(&output))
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
        Ok(ToolOutput::text(&format_number(b * c / a)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimpleContext;
    use dux_core::i18n::translate;

    fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
        let ctx = SimpleContext::new(std::env::temp_dir());
        tool.run(&input, &ctx)
    }

    fn text_of(tool: &dyn Tool, input: ToolInput) -> String {
        run(tool, input).unwrap().text.unwrap()
    }

    fn es(key: &str) -> String {
        translate("es", key)
    }

    #[test]
    fn redondeo_legible() {
        assert_eq!(format_number(0.1 + 0.2), "0.3");
        assert_eq!(format_number(14.0), "14");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(1.0 / 3.0), "0.3333333333");
        assert_eq!(format_number(2.5), "2.5");
        assert_eq!(format_rounded(30.0 / 30.4375, 2), "0.99");
        assert_eq!(format_rounded(-10.0 / 30.4375, 2), "-0.33");
        assert_eq!(format_number(1e20), "1e20");
        assert_eq!(format_number(1e-12), "1e-12");
    }

    #[test]
    fn calculadora_basica() {
        let tool = CalcBasic;
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "2 + 3 * 4")),
            "14"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "(2 + 3) * 4")),
            "20"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "0.1 + 0.2")),
            "0.3"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "1,5 * 2")),
            "3"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "10 % 3")),
            "1"
        );
        let error = run(&tool, ToolInput::new().with("expression", "1 / 0")).unwrap_err();
        assert!(
            matches!(&error, ToolError::Invalid(message) if message.contains("división por cero"))
        );
        assert!(matches!(
            run(&tool, ToolInput::new().with("expression", "2 + * 3")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("expression", "sqrt(4)")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("expression", "  ")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn calculadora_cientifica() {
        let tool = CalcScientific;
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "sin(30)")),
            "0.5"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("expression", "sin(pi / 2)")
                    .with("angle", "rad")
            ),
            "1"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "asin(1)")),
            "90"
        );
        assert_eq!(
            text_of(&tool, ToolInput::new().with("expression", "sqrt(16) + 2^3")),
            "12"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new().with("expression", "log(100) + ln(e) + log2(8)")
            ),
            "6"
        );
        let error = run(&tool, ToolInput::new().with("expression", "sqrt(-1)")).unwrap_err();
        assert!(matches!(&error, ToolError::Invalid(message) if message.contains("raíz")));
        assert!(matches!(
            run(&tool, ToolInput::new().with("expression", "foo(2)")),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("expression", "sin(30)")
                    .with("angle", "grados")
            ),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn calculadora_de_porcentajes() {
        let tool = CalcPercentage;
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("mode", "of")
                    .with("x", "15")
                    .with("y", "200")
            ),
            "30"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("mode", "is")
                    .with("x", "30")
                    .with("y", "200")
            ),
            "15%"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("mode", "base")
                    .with("x", "15")
                    .with("y", "30")
            ),
            "200"
        );
        // Modo por defecto: X % de Y.
        assert_eq!(
            text_of(&tool, ToolInput::new().with("x", "50").with("y", "80")),
            "40"
        );
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("mode", "is")
                    .with("x", "30")
                    .with("y", "0")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("mode", "base")
                    .with("x", "0")
                    .with("y", "30")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("mode", "otro")
                    .with("x", "1")
                    .with("y", "2")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("x", "10")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn calculadora_de_descuentos() {
        let tool = CalcDiscount;
        let out = text_of(
            &tool,
            ToolInput::new().with("price", "100").with("discount", "20"),
        );
        assert_eq!(
            out,
            format!(
                "{}: 80\n{}: 20\n{}: 0",
                es("tools.calc.discount.out.final"),
                es("tools.calc.discount.out.saving"),
                es("tools.calc.discount.out.tax")
            )
        );
        let with_tax = text_of(
            &tool,
            ToolInput::new()
                .with("price", "100")
                .with("discount", "20")
                .with("tax", "10"),
        );
        assert_eq!(
            with_tax,
            format!(
                "{}: 88\n{}: 20\n{}: 8",
                es("tools.calc.discount.out.final"),
                es("tools.calc.discount.out.saving"),
                es("tools.calc.discount.out.tax")
            )
        );
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("price", "100")
                    .with("discount", "120")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(
                &tool,
                ToolInput::new().with("price", "-5").with("discount", "10")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("price", "100")),
            Err(ToolError::Invalid(_))
        ));
    }

    #[test]
    fn regla_de_tres() {
        let tool = CalcRuleOfThree;
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("a", "2")
                    .with("b", "3")
                    .with("c", "4")
            ),
            "6"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("a", "1.5")
                    .with("b", "2")
                    .with("c", "3")
            ),
            "4"
        );
        assert_eq!(
            text_of(
                &tool,
                ToolInput::new()
                    .with("a", "3")
                    .with("b", "2")
                    .with("c", "-4")
            ),
            "-2.6666666667"
        );
        assert!(matches!(
            run(
                &tool,
                ToolInput::new()
                    .with("a", "0")
                    .with("b", "3")
                    .with("c", "4")
            ),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(
            run(&tool, ToolInput::new().with("a", "1").with("b", "3")),
            Err(ToolError::Invalid(_))
        ));
    }
}
