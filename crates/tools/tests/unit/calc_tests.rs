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
    assert!(matches!(&error, ToolError::Invalid(message) if message.contains("división por cero")));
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
