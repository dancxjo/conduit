//! Source typing and carrier custody; runtime numerical admission is separate.
use conduit_core::*;
use conduit_plot::*;
use conduit_semantic_catalog::*;

fn compile(output: &str, body: &str) -> Result<ExpandedCanonicalPlot, String> {
    compile_typed("Frequency near 0.001Hz", output, body)
}

fn compile_typed(input: &str, output: &str, body: &str) -> Result<ExpandedCanonicalPlot, String> {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profile).unwrap();
    let source = format!("plot fold (\n >> value: {input}\n result: {output} >>\n) = ({body})\n");
    let syntax = parse_syntax_document(&source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked = check_syntax_document(&syntax, &startup).map_err(|e| format!("{e:?}"))?;
    expand_canonical_plot_for_authoring(&checked, "fold", &profile)
        .map(|authored| authored.expanded)
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn physical_body_retains_qualified_ports_and_requires_a_certified_host() {
    let mut identities = Vec::new();
    for output in ["Frequency near 0.2Hz", "Frequency near 0.01Hz"] {
        let expanded = compile(output, "(. + 10000000000000000Hz) - 10000000000000000Hz").unwrap();
        let gear = &expanded.gears[0];
        let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
            panic!("retained program")
        };
        let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
        let PortableExpressionOperation::QualifiedQuantity {
            input,
            output,
            physical_input,
            value,
        } = &program.root.operation
        else {
            panic!("qualified computation must retain its physical body")
        };
        assert_eq!(input.value_kind, gear.inputs[0].value_kind);
        assert_eq!(output.value_kind, gear.outputs[0].value_kind);
        for (location, expected) in [
            (FrontValueLocation::Input(port_id("input")), input),
            (FrontValueLocation::Output(port_id("output")), output),
        ] {
            let retained = gear
                .semantic_contract
                .value_contracts()
                .iter()
                .find(|entry| entry.location == location)
                .unwrap();
            assert_eq!(&retained.contract, expected);
        }
        assert_eq!(
            physical_input,
            &StructuredInfoType::leaf(kind_id(FREQUENCY_INFO_ID)).unwrap()
        );
        assert_eq!(&value.value_type, physical_input);
        assert_ne!(&program.input_type, physical_input);
        assert_ne!(&program.output_type, &value.value_type);
        assert!(PreparedPortableExpressionEvaluator::new(&program).is_err());
        let bytes = program.canonical_bytes().unwrap();
        assert_eq!(
            PortableExpressionProgram::from_canonical_bytes(&bytes).unwrap(),
            program
        );
        identities.push(gear.kind_id.clone());
        let mut downgraded = program.clone();
        downgraded.root.operation = PortableExpressionOperation::ValueContract {
            input: Some(input.clone()),
            output: Some(output.clone()),
            value: value.clone(),
        };
        assert!(
            downgraded.canonical_bytes().is_err(),
            "ordinary predicate wrapping cannot replace qualified computation"
        );

        let mut nested = program.clone();
        nested.root.operation = PortableExpressionOperation::ValueContract {
            input: Some(input.clone()),
            output: Some(output.clone()),
            value: Box::new(program.root.clone()),
        };
        assert!(nested.canonical_bytes().is_err());

        let mut retagged = program.clone();
        let PortableExpressionOperation::QualifiedQuantity { value, .. } =
            &mut retagged.root.operation
        else {
            unreachable!()
        };
        let PortableExpressionOperation::Binary { left, .. } = &mut value.operation else {
            unreachable!()
        };
        left.value_type = StructuredInfoType::leaf(kind_id(DISTANCE_INFO_ID)).unwrap();
        assert!(retagged.canonical_bytes().is_err());

        let mut wrong_carrier = program.clone();
        wrong_carrier.root.value_type = physical_input.clone();
        assert!(wrong_carrier.canonical_bytes().is_err());

        let mut forged = program.clone();
        let PortableExpressionOperation::QualifiedQuantity { physical_input, .. } =
            &mut forged.root.operation
        else {
            unreachable!()
        };
        *physical_input = StructuredInfoType::leaf(kind_id(DISTANCE_INFO_ID)).unwrap();
        assert!(forged.canonical_bytes().is_err());
    }
    assert_ne!(
        identities[0], identities[1],
        "consumer tolerance belongs to identity"
    );
}

#[test]
fn arithmetic_cannot_escape_qualification_or_change_physical_family() {
    for (output, body) in [
        ("Frequency", ". + 1Hz"),
        ("Distance near 0.2m", ". + 1Hz"),
        ("Frequency near 0.2Hz", ". + 1m"),
    ] {
        assert!(compile(output, body).is_err(), "{output}: {body}");
    }
}

#[test]
fn qualified_decoder_rechecks_literal_family_and_role() {
    let expanded = compile("Frequency near 0.2Hz", ". + 1Hz").unwrap();
    let ConfigurationValue::Text(encoded) = &expanded.gears[0].configuration[0].value else {
        panic!("retained program")
    };
    let mut program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let PortableExpressionOperation::QualifiedQuantity { value, .. } = &mut program.root.operation
    else {
        panic!("qualified body")
    };
    let PortableExpressionOperation::Binary { right, .. } = &mut value.operation else {
        panic!("addition")
    };
    right.operation = PortableExpressionOperation::Literal("1Hz".into());
    let valid = program.canonical_bytes().unwrap();
    let offset = valid.windows(3).rposition(|bytes| bytes == b"1Hz").unwrap();
    for forged in [b"1mm", b"10K", b"1kg", b"???"] {
        let mut bytes = valid.clone();
        bytes[offset..offset + 3].copy_from_slice(forged);
        assert!(
            PortableExpressionProgram::from_canonical_bytes(&bytes).is_err(),
            "{forged:?}"
        );
    }
}

#[test]
fn same_temperature_dimension_does_not_erase_point_and_delta_roles() {
    let point = "Temperature near TemperatureDelta(1, K)";
    let delta = "TemperatureDelta near TemperatureDelta(1, K)";
    for (source, other) in [(point, delta), (delta, point)] {
        let expanded = compile_typed(source, source, ".").unwrap();
        let ConfigurationValue::Text(encoded) = &expanded.gears[0].configuration[0].value else {
            panic!("retained identity")
        };
        let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
        let PortableExpressionOperation::ValueContract {
            input: Some(input),
            output: Some(output),
            ..
        } = program.root.operation
        else {
            panic!("qualified identity")
        };
        assert_eq!(input, output);
        let [ValueConstraint::NearQuantity {
            source_kind, limit, ..
        }] = input.constraints.as_slice()
        else {
            panic!("retained near qualification")
        };
        assert_eq!(limit.role(), QuantityRole::Delta);
        let expected = if source == point {
            TEMPERATURE_INFO_ID
        } else {
            BUILTIN_TEMPERATURE_DELTA_INFO_ID
        };
        assert_eq!(source_kind.as_str(), expected);
        assert!(compile_typed(source, other, ".").is_err());
        assert!(compile_typed(source, other, ". + 1K").is_err());
        assert!(compile_typed(source, "Temperature near 1K", ".").is_err());
    }
}

#[test]
fn a_carrier_cannot_invent_unary_quantity_negation_rejected_by_source() {
    let near = "Frequency near 0.001Hz";
    assert!(compile(near, "-(.)").is_err());
    let scaled = compile(near, ". * (-(2))").unwrap();
    let ConfigurationValue::Text(encoded) = &scaled.gears[0].configuration[0].value else {
        panic!("retained scaling")
    };
    let scaled = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    assert_eq!(
        PortableExpressionProgram::from_canonical_bytes(&scaled.canonical_bytes().unwrap())
            .unwrap(),
        scaled
    );
    let expanded = compile(near, ". + 1Hz").unwrap();
    let ConfigurationValue::Text(encoded) = &expanded.gears[0].configuration[0].value else {
        panic!("retained computation")
    };
    let mut program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let mut wire = program.canonical_bytes().unwrap();
    let PortableExpressionOperation::QualifiedQuantity { value, .. } = &mut program.root.operation
    else {
        panic!("qualified computation")
    };
    let PortableExpressionOperation::Binary { left, .. } = &value.operation else {
        panic!("addition")
    };
    // Keep the carrier and physical result Type intact. Replace the addition
    // with unary negation of its input, independently of the checked writer.
    let ty = left.value_type.canonical_bytes().unwrap();
    let mut input = (ty.len() as u64).to_le_bytes().to_vec();
    input.extend_from_slice(&ty);
    input.push(0);
    let pos = wire
        .windows(input.len())
        .rposition(|bytes| bytes == input)
        .unwrap();
    assert_eq!(&wire[pos - 3..pos - 1], &[4, 3]); // binary, add
    wire.truncate(pos - 3);
    wire.extend_from_slice(&[3, 1]); // unary, negate
    wire.extend_from_slice(&input);
    assert!(PortableExpressionProgram::from_canonical_bytes(&wire).is_err());
    value.operation = PortableExpressionOperation::Unary {
        operator: UnaryOperator::Negate,
        operand: left.clone(),
    };
    assert!(program.canonical_bytes().is_err());
}
