//! The only external payload is a trigger. Both configured operations consume
//! the same authored Frequency and expose their own replayable transformation.
use super::*;
use crate::numerical_host::near_step::enclosed::{requirements, EnclosedConsumer};
use crate::{ExternalForeDelivery, ExternalForeOutputAdapter};

const SOURCE: &str = r#"plot rate (
 >> trigger: MathematicalValue
 result: Quantity >>
) = (0.5kHz)

plot chain (
 >> trigger: MathematicalValue
 turns: Quantity <= 33829B >>
 turn-proof: AngularFrequencyEvidence <= 131500B >>
 radian-proof: AngularFrequencyEvidence <= 131500B >>
 turn-refusal: conduit/terminal-info@1 <= 34B >>
 radian-refusal: conduit/terminal-info@1 <= 34B >>
 numerical: EnclosedNearQuantity <= 131072B >>
) {
 original: rate
 canonical: math/cyclic-to-angular(request={unit:turn/s})
 angular: math/cyclic-to-angular(request={unit:rad/s})
 project: math/near-enclosed(limit=0.001rad/s)
 trigger >> original.trigger
 original.result >> canonical.value
 original.result >> angular.value
 canonical.result >> turns
 canonical.evidence >> turn-proof
 angular.evidence >> radian-proof
 canonical.evidence! >> turn-refusal
 angular.evidence! >> radian-refusal
 angular.result >> project.value
 project.result >> numerical
}
"#;

fn prepared_rate(source: &str) -> Result<(StdHost, Plan), String> {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profile).unwrap();
    let syntax = parse_syntax_document(source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "chain", &profile).unwrap();
    let mut host = StdHost::new();
    host.prepare_source_expression_realizations(&plot.expanded, &checked, &startup)?;
    host.prepare_numerical_realizations(&plot.expanded)?;
    let hosts = [host.advertisement().clone()];
    let placements = conduit_planner::default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let boundaries = [
        ("trigger", 4096),
        ("turns", MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES as u32),
        ("turn-proof", QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES),
        ("radian-proof", QUANTITY_COORDINATES_EVIDENCE_MAX_BYTES),
        ("turn-refusal", TERMINAL_INFO_ENCODED_LEN as u32),
        ("radian-refusal", TERMINAL_INFO_ENCODED_LEN as u32),
        ("numerical", MATHEMATICAL_NEAR_EVIDENCE_MAX_BYTES as u32),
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
    let limits = plot
        .expanded
        .connections
        .iter()
        .map(|c| {
            let sink = plot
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
        &plot,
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
    let rates = plan.fragments[0]
        .placements
        .iter()
        .filter(|g| {
            matches!(
                g.kind_id.as_str(),
                CYCLIC_FREQUENCY_KIND | MATHEMATICAL_COORDINATES_KIND
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(rates.len(), 2);
    assert_ne!(rates[0].capability_id, rates[1].capability_id);
    let mut stale = rates[0].clone();
    stale.configuration = rates[1].configuration.clone();
    assert!(admitted(&stale).is_err());
    Ok((host, plan))
}

struct Received(Vec<ExternalForeDelivery>);
impl ExternalForeOutputAdapter for Received {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if value.track == ConnectionTrack::Payload {
            self.0.push(value)
        }
        Ok(())
    }
}
impl Received {
    fn bytes(&self, name: &str) -> &[u8] {
        self.0
            .iter()
            .find(|v| v.front_port_id.as_str() == name)
            .unwrap()
            .bytes
            .as_slice()
    }
    fn proof(&self, name: &str) -> Vec<u8> {
        let record = StructuredInfoValue::from_canonical_bytes(self.bytes(name)).unwrap();
        assert_eq!(record.value_type(), &angular_frequency_evidence_type());
        field(&record, "transformation").to_vec()
    }
}
fn run(source: &str, out: &mut Received) -> Result<(), String> {
    let (mut host, plan) = prepared_rate(source)?;
    let mut trigger = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let n = MathematicalValue::rational(ExactRational::ZERO)
        .encode(&mut trigger)
        .unwrap();
    trigger.truncate(n);
    let report = host.run_external_plot_to(
        plan.fragments[0].clone(),
        &[ExternalForeInput {
            front_port_id: "trigger".into(),
            track: ConnectionTrack::Payload,
            bytes: trigger,
        }],
        out,
        &mut Vec::new(),
        &mut NoTimer,
    )?;
    let kernel = report.kernel.unwrap();
    assert_eq!(kernel.post_play_start_allocations, 0);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
    Ok(())
}

#[test]
fn authored_kilohertz_changes_family_only_via_the_selected_law() {
    let mut out = Received(Vec::with_capacity(4));
    run(SOURCE, &mut out).unwrap();
    assert_eq!(out.0.len(), 4);
    let source = Quantity::parse_plot_literal("0.5kHz").unwrap().encode();
    let turns = out.bytes("turns");
    let canonical = QuantityValueProfile::Exact
        .decode(BUILTIN_ANGULAR_FREQUENCY_INFO_ID, turns, &mut work())
        .unwrap();
    assert_eq!(canonical.unit(), Unit::TurnPerSecond);
    assert_eq!(
        canonical.rational(&mut work()).unwrap().coordinate(),
        ExactRational::from_i128(500)
    );
    let numerical = StructuredInfoValue::from_canonical_bytes(out.bytes("numerical")).unwrap();
    let radians = field(&numerical, "source-wire");
    let value = MathematicalQuantityView::decode(radians, &mut work()).unwrap();
    assert_eq!(value.unit(), Unit::RadianPerSecond);
    assert_eq!(
        value
            .coordinate()
            .rational_pi_coefficient(&mut work())
            .unwrap(),
        Some(ExactRational::from_i128(1000))
    );
    let mut op = PreparedCyclicFrequency::new(500000).unwrap();
    let a = out.proof("turn-proof");
    let b = out.proof("radian-proof");
    op.verify(&source, Unit::TurnPerSecond, turns, &a, &mut work())
        .unwrap();
    op.verify(&source, Unit::RadianPerSecond, radians, &b, &mut work())
        .unwrap();
    assert_eq!(
        op.verify(&source, Unit::RadianPerSecond, radians, &a, &mut work()),
        Err(CyclicFrequencyRefusal::Evidence)
    );
    let limit = RationalQuantity::from_quantity(
        Quantity::parse_plot_literal("0.001rad/s").unwrap(),
        &mut work(),
    )
    .unwrap();
    let mut verifier = PreparedMathematicalNearQuantityVerifier::new(
        &enclosed_near_quantity_type(),
        requirements(),
        Binary32Rounding::NearestTiesEven,
        limit,
        EnclosedConsumer::WORK,
    )
    .unwrap();
    let projection = verifier
        .verify(
            out.bytes("numerical"),
            QUANTITY_INFO_ID,
            Some(semantic_digest(QUANTITY_INFO_ID, radians)),
            &mut ExactNumericWork::new(EnclosedConsumer::WORK),
        )
        .unwrap();
    assert_eq!(projection.source().encoded(), radians);
    assert_ne!(projection.maximum_error(), ExactRational::ZERO);
    assert!(projection
        .maximum_error()
        .checked_compare(limit.coordinate(), &mut work())
        .unwrap()
        .is_le());
}

#[test]
fn wrong_target_is_refused_before_planning_and_wrong_input_at_play() {
    assert!(
        matches!(prepared_rate(&SOURCE.replace("unit:turn/s","unit:Hz")),Err(why) if why.contains("angular-frequency-unit-required"))
    );
    let mut out = Received(Vec::with_capacity(4));
    let why = run(&SOURCE.replace("0.5kHz", "1turn"), &mut out).unwrap_err();
    assert!(why.contains("SemanticAbnormal"), "{why}");
    assert!(out.0.is_empty());
}

#[test]
fn generic_coordinate_gears_cannot_change_the_family_in_either_direction() {
    let forward = SOURCE
        .replace("math/cyclic-to-angular", "math/coordinates-mathematical")
        .replace("AngularFrequencyEvidence", "QuantityCoordinateEvidence");
    let reverse = forward
        .replace("0.5kHz", "1rad/s")
        .replace("unit:turn/s", "unit:kHz")
        .replace("unit:rad/s", "unit:Hz")
        .replace("0.001rad/s", "0.001Hz");
    for source in [forward, reverse] {
        let mut out = Received(Vec::with_capacity(4));
        let why = run(&source, &mut out).unwrap_err();
        assert!(why.contains("SemanticAbnormal"), "{why}");
        assert!(out.0.is_empty());
    }
}
