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
