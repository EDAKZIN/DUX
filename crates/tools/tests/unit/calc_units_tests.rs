use super::*;
use crate::SimpleContext;
use dux_contracts::result::{ResultView, StatItem};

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

/// Extrae el héroe de una vista Stats de un solo conversor.
fn hero_of<'a>(output: &'a ToolOutput, id: &str) -> &'a StatItem {
    let Some(ResultView::Stats(stats)) = &output.view else {
        panic!("{id} debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 1, "{id}");
    assert!(stats.items[0].hero, "{id}");
    assert_eq!(stats.items[0].label, es("tools.calc.out.result"), "{id}");
    &stats.items[0]
}

#[test]
fn vistas_de_conversores_y_romano() {
    // Conversor lineal: héroe con el resultado y su unidad; detalle con el valor de entrada.
    let weight = run(
        &Weight,
        ToolInput::new()
            .with("value", "1")
            .with("from", "kg")
            .with("to", "g"),
    )
    .unwrap();
    assert_eq!(weight.text.as_deref(), Some("1000 g"));
    let hero = hero_of(&weight, "calc.weight");
    assert_eq!(hero.value, "1000");
    assert_eq!(hero.unit.as_deref(), Some("g"));
    assert_eq!(hero.detail.as_deref(), Some("Valor: 1 kg"));

    // Temperatura: la unidad de destino va aparte y el detalle conserva la de origen.
    let temperature = run(
        &Temperature,
        ToolInput::new()
            .with("value", "0")
            .with("from", "c")
            .with("to", "f"),
    )
    .unwrap();
    assert_eq!(temperature.text.as_deref(), Some("32 °F"));
    let hero = hero_of(&temperature, "calc.temperature");
    assert_eq!(hero.value, "32");
    assert_eq!(hero.unit.as_deref(), Some("°F"));
    assert_eq!(hero.detail.as_deref(), Some("Valor: 0 °C"));

    // Almacenamiento: el detalle añade la base numérica usada.
    let storage = run(
        &Storage,
        ToolInput::new()
            .with("value", "1")
            .with("from", "mb")
            .with("to", "kb"),
    )
    .unwrap();
    assert_eq!(storage.text.as_deref(), Some("1024 KB"));
    let hero = hero_of(&storage, "calc.storage");
    assert_eq!(hero.value, "1024");
    assert_eq!(hero.unit.as_deref(), Some("KB"));
    let expected_storage = format!(
        "{}: 1 MB · {}: {}",
        es("tools.calc.storage.field.value"),
        es("tools.calc.storage.field.base"),
        es("tools.calc.storage.opt.1024")
    );
    assert_eq!(hero.detail.as_deref(), Some(expected_storage.as_str()));

    // Conversor general: longitud y almacenamiento añaden la categoría al detalle.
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
    let hero = hero_of(&length, "calc.unit_convert");
    assert_eq!(hero.value, "1000");
    assert_eq!(hero.unit.as_deref(), Some("m"));
    let expected_length = format!(
        "{}: 1 km · {}: {}",
        es("tools.calc.unit_convert.field.value"),
        es("tools.calc.unit_convert.field.category"),
        es("tools.calc.unit_convert.opt.length")
    );
    assert_eq!(hero.detail.as_deref(), Some(expected_length.as_str()));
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
    let hero = hero_of(&data, "calc.unit_convert");
    assert_eq!(hero.value, "1024");
    assert_eq!(hero.unit.as_deref(), Some("MB"));
    let expected_data = format!(
        "{}: 1 GB · {}: {}",
        es("tools.calc.unit_convert.field.value"),
        es("tools.calc.unit_convert.field.category"),
        es("tools.calc.unit_convert.opt.storage")
    );
    assert_eq!(hero.detail.as_deref(), Some(expected_data.as_str()));

    // Números romanos: héroe con el resultado y detalle con la conversión completa.
    let to_roman = run(&Roman, ToolInput::new().with("value", "2026")).unwrap();
    assert_eq!(to_roman.text.as_deref(), Some("MMXXVI"));
    let Some(ResultView::Stats(stats)) = &to_roman.view else {
        panic!("calc.roman debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 1);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.roman.out.roman"));
    assert_eq!(stats.items[0].value, "MMXXVI");
    assert_eq!(stats.items[0].detail.as_deref(), Some("2026 → MMXXVI"));
    let to_arabic = run(&Roman, ToolInput::new().with("value", "MMXXVI")).unwrap();
    assert_eq!(to_arabic.text.as_deref(), Some("2026"));
    let Some(ResultView::Stats(stats)) = &to_arabic.view else {
        panic!("calc.roman debe devolver Stats");
    };
    assert_eq!(stats.items.len(), 1);
    assert!(stats.items[0].hero);
    assert_eq!(stats.items[0].label, es("tools.calc.roman.out.arabic"));
    assert_eq!(stats.items[0].value, "2026");
    // El detalle muestra la conversión completa.
    assert_eq!(stats.items[0].detail.as_deref(), Some("MMXXVI → 2026"));
    // En minúsculas el detalle normaliza el romano a mayúsculas.
    let lowercase = run(&Roman, ToolInput::new().with("value", " mmxxvi ")).unwrap();
    let Some(ResultView::Stats(stats)) = &lowercase.view else {
        panic!("calc.roman debe devolver Stats");
    };
    assert_eq!(stats.items[0].detail.as_deref(), Some("MMXXVI → 2026"));
}
