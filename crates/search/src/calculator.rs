//! Evaluador de expresiones matemáticas simples y porcentajes "N% de M".

use dux_contracts::search::{SearchKind, SearchProvider, SearchResult};

use crate::text::t_or;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || c == '.' || c == ',' {
            let start = i;
            let mut seen_separator = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch.is_ascii_digit() {
                    i += 1;
                } else if (ch == '.' || ch == ',') && !seen_separator {
                    seen_separator = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let text: String = chars[start..i]
                .iter()
                .map(|&ch| if ch == ',' { '.' } else { ch })
                .collect();
            let value: f64 = text.parse().ok()?;
            if !value.is_finite() {
                return None;
            }
            tokens.push(Token::Number(value));
            continue;
        }
        if c.is_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            tokens.push(Token::Ident(word.to_lowercase()));
            continue;
        }
        tokens.push(match c {
            '+' => Token::Plus,
            '-' | '−' => Token::Minus,
            '*' | '×' => Token::Star,
            '/' | '÷' => Token::Slash,
            '%' => Token::Percent,
            '^' => Token::Caret,
            '(' => Token::LParen,
            ')' => Token::RParen,
            _ => return None,
        });
        i += 1;
    }
    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut value = self.parse_term()?;
        loop {
            match self.peek() {
                Some(Token::Plus) => {
                    self.pos += 1;
                    value += self.parse_term()?;
                }
                Some(Token::Minus) => {
                    self.pos += 1;
                    value -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(value)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut value = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => '*',
                Some(Token::Slash) => '/',
                Some(Token::Percent) => '%',
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_unary()?;
            value = match op {
                '*' => value * rhs,
                '/' => {
                    if rhs == 0.0 {
                        return None;
                    }
                    value / rhs
                }
                _ => {
                    if rhs == 0.0 {
                        return None;
                    }
                    value % rhs
                }
            };
        }
        Some(value)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Minus) => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_primary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            let exponent = self.parse_unary()?;
            let value = base.powf(exponent);
            value.is_finite().then_some(value)
        } else {
            Some(base)
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()?.clone() {
            Token::Number(value) => {
                self.pos += 1;
                Some(value)
            }
            Token::LParen => {
                self.pos += 1;
                let value = self.parse_expr()?;
                match self.peek() {
                    Some(Token::RParen) => {
                        self.pos += 1;
                        Some(value)
                    }
                    _ => None,
                }
            }
            Token::Ident(name) => {
                self.pos += 1;
                match name.as_str() {
                    "pi" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    _ => self.parse_call(&name),
                }
            }
            _ => None,
        }
    }

    fn parse_call(&mut self, name: &str) -> Option<f64> {
        if !matches!(self.peek(), Some(Token::LParen)) {
            return None;
        }
        self.pos += 1;
        let arg = self.parse_expr()?;
        match self.peek() {
            Some(Token::RParen) => self.pos += 1,
            _ => return None,
        }
        let value = match name {
            "sqrt" => arg.sqrt(),
            "sin" => arg.sin(),
            "cos" => arg.cos(),
            "tan" => arg.tan(),
            "log" => arg.log10(),
            "ln" => arg.ln(),
            _ => return None,
        };
        value.is_finite().then_some(value)
    }
}

fn eval_tokens(tokens: Vec<Token>) -> Option<f64> {
    let mut parser = Parser { tokens, pos: 0 };
    let value = parser.parse_expr()?;
    if parser.pos != parser.tokens.len() || !value.is_finite() {
        return None;
    }
    Some(value)
}

fn eval_expression(expression: &str) -> Option<f64> {
    eval_tokens(tokenize(expression)?)
}

/// Evalúa "N% de M" (o "N% of M"); devuelve `None` si no sigue ese patrón.
fn eval_percent_of(input: &str) -> Option<f64> {
    let percent_pos = input.find('%')?;
    let left = input[..percent_pos].trim();
    let right = input[percent_pos + 1..].trim();
    let lowered = right.to_lowercase();
    let rest = lowered
        .strip_prefix("de")
        .or_else(|| lowered.strip_prefix("of"))?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let base_expr = right[2..].trim();
    if left.is_empty() || base_expr.is_empty() {
        return None;
    }
    let left_tokens = tokenize(left)?;
    let percent = match left_tokens.as_slice() {
        [Token::Number(value)] => *value,
        [Token::Minus, Token::Number(value)] => -*value,
        [Token::Plus, Token::Number(value)] => *value,
        _ => return None,
    };
    let base = eval_expression(base_expr)?;
    let value = percent / 100.0 * base;
    value.is_finite().then_some(value)
}

/// Evalúa una expresión matemática simple. Devuelve `None` si no es una expresión válida,
/// si el resultado no es finito o si es un número suelto sin operación.
///
/// Admite `+ - * / % ^`, paréntesis, unarios, `sqrt`, `sin`, `cos`, `tan`, `log` (base 10),
/// `ln`, las constantes `pi` y `e`, coma o punto decimal, y porcentajes `N% de M` / `N% of M`.
pub fn evaluate(expression: &str) -> Option<f64> {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(value) = eval_percent_of(trimmed) {
        return Some(value);
    }
    let tokens = tokenize(trimmed)?;
    if tokens.iter().all(|token| matches!(token, Token::Number(_))) {
        return None;
    }
    eval_tokens(tokens)
}

/// Formatea un resultado sin ruido de coma flotante (hasta 10 decimales).
pub fn format_result(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let rounded = value.round();
    if (value - rounded).abs() < 1e-9 * value.abs().max(1.0) && rounded.abs() < 1e15 {
        return format!("{}", rounded as i64);
    }
    let text = format!("{value:.10}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn normalize_expression(expression: &str) -> String {
    expression.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Proveedor de calculadora: devuelve un resultado si la consulta es una expresión matemática.
///
/// `title` es el resultado, `subtitle` la expresión normalizada y `launch` el resultado como
/// texto listo para copiar.
#[derive(Clone, Copy, Debug, Default)]
pub struct CalculatorProvider;

impl CalculatorProvider {
    pub fn new() -> Self {
        Self
    }
}

impl SearchProvider for CalculatorProvider {
    fn kind(&self) -> SearchKind {
        SearchKind::Calculator
    }

    fn query(&self, text: &str, limit: usize) -> Vec<SearchResult> {
        if limit == 0 {
            return Vec::new();
        }
        let Some(value) = evaluate(text) else {
            return Vec::new();
        };
        let result = format_result(value);
        let expression = normalize_expression(text);
        let template = t_or("search.calc.subtitle", "Resultado de {expr}");
        let subtitle = template.replace("{expr}", &expression);
        vec![SearchResult {
            id: format!("calc:{expression}"),
            title: result.clone(),
            subtitle,
            kind: SearchKind::Calculator,
            score: 1.0,
            launch: result,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(value: Option<f64>, expected: f64) -> bool {
        value.is_some_and(|v| (v - expected).abs() < 1e-9)
    }

    #[test]
    fn evalua_operaciones_basicas_con_precedencia() {
        assert_eq!(evaluate("2 + 2"), Some(4.0));
        assert!(approx(evaluate("2 + 3 * 4"), 14.0));
        assert!(approx(evaluate("(2 + 3) * 4"), 20.0));
        assert!(approx(evaluate("10 / 4"), 2.5));
        assert!(approx(evaluate("10 % 3"), 1.0));
        assert!(approx(evaluate("-2^2"), -4.0));
        assert!(approx(evaluate("2^3^2"), 512.0));
        assert!(approx(evaluate("2^-1"), 0.5));
        assert!(approx(evaluate("2,5 * 2"), 5.0));
    }

    #[test]
    fn evalua_funciones_y_constantes() {
        assert!(approx(evaluate("sqrt(16)"), 4.0));
        assert!(approx(evaluate("sin(0)"), 0.0));
        assert!(approx(evaluate("cos(0)"), 1.0));
        assert!(approx(evaluate("tan(0)"), 0.0));
        assert!(approx(evaluate("log(1000)"), 3.0));
        assert!(approx(evaluate("ln(e)"), 1.0));
        assert!(approx(evaluate("2 * pi"), std::f64::consts::TAU));
        assert!(approx(evaluate("SQRT(9) + 1"), 4.0));
    }

    #[test]
    fn evalua_porcentajes() {
        assert_eq!(evaluate("20% de 200"), Some(40.0));
        assert_eq!(evaluate("15% de 80"), Some(12.0));
        assert_eq!(evaluate("20% of 50"), Some(10.0));
        assert_eq!(evaluate(" 7,5% de 200 "), Some(15.0));
    }

    #[test]
    fn rechaza_texto_y_expresiones_invalidas() {
        assert_eq!(evaluate("hola"), None);
        assert_eq!(evaluate("2 +"), None);
        assert_eq!(evaluate("2 + hola"), None);
        assert_eq!(evaluate("1 / 0"), None);
        assert_eq!(evaluate("sqrt(-1)"), None);
        assert_eq!(evaluate("2 + (3"), None);
        assert_eq!(evaluate("42"), None);
        assert_eq!(evaluate("   "), None);
        assert_eq!(evaluate("20% de"), None);
    }

    #[test]
    fn formatea_resultados_limpios() {
        assert_eq!(format_result(4.0), "4");
        assert_eq!(format_result(-0.0), "0");
        assert_eq!(format_result(0.1 + 0.2), "0.3");
        assert_eq!(format_result(2.5), "2.5");
        assert_eq!(format_result(1.0 / 3.0), "0.3333333333");
    }

    #[test]
    fn proveedor_devuelve_resultado_para_expresion() {
        let results = CalculatorProvider::new().query("  2 +  2 ", 5);
        assert_eq!(results.len(), 1);
        let result = &results[0];
        assert_eq!(result.kind, SearchKind::Calculator);
        assert_eq!(result.title, "4");
        assert!(result.subtitle.contains("2 + 2"));
        assert_eq!(result.launch, "4");
        assert!(result.score >= 1.0);
    }

    #[test]
    fn proveedor_ignora_consultas_no_matematicas_y_limite_cero() {
        let provider = CalculatorProvider::new();
        assert!(provider.query("configuracion", 5).is_empty());
        assert!(provider.query("2+2", 0).is_empty());
        assert!(provider.query("", 5).is_empty());
    }
}
