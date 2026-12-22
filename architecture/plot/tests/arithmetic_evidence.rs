use conduit_core::*;
use conduit_plot::*;

const SOURCE: &str = "type Interval = {\n start: U64 in 0..=9\n end: U64 in 0..=9\n where .start <= .end\n}\nplot difference (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end - .start)\nplot quotient (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end / .start)\nplot overflow (\n >> interval: Interval <= 256B\n result: U64 >>\n) = (.end + 18446744073709551615)\n";

fn expanded(source: &str, plot: &str) -> ExpandedCanonicalPlot {
    let syntax = parse_syntax_document(source);
    let checked = check_syntax_document(&syntax, &StartupCatalog::new()).unwrap();
    expand_canonical_plot_for_authoring(&checked, plot, &ProfileCatalog::new())
        .unwrap()
        .expanded
}

fn record_input(program: &PortableExpressionProgram, start: u64, end: u64) -> Vec<u8> {
    let kind = StructuredInfoType::leaf(kind_id("value/u64")).unwrap();
    let scalar =
        |value: u64| StructuredInfoValue::leaf(kind.clone(), value.to_le_bytes().to_vec()).unwrap();
    StructuredInfoValue::record(
        program.input_type.clone(),
        vec![
            StructuredFieldValue::new("start", scalar(start)).unwrap(),
            StructuredFieldValue::new("end", scalar(end)).unwrap(),
        ],
    )
    .unwrap()
    .canonical_bytes()
    .unwrap()
}

#[test]
fn source_replay_confirms_proved_subtraction_and_a_retained_division_check() {
    let startup = StartupCatalog::new();
    let profiles = ProfileCatalog::new();
    for (plot, operation, disposition) in [
        (
            "difference",
            ArithmeticOperation::Subtract,
            ArithmeticDisposition::StaticallyEstablished,
        ),
        (
            "quotient",
            ArithmeticOperation::Divide,
            ArithmeticDisposition::CheckedAtPlay,
        ),
        (
            "overflow",
            ArithmeticOperation::Add,
            ArithmeticDisposition::CheckedAtPlay,
        ),
    ] {
        let expanded = expanded(SOURCE, plot);
        let [gear] = expanded.gears.as_slice() else {
            panic!("one exact expression Gear");
        };
        let evidence = ArithmeticEvidence::from_expanded(&expanded, &gear.gear_id).unwrap();
        let [site] = evidence.sites.as_slice() else {
            panic!("one arithmetic site");
        };
        assert_eq!((site.operation, site.disposition), (operation, disposition));
        evidence
            .verify(SOURCE, plot, &gear.gear_id, &startup, &profiles)
            .unwrap();

        let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
            panic!("portable expression");
        };
        let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
        let mut prepared = PreparedPortableExpressionEvaluator::new(&program).unwrap();
        let input = record_input(&program, 0, 7);
        if plot == "difference" {
            assert_eq!(prepared.evaluate(&input).unwrap(), 7u64.to_le_bytes());
        } else {
            assert!(prepared.evaluate(&input).is_err());
        }
    }
}

#[test]
fn foreign_source_forged_checks_and_invalid_expansion_refuse() {
    let expansion = expanded(SOURCE, "quotient");
    let gear = &expansion.gears[0].gear_id;
    let evidence = ArithmeticEvidence::from_expanded(&expansion, gear).unwrap();
    let startup = StartupCatalog::new();
    let profiles = ProfileCatalog::new();
    let verify = |evidence: &ArithmeticEvidence, source: &str, expected: &GearId| {
        evidence
            .verify(source, "quotient", expected, &startup, &profiles)
            .map(|_| ())
    };
    let mut forged = evidence.clone();
    forged.sites[0].disposition = ArithmeticDisposition::StaticallyEstablished;
    assert_eq!(
        verify(&forged, SOURCE, gear),
        Err(ArithmeticEvidenceRefusal::ClaimMismatch)
    );
    assert_eq!(
        verify(
            &evidence,
            &SOURCE.replace(".end / .start", ".end + .start"),
            gear
        ),
        Err(ArithmeticEvidenceRefusal::ClaimMismatch)
    );
    let mut foreign = evidence.clone();
    let other = GearId::from("foreign");
    foreign.gear_id = other;
    assert_eq!(
        verify(&foreign, SOURCE, gear),
        Err(ArithmeticEvidenceRefusal::ClaimMismatch)
    );

    let mut oversized = evidence.clone();
    oversized.sites.resize(513, evidence.sites[0]);
    assert_eq!(
        verify(&oversized, SOURCE, gear),
        Err(ArithmeticEvidenceRefusal::Capacity)
    );
    let mut malformed = expansion.clone();
    malformed.gears[0].configuration[0].value = ConfigurationValue::Text("00".into());
    assert_eq!(
        ArithmeticEvidence::from_expanded(&malformed, gear),
        Err(ArithmeticEvidenceRefusal::Expansion)
    );
}

#[test]
fn belief_prediction_is_inductive_over_the_exact_per_mille_state_domain() {
    let source = "plot belief/predict (\n >> probability: U16 in 0..=1000\n predicted: U16 >>\n) = ((1000 + 7 * .) / 10)\n";
    let verify = |source: &str| {
        let graph = expanded(source, "belief/predict");
        let gear = &graph.gears[0].gear_id;
        ArithmeticEvidence::from_expanded(&graph, gear)
            .unwrap()
            .verify(
                source,
                "belief/predict",
                gear,
                &StartupCatalog::new(),
                &ProfileCatalog::new(),
            )
            .unwrap()
    };
    let step = verify(source);
    let invariant = step.verify_u16_recurrence(400, 0..=1000).unwrap();
    assert_eq!(invariant.checked_states, 1001);
    assert_eq!(invariant.initial, 400);
    assert_eq!(invariant.domain, 0..=1000);
    assert_eq!(
        step.verify_u16_recurrence(1001, 0..=1000),
        Err(FiniteRecurrenceRefusal::InitialOutsideDomain { initial: 1001 })
    );
    assert_eq!(
        step.verify_u16_recurrence(400, 0..=u16::MAX),
        Err(FiniteRecurrenceRefusal::Capacity)
    );
    assert_eq!(
        step.verify_u16_recurrence(400, 0..=1001),
        Err(FiniteRecurrenceRefusal::TransitionRefused { state: 1001 })
    );
    let changed = verify(&source.replace("1000 + 7 * .", "2000 + 9 * ."));
    assert_eq!(
        changed.verify_u16_recurrence(400, 0..=1000),
        Err(FiniteRecurrenceRefusal::SuccessorOutsideDomain {
            state: 890,
            successor: 1001,
        })
    );
}

#[test]
fn fixed_collection_index_replays_against_the_checked_extent() {
    let source = "type Samples = {\n items: collection U32 = 3\n}\nplot tail (\n >> samples: Samples <= 256B\n sample: U32 >>\n) = (.items.2)\n";
    let plot = "tail";
    let graph = expanded(source, plot);
    let gear = &graph.gears[0];
    let evidence = ArithmeticEvidence::from_expanded(&graph, &gear.gear_id).unwrap();
    let [site] = evidence.collection_indices.as_slice() else {
        panic!("one fixed collection index");
    };
    assert_eq!((site.index, site.extent), (2, 3));

    let startup = StartupCatalog::new();
    let profiles = ProfileCatalog::new();
    evidence
        .verify(source, plot, &gear.gear_id, &startup, &profiles)
        .unwrap();
    let mut forged = evidence;
    forged.collection_indices[0].extent = 4;
    assert_eq!(
        forged
            .verify(source, plot, &gear.gear_id, &startup, &profiles)
            .unwrap_err(),
        ArithmeticEvidenceRefusal::ClaimMismatch
    );

    let shortened = source.replace("U32 = 3", "U32 = 2");
    let checked = check_syntax_document(&parse_syntax_document(&shortened), &startup).unwrap();
    let error = expand_canonical_plot_for_authoring(&checked, plot, &profiles).unwrap_err();
    assert!(
        error
            .message
            .contains("index is outside the exact collection"),
        "{error}"
    );

    let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!("portable expression");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let mut prepared = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let element = StructuredInfoType::leaf(kind_id("value/u32")).unwrap();
    let values = [4_u32, 9, 27]
        .into_iter()
        .map(|value| {
            StructuredInfoValue::leaf(element.clone(), value.to_le_bytes().to_vec()).unwrap()
        })
        .collect();
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("sample record");
    };
    let samples = StructuredInfoValue::collection(fields[0].value_type().clone(), values).unwrap();
    let payload = StructuredInfoValue::record(
        program.input_type.clone(),
        vec![StructuredFieldValue::new("items", samples).unwrap()],
    )
    .unwrap()
    .canonical_bytes()
    .unwrap();
    assert_eq!(prepared.evaluate(&payload).unwrap(), 27_u32.to_le_bytes());
    assert!(prepared.evaluate(&payload[..payload.len() - 4]).is_err());
}
