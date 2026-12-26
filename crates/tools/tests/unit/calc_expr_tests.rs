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
fn operadores_alternativos_de_multiplicacion_y_division() {
    assert_eq!(basic("2x3").unwrap(), 6.0);
    assert_eq!(basic("2 x 3").unwrap(), 6.0);
    assert_eq!(basic("2X3").unwrap(), 6.0);
    assert_eq!(basic("(2+3)x4").unwrap(), 20.0);
    assert_eq!(basic("2x(3+4)").unwrap(), 14.0);
    assert_eq!(basic("4×5").unwrap(), 20.0);
    assert_eq!(basic("10·2").unwrap(), 20.0);
    assert_eq!(basic("8÷2").unwrap(), 4.0);
    assert_eq!(basic("8:2").unwrap(), 4.0);
    assert_eq!(basic("5−2").unwrap(), 3.0);
    assert_eq!(basic("−2x3").unwrap(), -6.0);
    // Precedencia y signos se conservan con los operadores alternativos.
    assert_eq!(basic("-2x3").unwrap(), -6.0);
    assert_eq!(basic("2+3x4").unwrap(), 14.0);
    assert_eq!(basic("2×3−4").unwrap(), 2.0);
    assert_eq!(basic("1,5x2").unwrap(), 3.0);
    // `x` dentro de funciones y constantes sigue formando parte del identificador.
    assert_eq!(scientific("sqrt(16)x3", false).unwrap(), 12.0);
    assert_eq!(scientific("2x3^2", false).unwrap(), 18.0);
    assert_eq!(scientific("exp(0)x2", false).unwrap(), 2.0);
    assert!(matches!(basic("2x"), Err(ToolError::Invalid(_))));
    assert!(matches!(basic("x2"), Err(ToolError::Invalid(_))));
    assert!(matches!(basic("8:x"), Err(ToolError::Invalid(_))));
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
