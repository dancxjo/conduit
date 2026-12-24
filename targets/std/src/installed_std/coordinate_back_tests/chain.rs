//! Only the degree consumer's selected Back changes between the two Plans.
use super::*;
use crate::numerical_host::near_step::enclosed::{requirements, EnclosedConsumer};

fn prepare_chain(exact: bool) -> (StdHost, Plan) {
    let source = format!(
        r#"plot quarter (
 >> trigger: MathematicalValue
 result: Quantity >>
) = (0.25turn)

plot chain (
 >> trigger: MathematicalValue
 degrees: QuantityCoordinateEvidence <= 131500B >>
 radians: QuantityCoordinateEvidence <= 131500B >>
 turns: QuantityCoordinateEvidence <= 131500B >>
 degree-proof: NearQuantity <= {near}B >>
 radian-proof: EnclosedNearQuantity <= 131072B >>
 first-refusal: conduit/terminal-info@1 <= 34B >>
 second-refusal: conduit/terminal-info@1 <= 34B >>
 sine-refusal: conduit/terminal-info@1 <= 34B >>
 answer: MathematicalValue <= {answer}B >>
) {{
 original: quarter
 first: math/coordinates(request={{unit:°}})
 second: math/coordinates-mathematical(request={{unit:rad}})
 sine: math/sin-mathematical(request={{unit:rad}})
 compare: math/near(limit=0.01°)
 project: math/near-enclosed(limit=0.000001rad)
 trigger >> original.trigger
 original.result >> first.value
 first.result >> second.value
 first.result >> compare.value
 second.result >> sine.value
 second.result >> project.value
 first.evidence >> degrees
 second.evidence >> radians
 sine.evidence >> turns
 first.evidence! >> first-refusal
 second.evidence! >> second-refusal
 sine.evidence! >> sine-refusal
 sine.result >> answer
 compare.result >> degree-proof
 project.result >> radian-proof
}}
"#,
        near = NUMERICAL_NEAR_MAX_BYTES,
        answer = MATHEMATICAL_VALUE_MAX_ENCODED_BYTES
    );
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profile).unwrap();
    let syntax = parse_syntax_document(&source);
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "chain", &profile).unwrap();
    let mut host = StdHost::new();
    host.prepare_source_expression_realizations(&authored.expanded, &checked, &startup)
        .unwrap();
    host.prepare_numerical_realizations(&authored.expanded)
        .unwrap();
    let hosts = [host.advertisement().clone()];
    let mut placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let profile = if exact {
        "std/quantity-near-exact-rational@1"
    } else {
        "std/quantity-near-binary32-single-round@1"
    };
    let choices = &hosts[0].capabilities;
    let selected = choices
        .iter()
        .find(|o| o.implementation.execution_profile_id.as_str() == profile)
        .unwrap();
    let choice = placements
        .by_gear
        .values_mut()
        .find(|p| {
            choices.iter().any(|o| {
                o.capability_id == p.capability_id && o.kind_id.as_str() == NUMERICAL_NEAR_KIND
            })
        })
        .unwrap();
    choice.capability_id = selected.capability_id.clone();
    let boundaries = [
        ("trigger", 4096),
        ("first-refusal", TERMINAL_INFO_ENCODED_LEN as u32),
        ("second-refusal", TERMINAL_INFO_ENCODED_LEN as u32),
        ("sine-refusal", TERMINAL_INFO_ENCODED_LEN as u32),
        ("degrees", QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES),
        ("radians", QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES),
        ("turns", QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES),
        ("answer", MATHEMATICAL_VALUE_MAX_ENCODED_BYTES as u32),
        ("degree-proof", NUMERICAL_NEAR_MAX_BYTES),
        ("radian-proof", MATHEMATICAL_NEAR_EVIDENCE_MAX_BYTES as u32),
    ]
    .into_iter()
    .map(|(name, byte_capacity)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction: if name == "trigger" {
                    PortDirection::Input
                } else {
                    PortDirection::Output
                },
                front_port_id: name.into(),
                track: if name.ends_with("-refusal") {
                    ConnectionTrack::AbnormalTerminal
                } else {
                    ConnectionTrack::Payload
                },
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let limits = authored
        .expanded
        .connections
        .iter()
        .map(|c| {
            let sink = authored
                .expanded
                .gears
                .iter()
                .find(|g| g.gear_id == c.sink_gear_id)
                .unwrap();
            let byte_capacity = sink
                .checked_front()
                .value_contract(&FrontValueLocation::Input(c.sink_port_id.clone()))
                .unwrap()
                .maximum_bytes;
            (
                (
                    c.source_gear_id.clone(),
                    c.source_port_id.clone(),
                    c.sink_gear_id.clone(),
                    c.sink_port_id.clone(),
                ),
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from(LOCAL_BASE_IMPLEMENTATION_ID)],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(plan.source_document_id, syntax.source_document_id());
    let gears = &plan.fragments[0].placements;
    assert_eq!(gears.len(), 6);
    assert!(gears
        .iter()
        .any(|g| g.execution_profile_id.as_str() == profile));
    let sine = gears
        .iter()
        .find(|g| g.kind_id.as_str() == MATHEMATICAL_SINE_KIND)
        .unwrap();
    assert!(admitted(sine).is_ok());
    let mut stale = sine.clone();
    stale.artifact_id = "test/stale-sine".into();
    assert!(admitted(&stale).is_err());
    let mut mismatch = sine.clone();
    mismatch.configuration = gears
        .iter()
        .find(|g| g.kind_id.as_str() == QUANTITY_COORDINATES_KIND)
        .unwrap()
        .configuration
        .clone();
    assert!(admitted(&mismatch).is_err());
    (host, plan)
}

struct Deliveries<'a>(Vec<crate::ExternalForeDelivery>, &'a PlanFragment);
impl crate::ExternalForeOutputAdapter for Deliveries<'_> {
    fn deliver(&mut self, _: crate::ExternalForeDelivery) -> Result<(), String> {
        Err("this proof requires actual committed Fore evidence".into())
    }
    fn deliver_committed(
        &mut self,
        committed: crate::CommittedForeValue<'_>,
        value: crate::ExternalForeDelivery,
    ) -> Result<(), String> {
        let scope = committed.scope();
        assert_eq!(scope.fragment.plan_id, self.1.plan_id);
        assert_eq!(scope.fragment.fragment_id, self.1.fragment_id);
        assert_eq!(scope.fragment.source_document_id, self.1.source_document_id);
        assert_eq!(scope.fragment.checked_plot_id, self.1.checked_plot_id);
        assert_eq!(scope.fragment.expanded_plot_id, self.1.expanded_plot_id);
        assert_eq!(scope.play.plan_id, self.1.plan_id);
        assert_eq!(scope.play.host_id, self.1.host_id);
        assert_eq!(scope.play.boot_id, self.1.boot_id);
        assert!(scope.play.has_canonical_id());
        assert_eq!(scope.fore.front_port_id, value.front_port_id);
        assert_eq!(scope.fore.track, value.track);
        assert_eq!(committed.sequence(), value.sequence);
        assert_eq!(committed.bytes(), value.bytes.as_slice());
        self.0.push(value);
        Ok(())
    }
}
impl Deliveries<'_> {
    fn bytes(&self, name: &str) -> &[u8] {
        self.0
            .iter()
            .find(|v| v.front_port_id.as_str() == name)
            .unwrap()
            .bytes
            .as_slice()
    }
}
fn replay(bytes: &[u8], source: &[u8], unit: Unit) -> Vec<u8> {
    let record = &StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    assert_eq!(record.value_type(), &quantity_coordinate_evidence_type());
    let mut frame = field(record, "projection-evidence-head").to_vec();
    frame.extend_from_slice(field(record, "projection-evidence-tail"));
    let inspected = inspect_projection_evidence(&frame).unwrap();
    let target = &inspected.target_bytes.unwrap()[4..];
    let view = QuantityValueProfile::Mathematical
        .decode(ANGLE_INFO_ID, target, &mut work())
        .unwrap();
    assert_eq!(view.unit(), unit);
    let ids = QuantityCoordinateContentIds::new(source, target, unit);
    let mut verifier = PreparedQuantityCoordinateConversion::new(500000, COORDINATE_WORK).unwrap();
    let mut scratch = vec![0; MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES];
    verifier
        .verify_evidence(
            source,
            target,
            QuantityCoordinateConversionPolicy { target_unit: unit },
            COORDINATE_WORK,
            ids.basis(),
            &frame,
            &mut scratch,
            &mut work(),
        )
        .unwrap();
    assert!(verifier
        .verify_evidence(
            source,
            target,
            QuantityCoordinateConversionPolicy {
                target_unit: Unit::Meter
            },
            COORDINATE_WORK,
            ids.basis(),
            &frame,
            &mut scratch,
            &mut work()
        )
        .is_err());
    target.to_vec()
}

fn execute(exact: bool) -> (Plan, Vec<Vec<u8>>) {
    let (mut host, plan) = prepare_chain(exact);
    let input = Quantity::parse_plot_literal("0.25turn").unwrap().encode();
    let mut trigger = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = MathematicalValue::rational(ExactRational::ZERO)
        .encode(&mut trigger)
        .unwrap();
    trigger.truncate(n);
    let mut output = Deliveries(Vec::with_capacity(6), &plan.fragments[0]);
    let run = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &[ExternalForeInput {
                front_port_id: "trigger".into(),
                track: ConnectionTrack::Payload,
                bytes: trigger,
            }],
            &mut output,
            &mut Vec::new(),
            &mut NoTimer,
        )
        .unwrap();
    assert_eq!(run.external_fore_deliveries, output.0);
    assert!(output
        .0
        .iter()
        .all(|delivery| delivery.track == ConnectionTrack::Payload));
    let terminal = run.observations.last().expect("installed terminal Sign");
    assert!(matches!(
        terminal.kind,
        ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed,
        }
    ));
    let kernel = run.kernel.unwrap();
    assert!(kernel.active_play.has_canonical_id());
    assert_eq!(kernel.active_play.plan_id, plan.plan_id);
    assert_eq!(kernel.active_play.host_id, plan.fragments[0].host_id);
    assert_eq!(kernel.active_play.boot_id, plan.fragments[0].boot_id);
    assert_eq!(terminal.plan_id.as_ref(), Some(&plan.plan_id));
    assert_eq!(
        terminal.active_play_id.as_ref(),
        Some(&kernel.active_play_id)
    );
    assert_eq!(terminal.host_id, kernel.active_play.host_id);
    assert_eq!(terminal.boot_id, kernel.active_play.boot_id);
    assert!(kernel.identity.sign_identity(&terminal.sign_id).is_some());
    assert_eq!(kernel.post_play_start_allocations, 0);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
    assert_eq!(output.0.len(), 6);
    let answer = output.bytes("answer").to_vec();
    assert_eq!(
        MathematicalValueView::decode(&answer, &mut work())
            .unwrap()
            .as_rational(&mut work())
            .unwrap(),
        Some(ExactRational::ONE)
    );
    let degrees = replay(output.bytes("degrees"), &input, Unit::Degree);
    let radians = replay(output.bytes("radians"), &degrees, Unit::Radian);
    let turns = replay(output.bytes("turns"), &radians, Unit::Turn);
    let rational = |bytes: &[u8]| {
        QuantityValueProfile::Mathematical
            .decode(ANGLE_INFO_ID, bytes, &mut work())
            .unwrap()
            .rational(&mut work())
            .unwrap()
            .coordinate()
    };
    assert_eq!(rational(&degrees), ExactRational::from_i128(90));
    assert_eq!(
        rational(&turns),
        ExactRational::ratio(1, 4, &mut work()).unwrap()
    );
    assert_eq!(
        MathematicalQuantityView::decode(&radians, &mut work())
            .unwrap()
            .coordinate()
            .rational_pi_coefficient(&mut work())
            .unwrap(),
        Some(ExactRational::ratio(1, 2, &mut work()).unwrap())
    );
    let limit = |text| {
        RationalQuantity::from_quantity(Quantity::parse_plot_literal(text).unwrap(), &mut work())
            .unwrap()
    };
    let near = output.bytes("degree-proof");
    let verified = PreparedNearQuantityVerifier::new(&near_quantity_type())
        .unwrap()
        .verify(
            near,
            QUANTITY_INFO_ID,
            limit("0.01°"),
            Some(semantic_digest(QUANTITY_INFO_ID, &degrees)),
            &mut work(),
        )
        .unwrap();
    assert_eq!(
        matches!(
            verified.representation(),
            VerifiedNearRepresentation::ExactRational
        ),
        exact
    );
    assert_eq!(verified.require_exact_target().unwrap(), verified.source());
    assert_eq!(verified.maximum_error(), ExactRational::ZERO);
    let enclosed = output.bytes("radian-proof").to_vec();
    let mut consumer = PreparedMathematicalNearQuantityVerifier::new(
        &enclosed_near_quantity_type(),
        requirements(),
        Binary32Rounding::NearestTiesEven,
        limit("0.000001rad"),
        EnclosedConsumer::WORK,
    )
    .unwrap();
    assert!(consumer
        .verify(
            &enclosed,
            QUANTITY_INFO_ID,
            Some(semantic_digest(QUANTITY_INFO_ID, &degrees)),
            &mut ExactNumericWork::new(EnclosedConsumer::WORK)
        )
        .is_err());
    let projected = consumer
        .verify(
            &enclosed,
            QUANTITY_INFO_ID,
            Some(semantic_digest(QUANTITY_INFO_ID, &radians)),
            &mut ExactNumericWork::new(EnclosedConsumer::WORK),
        )
        .unwrap();
    assert_eq!(projected.source().encoded(), radians);
    assert_eq!(projected.target().bits(), 0x3fc9_0fdb);
    assert_ne!(projected.maximum_error(), ExactRational::ZERO);
    drop(output);
    (plan, vec![degrees, radians, turns, answer, enclosed])
}

#[test]
fn one_source_preserves_exact_angle_and_separate_numerical_choices() {
    let (a, left) = execute(false);
    let (b, right) = execute(true);
    assert_eq!(a.source_document_id, b.source_document_id);
    assert_eq!(a.checked_plot_id, b.checked_plot_id);
    assert_eq!(a.expanded_plot_id, b.expanded_plot_id);
    assert_ne!(a.plan_id, b.plan_id);
    assert_eq!(left, right);
}

/// A checked external Quantity reaches the actual installed sine Back. The
/// Fore explicitly carries the abnormal track, not a fabricated normal value.
fn prepare_sine_only() -> (StdHost, Plan) {
    let source = format!(
        r#"plot sine-only (
 >> value: Quantity <= {input}B
 evidence: QuantityCoordinateEvidence <= {evidence}B >>
 answer: MathematicalValue <= {answer}B >>
 refusal: conduit/terminal-info@1 <= {terminal}B >>
) {{
 sine: math/sin-mathematical(request={{unit:rad}})
 value >> sine.value
 sine.evidence >> evidence
 sine.result >> answer
 sine.evidence! >> refusal
}}
"#,
        input = MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES,
        evidence = QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES,
        answer = MATHEMATICAL_VALUE_MAX_ENCODED_BYTES,
        terminal = TERMINAL_INFO_ENCODED_LEN,
    );
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profile).unwrap();
    let syntax = parse_syntax_document(&source);
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "sine-only", &profile).unwrap();
    let mut host = StdHost::new();
    host.prepare_numerical_realizations(&authored.expanded)
        .unwrap();
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (
            "value",
            PortDirection::Input,
            ConnectionTrack::Payload,
            MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES as u32,
        ),
        (
            "evidence",
            PortDirection::Output,
            ConnectionTrack::Payload,
            QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES,
        ),
        (
            "answer",
            PortDirection::Output,
            ConnectionTrack::Payload,
            MATHEMATICAL_VALUE_MAX_ENCODED_BYTES as u32,
        ),
        (
            "refusal",
            PortDirection::Output,
            ConnectionTrack::AbnormalTerminal,
            TERMINAL_INFO_ENCODED_LEN as u32,
        ),
    ]
    .into_iter()
    .map(|(name, direction, track, byte_capacity)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from(LOCAL_BASE_IMPLEMENTATION_ID)],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(plan.source_document_id, syntax.source_document_id());
    let gears = &plan.fragments[0].placements;
    assert_eq!(gears.len(), 1);
    assert_eq!(gears[0].kind_id.as_str(), MATHEMATICAL_SINE_KIND);
    assert!(admitted(&gears[0]).is_ok());
    (host, plan)
}

#[test]
fn installed_sine_refuses_wrong_unit_and_nonrational_turns_without_partial_output() {
    for (literal, cause_domain) in [
        ("90°", "physical/sine-unexpected-unit@1"),
        ("1rad", "physical/sine-nonrational-turns@1"),
    ] {
        let (mut host, plan) = prepare_sine_only();
        let bytes = Quantity::parse_plot_literal(literal).unwrap().encode();
        // Both are valid linear Angle data on the selected mathematical wire;
        // refusal is the installed semantic consumer's decision, not a parser
        // failure or a deliberately malformed payload.
        let view = QuantityValueProfile::Mathematical
            .decode(ANGLE_INFO_ID, &bytes, &mut work())
            .unwrap();
        assert_eq!(view.role(), QuantityRole::Linear);
        let mut binding = [0; 32 + UNIT_ENCODED_LEN];
        binding[..32].copy_from_slice(&semantic_digest(QUANTITY_INFO_ID, &bytes));
        binding[32..].copy_from_slice(&Unit::Radian.encode());
        let expected = TerminalInfo::new(
            TerminalCategory::RefusalOrAdmission,
            semantic_digest(cause_domain, &binding),
        );
        let mut output = Deliveries(Vec::with_capacity(3), &plan.fragments[0]);
        let error = host
            .run_external_plot_to(
                plan.fragments[0].clone(),
                &[ExternalForeInput {
                    front_port_id: "value".into(),
                    track: ConnectionTrack::Payload,
                    bytes: bytes.to_vec(),
                }],
                &mut output,
                &mut Vec::new(),
                &mut NoTimer,
            )
            .unwrap_err();
        // An exported abnormal Fore is not a recovery Gear: the actual Play
        // terminates abnormally, not with a fabricated Completed Plan Sign.
        assert!(error.contains("SemanticAbnormal"), "{literal}: {error}");
        assert!(!error.contains("BackFailed"), "{literal}: {error}");
        assert!(error.contains(plan.plan_id.as_str()), "{literal}: {error}");
        assert_eq!(output.0.len(), 1, "{literal}: {:?}", output.0);
        let delivery = &output.0[0];
        assert_eq!(delivery.front_port_id.as_str(), "refusal");
        assert_eq!(delivery.track, ConnectionTrack::AbnormalTerminal);
        assert_eq!(delivery.value_kind.as_str(), TERMINAL_INFO_ID);
        assert_eq!(
            TerminalInfo::decode(delivery.bytes.as_slice()).unwrap(),
            expected
        );
    }
}
