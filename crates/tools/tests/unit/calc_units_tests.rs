use super::*;
use crate::SimpleContext;
use dux_contracts::result::ResultView;

fn run(tool: &dyn Tool, input: ToolInput) -> Result<ToolOutput, ToolError> {
    let ctx = SimpleContext::new(std::env::temp_dir());
    tool.run(&input, &ctx)
}

fn text_of(tool: &dyn Tool, input: ToolInput) -> String {
    run(tool, input).unwrap().text.unwrap()
}

fn es(key: &str) -> String {
    dux_core::i18n::translate("es", key)
}

/// Comprueba que cada tabla tenga una opción por unidad y en el mismo orden.
fn assert_choices(choices: &[Choice], units: &[Unit]) {
    assert_eq!(choices.len(), units.len());
    for (choice, unit) in choices.iter().zip(units) {
        assert_eq!(choice.value, unit.value);
    }
}

#[test]
fn tablas_de_unidades_coherentes() {
    assert_choices(WEIGHT_CHOICES, WEIGHT_UNITS);
    assert_choices(LENGTH_CHOICES, LENGTH_UNITS);
    assert_choices(SPEED_CHOICES, SPEED_UNITS);
    assert_choices(FREQUENCY_CHOICES, FREQUENCY_UNITS);
    assert_choices(ENERGY_CHOICES, ENERGY_UNITS);
    assert_eq!(STORAGE_CHOICES.len(), STORAGE_UNITS.len());
    assert_eq!(GENERAL_UNIT_CHOICES.len(), 23);
}

#[test]
fn temperatura() {
    let tool = Temperature;
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "0")
                .with("from", "c")
                .with("to", "f")
        ),
        "32 °F"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "100")
                .with("from", "c")
                .with("to", "k")
        ),
        "373.15 K"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "-40")
                .with("from", "f")
                .with("to", "c")
        ),
        "-40 °C"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "300")
                .with("from", "k")
                .with("to", "c")
        ),
        "26.85 °C"
    );
    // Valores por defecto: C a F.
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "25")),
        "77 °F"
    );
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("value", "10")
                .with("from", "x")
                .with("to", "c")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("value", "")
                .with("from", "c")
                .with("to", "f")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn peso_longitud_velocidad_frecuencia_y_energia() {
    let weight = Weight;
    assert_eq!(
        text_of(
            &weight,
            ToolInput::new()
                .with("value", "1")
                .with("from", "kg")
                .with("to", "g")
        ),
        "1000 g"
    );
    assert_eq!(
        text_of(
            &weight,
            ToolInput::new()
                .with("value", "1")
                .with("from", "lb")
                .with("to", "kg")
        ),
        "0.45359237 kg"
    );
    assert_eq!(
        text_of(
            &weight,
            ToolInput::new()
                .with("value", "16")
                .with("from", "oz")
                .with("to", "lb")
        ),
        "1 lb"
    );
    assert_eq!(
        text_of(
            &weight,
            ToolInput::new()
                .with("value", "1")
                .with("from", "kg")
                .with("to", "t")
        ),
        "0.001 t"
    );
    assert!(matches!(
        run(
            &weight,
            ToolInput::new()
                .with("value", "1")
                .with("from", "kg")
                .with("to", "km")
        ),
        Err(ToolError::Invalid(_))
    ));

    let length = Length;
    assert_eq!(
        text_of(
            &length,
            ToolInput::new()
                .with("value", "1")
                .with("from", "km")
                .with("to", "m")
        ),
        "1000 m"
    );
    assert_eq!(
        text_of(
            &length,
            ToolInput::new()
                .with("value", "1")
                .with("from", "in")
                .with("to", "cm")
        ),
        "2.54 cm"
    );
    assert_eq!(
        text_of(
            &length,
            ToolInput::new()
                .with("value", "1")
                .with("from", "mi")
                .with("to", "km")
        ),
        "1.609344 km"
    );
    assert_eq!(
        text_of(
            &length,
            ToolInput::new()
                .with("value", "3")
                .with("from", "ft")
                .with("to", "yd")
        ),
        "1 yd"
    );

    let speed = Speed;
    assert_eq!(
        text_of(
            &speed,
            ToolInput::new()
                .with("value", "36")
                .with("from", "kmh")
                .with("to", "mps")
        ),
        "10 m/s"
    );
    assert_eq!(
        text_of(
            &speed,
            ToolInput::new()
                .with("value", "1")
                .with("from", "kn")
                .with("to", "kmh")
        ),
        "1.852 km/h"
    );
    assert_eq!(
        text_of(
            &speed,
            ToolInput::new()
                .with("value", "60")
                .with("from", "mph")
                .with("to", "kmh")
        ),
        "96.56064 km/h"
    );

    let frequency = Frequency;
    assert_eq!(
        text_of(
            &frequency,
            ToolInput::new()
                .with("value", "2.5")
                .with("from", "ghz")
                .with("to", "mhz")
        ),
        "2500 MHz"
    );
    assert_eq!(
        text_of(
            &frequency,
            ToolInput::new()
                .with("value", "1")
                .with("from", "khz")
                .with("to", "hz")
        ),
        "1000 Hz"
    );
    assert!(matches!(
        run(
            &frequency,
            ToolInput::new()
                .with("value", "1")
                .with("from", "hz")
                .with("to", "kg")
        ),
        Err(ToolError::Invalid(_))
    ));

    let energy = Energy;
    assert_eq!(
        text_of(
            &energy,
            ToolInput::new()
                .with("value", "1")
                .with("from", "kcal")
                .with("to", "kj")
        ),
        "4.184 kJ"
    );
    assert_eq!(
        text_of(
            &energy,
            ToolInput::new()
                .with("value", "1")
                .with("from", "kwh")
                .with("to", "wh")
        ),
        "1000 Wh"
    );
    assert_eq!(
        text_of(
            &energy,
            ToolInput::new()
                .with("value", "1000")
                .with("from", "cal")
                .with("to", "kcal")
        ),
        "1 kcal"
    );
    assert_eq!(
        text_of(
            &energy,
            ToolInput::new()
                .with("value", "1")
                .with("from", "j")
                .with("to", "j")
        ),
        "1 J"
    );
}

#[test]
fn almacenamiento_con_base_1024_y_1000() {
    let tool = Storage;
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "1")
                .with("from", "mb")
                .with("to", "kb")
                .with("base", "1024")
        ),
        "1024 KB"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "1")
                .with("from", "mb")
                .with("to", "kb")
                .with("base", "1000")
        ),
        "1000 KB"
    );
    // Por defecto: MB a GB en base 1024.
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "2048")),
        "2 GB"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("value", "1")
                .with("from", "tb")
                .with("to", "b")
        ),
        "1099511627776 B"
    );
    assert!(matches!(
        run(
            &tool,
            ToolInput::new().with("value", "1").with("base", "2048")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("value", "1")
                .with("from", "gb")
                .with("to", "px")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn conversor_general_por_categorias() {
    let tool = UnitConvert;
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("category", "length")
                .with("value", "1")
                .with("from", "km")
                .with("to", "m")
        ),
        "1000 m"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("category", "weight")
                .with("value", "1")
                .with("from", "kg")
                .with("to", "g")
        ),
        "1000 g"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("category", "speed")
                .with("value", "36")
                .with("from", "kmh")
                .with("to", "mps")
        ),
        "10 m/s"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new()
                .with("category", "storage")
                .with("value", "1")
                .with("from", "gb")
                .with("to", "mb")
        ),
        "1024 MB"
    );
    // Por defecto: longitud, m a cm.
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "2")),
        "200 cm"
    );
    let error = run(
        &tool,
        ToolInput::new()
            .with("category", "weight")
            .with("value", "1")
            .with("from", "kg")
            .with("to", "km"),
    )
    .unwrap_err();
    assert!(matches!(&error, ToolError::Invalid(message) if message.contains("no pertenece")));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("category", "storage")
                .with("value", "1")
                .with("from", "gb")
                .with("to", "kg")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new()
                .with("category", "energia")
                .with("value", "1")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn numeros_romanos_en_ambos_sentidos() {
    let tool = Roman;
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "2026")),
        "MMXXVI"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "MMXXVI")),
        "2026"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", " mmxxvi ")),
        "2026"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "3999")),
        "MMMCMXCIX"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "MCMXCIV")),
        "1994"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("value", "1994")),
        "MCMXCIV"
    );
    assert_eq!(text_of(&tool, ToolInput::new().with("value", "4")), "IV");
    for invalid in ["0", "4000", "-5", "IIII", "IC", "VX", "ABC", "12.5"] {
        assert!(
            matches!(
                run(&tool, ToolInput::new().with("value", invalid)),
                Err(ToolError::Invalid(_))
            ),
            "debía fallar: {invalid}"
        );
    }
    assert!(matches!(
        run(&tool, ToolInput::new().with("value", "  ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn vistas_de_conversores_y_romano() {
    // Conversor lineal: grupo clave/valor con entrada y resultado en monoespaciada.
    let weight = run(
        &Weight,
        ToolInput::new()
            .with("value", "1")
            .with("from", "kg")
            .with("to", "g"),
    )
    .unwrap();
    assert_eq!(weight.text.as_deref(), Some("1000 g"));
    let Some(ResultView::KeyValues(kv)) = &weight.view else {
        panic!("calc.weight debe devolver KeyValues");
    };
    assert_eq!(kv.groups.len(), 1);
    let rows = &kv.groups[0].rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].key, es("tools.calc.weight.field.value"));
    assert_eq!(rows[0].value, "1 kg");
    assert!(rows[0].mono);
    assert_eq!(rows[1].key, es("tools.calc.out.result"));
    assert_eq!(rows[1].value, "1000 g");
    assert!(rows[1].mono);

    // Temperatura: la unidad de origen y la de destino se conservan en cada fila.
    let temperature = run(
        &Temperature,
        ToolInput::new()
            .with("value", "0")
            .with("from", "c")
            .with("to", "f"),
    )
    .unwrap();
    assert_eq!(temperature.text.as_deref(), Some("32 °F"));
    let Some(ResultView::KeyValues(kv)) = &temperature.view else {
        panic!("calc.temperature debe devolver KeyValues");
    };
    let rows = &kv.groups[0].rows;
    assert_eq!(rows[0].value, "0 °C");
    assert_eq!(rows[1].value, "32 °F");
    assert!(rows.iter().all(|row| row.mono));

    // Almacenamiento: valor y resultado con sus símbolos.
    let storage = run(
        &Storage,
        ToolInput::new()
            .with("value", "1")
            .with("from", "mb")
            .with("to", "kb"),
    )
    .unwrap();
    assert_eq!(storage.text.as_deref(), Some("1024 KB"));
    let Some(ResultView::KeyValues(kv)) = &storage.view else {
        panic!("calc.storage debe devolver KeyValues");
    };
    assert_eq!(kv.groups[0].rows[0].value, "1 MB");
    assert_eq!(kv.groups[0].rows[1].value, "1024 KB");

    // Conversor general: longitud y almacenamiento comparten vista clave/valor.
    let length = run(
        &UnitConvert,
        ToolInput::new()
            .with("category", "length")
            .with("value", "1")
            .with("from", "km")
            .with("to", "m"),
    )
    .unwrap();
    assert_eq!(length.text.as_deref(), Some("1000 m"));
    let Some(ResultView::KeyValues(kv)) = &length.view else {
        panic!("calc.unit_convert debe devolver KeyValues");
    };
    assert_eq!(
        kv.groups[0].rows[0].key,
        es("tools.calc.unit_convert.field.value")
    );
    assert_eq!(kv.groups[0].rows[0].value, "1 km");
    assert_eq!(kv.groups[0].rows[1].key, es("tools.calc.out.result"));
    assert_eq!(kv.groups[0].rows[1].value, "1000 m");
    let data = run(
        &UnitConvert,
        ToolInput::new()
            .with("category", "storage")
            .with("value", "1")
            .with("from", "gb")
            .with("to", "mb"),
    )
    .unwrap();
    assert_eq!(data.text.as_deref(), Some("1024 MB"));
    let Some(ResultView::KeyValues(kv)) = &data.view else {
        panic!("calc.unit_convert debe devolver KeyValues");
    };
    assert_eq!(kv.groups[0].rows[0].value, "1 GB");
    assert_eq!(kv.groups[0].rows[1].value, "1024 MB");

    // Números romanos: una fila mono con la etiqueta según el sentido de la conversión.
    let to_roman = run(&Roman, ToolInput::new().with("value", "2026")).unwrap();
    assert_eq!(to_roman.text.as_deref(), Some("MMXXVI"));
    let Some(ResultView::KeyValues(kv)) = &to_roman.view else {
        panic!("calc.roman debe devolver KeyValues");
    };
    assert_eq!(kv.groups.len(), 1);
    assert_eq!(kv.groups[0].rows.len(), 1);
    assert_eq!(kv.groups[0].rows[0].key, es("tools.calc.roman.out.roman"));
    assert_eq!(kv.groups[0].rows[0].value, "MMXXVI");
    assert!(kv.groups[0].rows[0].mono);
    let to_arabic = run(&Roman, ToolInput::new().with("value", "MMXXVI")).unwrap();
    assert_eq!(to_arabic.text.as_deref(), Some("2026"));
    let Some(ResultView::KeyValues(kv)) = &to_arabic.view else {
        panic!("calc.roman debe devolver KeyValues");
    };
    assert_eq!(kv.groups[0].rows.len(), 1);
    assert_eq!(kv.groups[0].rows[0].key, es("tools.calc.roman.out.arabic"));
    assert_eq!(kv.groups[0].rows[0].value, "2026");
    assert!(kv.groups[0].rows[0].mono);
}
