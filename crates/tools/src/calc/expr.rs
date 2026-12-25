//! Evaluador de expresiones aritméticas para las calculadoras básica y científica.

use dux_contracts::tool::ToolError;

/// Opciones del evaluador: funciones/constantes y modo de ángulo.
pub(crate) struct EvalOptions {
    pub scientific: bool,
    pub degrees: bool,
}

/// Evalúa una expresión aritmética con + - * / % ^, paréntesis y signos unarios.
pub(crate) fn evaluate(expression: &str, options: EvalOptions) -> Result<f64, ToolError> {
    // En español es habitual escribir decimales con coma; no hay comas con otro uso.
    let normalized = expression.trim().replace(',', ".");
    if normalized.is_empty() {
        return Err(ToolError::invalid("escribe una expresión"));
    }
    let mut parser = Parser {
        input: normalized.as_bytes(),
        pos: 0,
        options,
        depth: 0,
    };
    let value = parser.parse_expression()?;
    parser.skip_whitespace();
    if parser.pos < parser.input.len() {
        return Err(parser.syntax_error());
    }
    check_finite(value)
}

fn check_finite(value: f64) -> Result<f64, ToolError> {
    if value.is_nan() {
        Err(ToolError::invalid("el resultado no es un número real"))
    } else if value.is_infinite() {
        Err(ToolError::invalid("el resultado está fuera de rango"))
    } else {
        Ok(value)
    }
}

struct Parser<'a> {
    input: &'a [u8],
    pos: usize,
    options: EvalOptions,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn syntax_error(&self) -> ToolError {
        let rest = String::from_utf8_lossy(&self.input[self.pos.min(self.input.len())..]);
        let near: String = rest.trim_start().chars().take(12).collect();
        if near.trim().is_empty() {
            ToolError::invalid("expresión incompleta")
        } else {
            ToolError::invalid(format!("sintaxis no válida cerca de «{near}»"))
        }
    }

    fn parse_expression(&mut self) -> Result<f64, ToolError> {
        let mut value = self.parse_term()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    value += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    value -= self.parse_term()?;
                }
                _ => return Ok(value),
            }
        }
    }

    fn parse_term(&mut self) -> Result<f64, ToolError> {
        let mut value = self.parse_unary()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    value *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let divisor = self.parse_unary()?;
                    if divisor == 0.0 {
                        return Err(ToolError::invalid("división por cero"));
                    }
                    value /= divisor;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let divisor = self.parse_unary()?;
                    if divisor == 0.0 {
                        return Err(ToolError::invalid("división por cero (módulo)"));
                    }
                    value %= divisor;
                }
                _ => return Ok(value),
            }
        }
    }

    /// Signos unarios encadenados: `-2^2` es `-(2^2)` y `2^-3` es `2^(-3)`.
    fn parse_unary(&mut self) -> Result<f64, ToolError> {
        self.skip_whitespace();
        let mut sign = 1.0;
        loop {
            match self.peek() {
                Some(b'+') => self.pos += 1,
                Some(b'-') => {
                    self.pos += 1;
                    sign = -sign;
                }
                _ => break,
            }
            self.skip_whitespace();
        }
        Ok(sign * self.parse_power()?)
    }

    fn parse_power(&mut self) -> Result<f64, ToolError> {
        let base = self.parse_primary()?;
        self.skip_whitespace();
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exponent = self.parse_unary()?;
            Ok(base.powf(exponent))
        } else {
            Ok(base)
        }
    }

    fn parse_primary(&mut self) -> Result<f64, ToolError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                self.depth += 1;
                if self.depth > 128 {
                    return Err(ToolError::invalid("la expresión está demasiado anidada"));
                }
                let value = self.parse_expression()?;
                self.skip_whitespace();
                if self.peek() != Some(b')') {
                    return Err(ToolError::invalid("falta cerrar un paréntesis"));
                }
                self.pos += 1;
                self.depth -= 1;
                Ok(value)
            }
            Some(b'0'..=b'9') | Some(b'.') => self.parse_number(),
            Some(b'a'..=b'z') | Some(b'A'..=b'Z') => self.parse_identifier(),
            _ => Err(self.syntax_error()),
        }
    }

    fn parse_number(&mut self) -> Result<f64, ToolError> {
        let start = self.pos;
        let mut seen_dot = false;
        let mut seen_digit = false;
        while let Some(byte) = self.peek() {
            match byte {
                b'0'..=b'9' => {
                    seen_digit = true;
                    self.pos += 1;
                }
                b'.' if !seen_dot => {
                    seen_dot = true;
                    self.pos += 1;
                }
                _ => break,
            }
        }
        if !seen_digit {
            return Err(self.syntax_error());
        }
        // Exponente opcional: 1e3, 2.5E-4.
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let exponent_start = self.pos;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let digits_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == digits_start {
                self.pos = exponent_start;
            }
        }
        let text = std::str::from_utf8(&self.input[start..self.pos]).unwrap_or("");
        text.parse::<f64>()
            .map_err(|_| ToolError::invalid(format!("número no válido: {text}")))
    }

    fn parse_identifier(&mut self) -> Result<f64, ToolError> {
        let start = self.pos;
        while matches!(self.peek(), Some(byte) if byte.is_ascii_alphanumeric() || byte == b'_') {
            self.pos += 1;
        }
        let name = std::str::from_utf8(&self.input[start..self.pos])
            .unwrap_or("")
            .to_ascii_lowercase();
        if !self.options.scientific {
            return Err(ToolError::invalid(format!("expresión no válida: {name}")));
        }
        self.skip_whitespace();
        if self.peek() != Some(b'(') {
            return match name.as_str() {
                "pi" => Ok(std::f64::consts::PI),
                "e" => Ok(std::f64::consts::E),
                _ => Err(ToolError::invalid(format!("constante desconocida: {name}"))),
            };
        }
        self.pos += 1;
        self.depth += 1;
        if self.depth > 128 {
            return Err(ToolError::invalid("la expresión está demasiado anidada"));
        }
        let argument = self.parse_expression()?;
        self.skip_whitespace();
        if self.peek() != Some(b')') {
            return Err(ToolError::invalid(format!(
                "falta cerrar el paréntesis de {name}()"
            )));
        }
        self.pos += 1;
        self.depth -= 1;
        self.apply_function(&name, argument)
    }

    fn apply_function(&self, name: &str, argument: f64) -> Result<f64, ToolError> {
        let degrees = self.options.degrees;
        let to_radians = |value: f64| if degrees { value.to_radians() } else { value };
        let from_radians = |value: f64| if degrees { value.to_degrees() } else { value };
        match name {
            "sin" => Ok(to_radians(argument).sin()),
            "cos" => Ok(to_radians(argument).cos()),
            "tan" => Ok(to_radians(argument).tan()),
            "asin" => {
                if !(-1.0..=1.0).contains(&argument) {
                    return Err(ToolError::invalid(
                        "asin() solo admite valores entre -1 y 1",
                    ));
                }
                Ok(from_radians(argument.asin()))
            }
            "acos" => {
                if !(-1.0..=1.0).contains(&argument) {
                    return Err(ToolError::invalid(
                        "acos() solo admite valores entre -1 y 1",
                    ));
                }
                Ok(from_radians(argument.acos()))
            }
            "atan" => Ok(from_radians(argument.atan())),
            "sqrt" => {
                if argument < 0.0 {
                    return Err(ToolError::invalid("raíz cuadrada de un número negativo"));
                }
                Ok(argument.sqrt())
            }
            "cbrt" => Ok(argument.cbrt()),
            "ln" => {
                if argument <= 0.0 {
                    return Err(ToolError::invalid(
                        "el logaritmo solo está definido para números positivos",
                    ));
                }
                Ok(argument.ln())
            }
            "log" => {
                if argument <= 0.0 {
                    return Err(ToolError::invalid(
                        "el logaritmo solo está definido para números positivos",
                    ));
                }
                Ok(argument.log10())
            }
            "log2" => {
                if argument <= 0.0 {
                    return Err(ToolError::invalid(
                        "el logaritmo solo está definido para números positivos",
                    ));
                }
                Ok(argument.log2())
            }
            "exp" => Ok(argument.exp()),
            "abs" => Ok(argument.abs()),
            _ => Err(ToolError::invalid(format!("función desconocida: {name}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn basic(expression: &str) -> Result<f64, ToolError> {
        evaluate(
            expression,
            EvalOptions {
                scientific: false,
                degrees: false,
            },
        )
    }

    fn scientific(expression: &str, degrees: bool) -> Result<f64, ToolError> {
        evaluate(
            expression,
            EvalOptions {
                scientific: true,
                degrees,
            },
        )
    }

    #[test]
    fn prioridad_parentesis_y_decimales() {
        assert_eq!(basic("2 + 3 * 4").unwrap(), 14.0);
        assert_eq!(basic("(2 + 3) * 4").unwrap(), 20.0);
        assert_eq!(basic("10 % 3").unwrap(), 1.0);
        assert_eq!(basic("2 ^ 10").unwrap(), 1024.0);
        assert_eq!(basic("-2 ^ 2").unwrap(), -4.0);
        assert_eq!(basic("2 ^ 3 ^ 2").unwrap(), 512.0);
        assert_eq!(basic("2 ^ -3").unwrap(), 0.125);
        assert_eq!(basic("--5 + +2").unwrap(), 7.0);
        assert_eq!(basic("1,5 * 2").unwrap(), 3.0);
        assert_eq!(basic(".5 + 1.").unwrap(), 1.5);
        assert_eq!(basic("1e3 / 2").unwrap(), 500.0);
        assert_eq!(basic("  ( 1 + 2 ) / 4 ").unwrap(), 0.75);
    }

    #[test]
    fn errores_claros_de_basica() {
        let division = basic("1 / 0").unwrap_err();
        assert!(
            matches!(&division, ToolError::Invalid(message) if message.contains("división por cero"))
        );
        let modulo = basic("5 % (2 - 2)").unwrap_err();
        assert!(
            matches!(&modulo, ToolError::Invalid(message) if message.contains("división por cero"))
        );
        assert!(matches!(basic(""), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("   "), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("2 +"), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("2 + * 3"), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("(2 + 3"), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("2 + 3)"), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("pi"), Err(ToolError::Invalid(_))));
        assert!(matches!(basic("uno"), Err(ToolError::Invalid(_))));
        assert!(matches!(
            basic(&"(".repeat(300)),
            Err(ToolError::Invalid(_))
        ));
        assert!(matches!(basic("1e308 * 10"), Err(ToolError::Invalid(_))));
    }

    #[test]
    fn funciones_cientificas_y_modo_de_angulo() {
        let approx = |value: f64, expected: f64| {
            assert!((value - expected).abs() < 1e-9, "{value} != {expected}")
        };
        approx(scientific("sin(30)", true).unwrap(), 0.5);
        approx(scientific("cos(60)", true).unwrap(), 0.5);
        approx(scientific("tan(45)", true).unwrap(), 1.0);
        approx(scientific("sin(pi / 2)", false).unwrap(), 1.0);
        approx(scientific("asin(1)", true).unwrap(), 90.0);
        approx(scientific("acos(0)", true).unwrap(), 90.0);
        approx(scientific("atan(1)", true).unwrap(), 45.0);
        approx(scientific("sqrt(16) + 2^3", false).unwrap(), 12.0);
        approx(scientific("cbrt(-27)", false).unwrap(), -3.0);
        approx(scientific("ln(e)", false).unwrap(), 1.0);
        approx(scientific("log(100)", false).unwrap(), 2.0);
        approx(scientific("log2(8)", false).unwrap(), 3.0);
        approx(scientific("exp(0)", false).unwrap(), 1.0);
        approx(scientific("abs(-7.5)", false).unwrap(), 7.5);
        approx(scientific("SIN(90)", true).unwrap(), 1.0);
    }

    #[test]
    fn errores_de_dominio_y_funciones() {
        for expression in [
            "sqrt(-1)",
            "ln(0)",
            "log(-5)",
            "log2(0)",
            "asin(2)",
            "acos(-1.5)",
            "foo(2)",
            "desconocida",
            "sin(30",
            "(-8) ^ 0.5",
            "exp(10000)",
        ] {
            assert!(
                matches!(scientific(expression, true), Err(ToolError::Invalid(_))),
                "debía fallar: {expression}"
            );
        }
    }
}
