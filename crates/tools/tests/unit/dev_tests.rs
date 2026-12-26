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
fn json_se_formatea_con_indentacion_o_compacto() {
    let tool = JsonFormat;
    let out = text_of(
        &tool,
        ToolInput::new().with("json", r#"{"b":1,"a":[true,null]}"#),
    );
    assert_eq!(
        out,
        "{\n  \"a\": [\n    true,\n    null\n  ],\n  \"b\": 1\n}"
    );
    let compact = text_of(
        &tool,
        ToolInput::new()
            .with("json", r#"{"a": 1}"#)
            .with("indent", "0"),
    );
    assert_eq!(compact, r#"{"a":1}"#);
    let four = text_of(
        &tool,
        ToolInput::new()
            .with("json", r#"{"a":1}"#)
            .with("indent", "4"),
    );
    assert_eq!(four, "{\n    \"a\": 1\n}");
    assert!(matches!(
        run(&tool, ToolInput::new().with("json", "{malo")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new().with("json", "{}").with("indent", "9")
        ),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("json", "  ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn json_y_yaml_en_ambos_sentidos() {
    let yaml = text_of(
        &JsonToYaml,
        ToolInput::new().with("json", r#"{"name":"DUX","n":2}"#),
    );
    assert_eq!(yaml, "n: 2\nname: DUX");
    let json = text_of(
        &YamlToJson,
        ToolInput::new().with("yaml", "name: DUX\nitems:\n  - uno\n  - 2\n"),
    );
    let parsed: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["name"], "DUX");
    assert_eq!(parsed["items"][1], 2);
    assert!(matches!(
        run(&JsonToYaml, ToolInput::new().with("json", "[1,")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&YamlToJson, ToolInput::new().with("yaml", "a: [1, 2")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&YamlToJson, ToolInput::new().with("yaml", "  ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn yaml_con_claves_reservadas_y_anidado() {
    let yaml = text_of(
        &JsonToYaml,
        ToolInput::new().with(
            "json",
            r#"{"n":2,"name":"DUX","yes":"true","items":["uno",2]}"#,
        ),
    );
    // El estilo YAML 1.2 no cita claves como `n`, igual que la salida anterior.
    assert!(yaml.lines().any(|line| line == "n: 2"), "{yaml}");
    let roundtrip: Value =
        serde_json::from_str(&text_of(&YamlToJson, ToolInput::new().with("yaml", &yaml))).unwrap();
    assert_eq!(roundtrip["n"], 2);
    assert_eq!(roundtrip["yes"], "true");
    assert_eq!(roundtrip["items"][0], "uno");
    assert_eq!(roundtrip["items"][1], 2);
}

#[test]
fn json_a_csv_con_union_de_claves_y_escape() {
    let tool = JsonToCsv;
    let out = text_of(
        &tool,
        ToolInput::new().with(
            "json",
            r#"[{"a":"x,y","b":1},{"c":true,"a":"di \"hola\""}]"#,
        ),
    );
    assert_eq!(out, "a,b,c\n\"x,y\",1,\n\"di \"\"hola\"\"\",,true");
    let out = text_of(
        &tool,
        ToolInput::new().with("json", r#"[{"a":"línea\nnueva"}]"#),
    );
    assert_eq!(out, "a\n\"línea\nnueva\"");
    assert!(matches!(
        run(&tool, ToolInput::new().with("json", r#"{"a":1}"#)),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("json", r#"[{"a":{"b":1}}]"#)),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("json", "[]")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn csv_a_json_con_comillas_y_errores() {
    let tool = CsvToJson;
    let out = text_of(
        &tool,
        ToolInput::new().with("csv", "name,age\r\nAna,30\r\n\"Díaz, Luis\",\"25\"\r\n"),
    );
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 2);
    assert_eq!(parsed[0]["name"], "Ana");
    assert_eq!(parsed[0]["age"], "30");
    assert_eq!(parsed[1]["name"], "Díaz, Luis");

    let quoted = text_of(
        &tool,
        ToolInput::new().with("csv", "a,b\n\"con \"\"comillas\"\"\ny salto\",2"),
    );
    let parsed: Value = serde_json::from_str(&quoted).unwrap();
    assert_eq!(parsed[0]["a"], "con \"comillas\"\ny salto");
    assert_eq!(parsed[0]["b"], "2");

    // Fila corta: las columnas que faltan quedan vacías.
    let short = text_of(&tool, ToolInput::new().with("csv", "a,b\nuno"));
    let parsed: Value = serde_json::from_str(&short).unwrap();
    assert_eq!(parsed[0]["b"], "");
    assert!(matches!(
        run(&tool, ToolInput::new().with("csv", "a,b\n1,2,3")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("csv", "a,a\n1,2")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("csv", "a,b\n\"sin cerrar,2")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn csv_casos_raros_comillas_saltos_y_vacios() {
    let tool = CsvToJson;
    // Cabecera con coma entre comillas, campos vacíos y CR como salto de línea.
    let out = text_of(
        &tool,
        ToolInput::new().with(
            "csv",
            "\"nombre, completo\",edad,nota\r\"Ana\",30,\"\"\r\"Luis\",,\"x\"\"y\"",
        ),
    );
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 2);
    assert_eq!(parsed[0]["nombre, completo"], "Ana");
    assert_eq!(parsed[0]["nota"], "");
    assert_eq!(parsed[1]["edad"], "");
    assert_eq!(parsed[1]["nota"], "x\"y");

    // Líneas en blanco intermedias y campo entrecomillado que termina en salto.
    let out = text_of(
        &tool,
        ToolInput::new().with("csv", "a,b\n\n1,\"dos\n\"\n\n"),
    );
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed.as_array().unwrap().len(), 1);
    assert_eq!(parsed[0]["b"], "dos\n");
    assert_eq!(parsed[0]["a"], "1");

    // Cabecera con columna vacía, comilla sin cerrar y solo cabecera.
    assert!(matches!(
        run(&tool, ToolInput::new().with("csv", "a,\n1,2")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("csv", "a,b\n1,\"2")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("csv", "a,b\n1,2\"3")),
        Err(ToolError::Invalid(_))
    ));
    assert_eq!(text_of(&tool, ToolInput::new().with("csv", "a,b\n")), "[]");
}

#[test]
fn json_a_csv_tipos_nulos_y_roundtrip() {
    let out = text_of(
        &JsonToCsv,
        ToolInput::new().with(
            "json",
            r#"[{"b":1.5,"a":null,"c":false},{"a":"","c":"con,coma\ny salto"}]"#,
        ),
    );
    assert_eq!(out, "a,b,c\n,1.5,false\n,,\"con,coma\ny salto\"");
    let roundtrip: Value =
        serde_json::from_str(&text_of(&CsvToJson, ToolInput::new().with("csv", &out))).unwrap();
    assert_eq!(roundtrip[0]["a"], "");
    assert_eq!(roundtrip[0]["b"], "1.5");
    assert_eq!(roundtrip[0]["c"], "false");
    assert_eq!(roundtrip[1]["c"], "con,coma\ny salto");
}

#[test]
fn xml_se_formatea_y_valida() {
    let tool = XmlFormat;
    let out = text_of(
        &tool,
        ToolInput::new().with(
            "xml",
            r#"<?xml version="1.0"?><root><item id="1">uno</item><item>dos</item><vacio/></root>"#,
        ),
    );
    assert_eq!(
        out,
        "<?xml version=\"1.0\"?>\n<root>\n  <item id=\"1\">uno</item>\n  <item>dos</item>\n  <vacio/>\n</root>"
    );
    let out = text_of(
        &tool,
        ToolInput::new().with("xml", "<a><b>  texto  </b><!-- nota --></a>"),
    );
    assert_eq!(out, "<a>\n  <b>texto</b>\n  <!-- nota -->\n</a>");
    assert!(matches!(
        run(&tool, ToolInput::new().with("xml", "<a><b></a>")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("xml", "<a><b></b>")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("xml", "<a></a><b></b>")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("xml", "   ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn xml_con_cdata_entidades_y_texto_multilinea() {
    let tool = XmlFormat;
    let out = text_of(
        &tool,
        ToolInput::new().with(
            "xml",
            "<root a='1'><!-- c --><x><![CDATA[a < b]]></x><y>uno &amp; dos</y><z> línea1\nlínea2 </z><w>hola <b>mundo</b></w></root>",
        ),
    );
    assert_eq!(
        out,
        "<root a='1'>\n  <!-- c -->\n  <x>\n    <![CDATA[a < b]]>\n  </x>\n  <y>uno &amp; dos</y>\n  <z>\n    línea1\n    línea2\n  </z>\n  <w>\n    hola\n    <b>mundo</b>\n  </w>\n</root>"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("xml", "<a>texto</a>")),
        "<a>texto</a>"
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("xml", "<a></a>")),
        "<a></a>"
    );
    assert_eq!(
        text_of(
            &tool,
            ToolInput::new().with(
                "xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><r><n/></r>"
            )
        ),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<r>\n  <n/>\n</r>"
    );
    for invalid in [
        "<a>texto</a> fuera",
        "</a>",
        "<a><![CDATA[sin cerrar</a>",
        "<a><b></a></b>",
        "<a>texto",
        "<>",
    ] {
        assert!(
            matches!(
                run(&tool, ToolInput::new().with("xml", invalid)),
                Err(ToolError::Invalid(_))
            ),
            "debía fallar: {invalid}"
        );
    }
}

#[test]
fn base64_codifica_y_decodifica() {
    let encoded = text_of(&Base64Encode, ToolInput::new().with("text", "Hola DUX"));
    assert_eq!(encoded, "SG9sYSBEVVg=");
    let unicode = text_of(&Base64Encode, ToolInput::new().with("text", "ñ"));
    assert_eq!(unicode, "w7E=");
    assert_eq!(
        text_of(&Base64Decode, ToolInput::new().with("text", "SG9sYSBEVVg=")),
        "Hola DUX"
    );
    assert_eq!(
        text_of(
            &Base64Decode,
            ToolInput::new().with("text", "SG9s\nYSBEVVg=")
        ),
        "Hola DUX"
    );
    assert!(matches!(
        run(&Base64Decode, ToolInput::new().with("text", "***")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Base64Decode, ToolInput::new().with("text", "/w==")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&Base64Encode, ToolInput::new().with("text", "  ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn uuid_v4_cantidad_y_mayusculas() {
    let tool = UuidGenerate;
    let out = text_of(&tool, ToolInput::new().with("count", "5"));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 5);
    let mut unique = BTreeSet::new();
    for line in &lines {
        assert_eq!(line.len(), 36);
        let parts: Vec<&str> = line.split('-').collect();
        assert_eq!(
            parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        assert!(line.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-'));
        assert_eq!(parts[2].chars().next(), Some('4'));
        assert!(matches!(
            parts[3].chars().next(),
            Some('8' | '9' | 'a' | 'b')
        ));
        unique.insert(line.to_string());
    }
    assert_eq!(unique.len(), 5);

    let upper = text_of(&tool, ToolInput::new().with("uppercase", "true"));
    assert_eq!(upper, upper.to_uppercase());
    assert!(matches!(
        run(&tool, ToolInput::new().with("count", "0")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("count", "101")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("count", "dos")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn sha1_y_sha256_de_texto() {
    let sha1 = Sha1Tool;
    let sha256 = Sha256Tool;
    assert_eq!(
        text_of(&sha1, ToolInput::new().with("text", "abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        text_of(
            &sha1,
            ToolInput::new().with("text", "The quick brown fox jumps over the lazy dog")
        ),
        "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
    );
    assert_eq!(
        text_of(&sha256, ToolInput::new().with("text", "abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        text_of(
            &sha256,
            ToolInput::new().with("text", "The quick brown fox jumps over the lazy dog")
        ),
        "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
    );
    assert!(matches!(
        run(&sha1, ToolInput::new().with("text", "  ")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn color_hex_rgb_y_hsl() {
    let tool = ColorConvert;
    let expected = format!(
        "{}: #3B82F6\n{}: rgb(59, 130, 246)\n{}: hsl(217, 91%, 60%)",
        es("tools.dev.color.convert.out.hex"),
        es("tools.dev.color.convert.out.rgb"),
        es("tools.dev.color.convert.out.hsl"),
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("color", "#3b82f6")),
        expected
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("color", " rgb(59, 130, 246) ")),
        expected
    );
    assert_eq!(
        text_of(&tool, ToolInput::new().with("color", "#fff")),
        format!(
            "{}: #FFFFFF\n{}: rgb(255, 255, 255)\n{}: hsl(0, 0%, 100%)",
            es("tools.dev.color.convert.out.hex"),
            es("tools.dev.color.convert.out.rgb"),
            es("tools.dev.color.convert.out.hsl"),
        )
    );
    // HSL redondeado: el azul resultante puede variar un punto por redondeo.
    let from_hsl = text_of(&tool, ToolInput::new().with("color", "hsl(217, 91%, 60%)"));
    assert!(
        from_hsl.contains("rgb(60, 131, 246)") || from_hsl.contains("rgb(59, 130, 246)"),
        "{from_hsl}"
    );
    assert!(matches!(
        run(&tool, ToolInput::new().with("color", "#12345")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("color", "rgb(300,0,0)")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("color", "hsl(217, 91, 60)")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn color_exporta_vista_con_formato_y_valores() {
    let out = run(&ColorConvert, ToolInput::new().with("color", "#3b82f6")).unwrap();
    let expected = format!(
        "{}: #3B82F6\n{}: rgb(59, 130, 246)\n{}: hsl(217, 91%, 60%)",
        es("tools.dev.color.convert.out.hex"),
        es("tools.dev.color.convert.out.rgb"),
        es("tools.dev.color.convert.out.hsl"),
    );
    assert_eq!(out.text.as_deref(), Some(expected.as_str()));
    assert_eq!(
        out.view,
        Some(ResultView::Color(ColorView {
            red: 59,
            green: 130,
            blue: 246,
            hex: "#3B82F6".into(),
            rgb: "rgb(59, 130, 246)".into(),
            hsl: Some("hsl(217, 91%, 60%)".into()),
            extra: Vec::new(),
        }))
    );

    let white = run(&ColorConvert, ToolInput::new().with("color", "#fff")).unwrap();
    match white.view {
        Some(ResultView::Color(view)) => {
            assert_eq!((view.red, view.green, view.blue), (255, 255, 255));
            assert_eq!(view.hex, "#FFFFFF");
            assert_eq!(view.rgb, "rgb(255, 255, 255)");
            assert_eq!(view.hsl.as_deref(), Some("hsl(0, 0%, 100%)"));
        }
        other => panic!("vista inesperada: {other:?}"),
    }
    assert!(
        run(&ColorConvert, ToolInput::new().with("color", "#12345"))
            .unwrap_err()
            .to_string()
            .contains("color no válido")
    );
}

#[test]
fn qr_genera_svg_y_valida_entrada() {
    let tool = QrGenerate;
    let svg = text_of(&tool, ToolInput::new().with("text", "https://dux.local"));
    assert!(svg.contains("<svg"), "{svg:.80}");
    assert!(svg.contains("</svg>"));
    assert!(svg.contains("width=") && svg.contains("height="));
    let high = text_of(
        &tool,
        ToolInput::new()
            .with("text", "https://dux.local")
            .with("level", "h"),
    );
    assert_ne!(svg, high);
    assert!(matches!(
        run(&tool, ToolInput::new().with("text", "   ")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(
            &tool,
            ToolInput::new().with("text", "hola").with("level", "z")
        ),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn codigo_de_barras_code128_en_svg() {
    let tool = BarcodeGenerate;
    let svg = text_of(&tool, ToolInput::new().with("text", "DUX-2026"));
    assert!(svg.starts_with("<svg"));
    assert!(svg.ends_with("</svg>"));
    // Inicio + 8 datos + control + parada = 11 símbolos: 10*3 barras + 4 de la parada.
    assert_eq!(svg.matches("<rect x=").count(), 34);
    // 123 módulos de código + 10 de margen a cada lado.
    assert!(svg.contains("viewBox=\"0 0 143 60\""), "{svg}");
    assert!(svg.contains("width=\"286\" height=\"120\""), "{svg}");
    let other = text_of(&tool, ToolInput::new().with("text", "DUX-2027"));
    assert_ne!(svg, other);
    assert!(matches!(
        run(&tool, ToolInput::new().with("text", "")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        run(&tool, ToolInput::new().with("text", "niño")),
        Err(ToolError::Invalid(_))
    ));
}
