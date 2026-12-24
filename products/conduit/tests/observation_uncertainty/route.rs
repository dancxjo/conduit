//! Checked canonical export and ordinary one-shot kernel registry. The
//! measurement is supplied as actual input, never reconstructed by the Plot.
use super::{q, work, ConfidencePermille, Declaration, MeasurementSample, NativeRustBinding};
use conduit_composite::{
    KernelCompositeDefinition, KernelCompositeHost, KernelCompositeStatus, KernelOperationFactory,
    KernelOperationRegistry,
};
use conduit_core::*;
use conduit_data::observation_uncertainty::*;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::hosted_measurement::observation::DistanceFactory;
use std::collections::BTreeMap;

#[path = "terminal.rs"]
mod terminal;

const SOURCE: &str = include_str!("../fixtures/numerical_scaled_observation.conduit");
const ENTRY: &str = "scaled-observation";
fn catalogs() -> (StartupCatalog, ProfileCatalog) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    DistanceFactory::install(&mut startup, &mut profile).unwrap();
    (startup, profile)
}

fn definition(factory: &DistanceFactory, source: &str) -> KernelCompositeDefinition {
    let (startup, profile) = catalogs();
    let syntax = parse_syntax_document(source);
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let document = check_syntax_document(&syntax, &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&document, ENTRY, &profile).unwrap();
    let hosts = [HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: "declared-distance-host".into(),
        boot_id: "declared-distance-boot".into(),
        offer_generation: OfferGeneration(1),
        profile: "test/declared-distance@1".into(),
        bases: vec![],
        resources: vec![],
        planner_capabilities: vec![],
        capabilities: vec![factory.offer()],
    }];
    let choices = conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let bounds = [
        (PortDirection::Input, "sample", DECLARATION_MAX),
        (PortDirection::Output, "result", PROJECTED_MAX),
    ]
    .into_iter()
    .map(|(direction, name, max)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: port_id(name),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: max as u32,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &choices,
        &["conduit.base/local@1".into()],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: PROJECTED_MAX as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &bounds,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(plan.source_document_id, syntax.source_document_id());
    assert_eq!(plan.checked_plot_id, authored.expanded.checked_plot_id);
    assert_eq!(plan.expanded_plot_id, authored.expanded.expanded_plot_id);
    assert_eq!(plan.fragments.len(), 1);
    assert_eq!(plan.fragments[0].host_id, hosts[0].host_id);
    assert_eq!(plan.fragments[0].boot_id, hosts[0].boot_id);
    assert_eq!(
        plan.fragments[0].offer_generation,
        hosts[0].offer_generation
    );
    KernelCompositeDefinition::from_canonical_export(
        "distance-export".into(),
        "distance-export-boot".into(),
        OfferGeneration(1),
        "test/observation-export@1".into(),
        "test/observation-export@1".into(),
        "test/observation-export-artifact@1".into(),
        &document,
        ENTRY,
        &profile,
        plan,
        FailureReason::CompositeCapabilityFailed,
    )
    .unwrap()
}

fn play(
    factory: DistanceFactory,
    encoded: Vec<u8>,
) -> Result<Vec<u8>, conduit_composite::KernelCompositeError> {
    let definition = definition(&factory, SOURCE);
    let mut registry = KernelOperationRegistry::new();
    registry.install(factory).unwrap();
    let mut kernel = KernelCompositeHost::prepare(definition, &registry).unwrap();
    assert_eq!(kernel.start().unwrap().len(), 1);
    let input = ValuePayload {
        value_kind: kind_id(DECLARATION_KIND),
        encoded,
    };
    let source = port_id("sample");
    let sink = port_id("result");
    assert!(matches!(
        kernel.admit_input(&source, 0, &input).unwrap(),
        conduit_kernel::scheduler::RemoteIngressOutcome::Accepted { sequence: 0 }
    ));
    kernel.close_input(&source).unwrap();
    let mut result = ValuePayload {
        value_kind: kind_id(PROJECTED_KIND),
        encoded: Vec::with_capacity(PROJECTED_MAX),
    };
    let mut delivered = None;
    for _ in 0..16 {
        let status = match kernel.step() {
            Ok(status) => status,
            Err(error) => {
                let conduit_composite::KernelCompositeError::Execution { child, .. } = &error
                else {
                    panic!("unlocated failure: {error:?}")
                };
                assert!(delivered.is_none() && result.encoded.is_empty());
                terminal::assert_outcome(&mut kernel, Some(*child));
                return Err(error);
            }
        };
        if let Some(sequence) = kernel.output_into(&sink, &mut result).unwrap() {
            assert_eq!(sequence, 0);
            assert_eq!(result.value_kind, kind_id(PROJECTED_KIND));
            assert!(delivered.replace(result.encoded.clone()).is_none());
            kernel.complete_output(&sink, sequence).unwrap();
        }
        if status == KernelCompositeStatus::Complete {
            terminal::assert_outcome(&mut kernel, None);
            return Ok(delivered.expect("one atomic observation receipt"));
        }
    }
    panic!("one-shot observation did not drain")
}

fn factory(d: &Declaration) -> DistanceFactory {
    DistanceFactory::new(d.input(), q("0.000001m")).unwrap()
}

#[test]
fn one_committed_observation_binds_lineage_and_independent_rounding() {
    let d = Declaration::new(42);
    let selected = factory(&d);
    let input = selected.declaration().to_vec();
    let bytes = play(selected, input).unwrap();
    let limit = q("0.000001m");
    let (scaled, receipt) = PreparedDistance::verify(d.input(), limit, &bytes).unwrap();
    assert_eq!(scaled.sample().value, q("0.6m"));
    assert_eq!(scaled.sample().uncertainty, Some(q("0.1m")));
    assert_eq!(scaled.resolution(), q("0.02m"));
    assert_eq!(scaled.sample().observed_at, d.sample.observed_at);
    assert_eq!(receipt.observation(), scaled.derived().identity);
    assert_eq!(
        receipt.numeric().source(),
        RationalQuantity::from_quantity(q("0.6m"), &mut work()).unwrap()
    );
    assert_eq!(receipt.numeric().target().coordinate().bits(), 0x3f19_999a);
    assert_eq!(
        receipt.numeric().error().maximum(),
        ExactRational::ratio(1, 41943040, &mut work()).unwrap()
    );
    scaled
        .verify(&receipt, super::limit(), &mut work())
        .unwrap();
    let mut foreign = Declaration::new(42);
    foreign.observation.identity = [12; 32];
    let mut calibration = Declaration::new(42);
    calibration.calibration.identity = "reissued".into();
    for changed in [foreign, calibration, Declaration::new(43)] {
        assert!(matches!(
            PreparedDistance::verify(changed.input(), limit, &bytes),
            Err(Refusal::ForeignObservation)
        ));
    }
    let mut forged = bytes.clone();
    *forged.last_mut().unwrap() ^= 1;
    assert!(matches!(
        PreparedDistance::verify(d.input(), limit, &forged),
        Err(Refusal::ForeignProjection)
    ));
    assert!(PreparedDistance::verify(d.input(), limit, &bytes[..bytes.len() - 1]).is_err());
}

#[test]
fn stale_declaration_and_changed_plan_selection_are_refused() {
    let d = Declaration::new(42);
    let selected = factory(&d);
    let other = factory(&Declaration::new(43));
    let original = definition(&selected, SOURCE);
    let p = &original.internal_plan.fragments[0].placements[0];
    assert!(selected.budget(p).is_ok());
    assert!(other.budget(p).is_err());
    let changed = definition(&selected, &SOURCE.replace("reading=0.3m", "reading=0.4m"));
    assert!(selected
        .budget(&changed.internal_plan.fragments[0].placements[0])
        .is_err());
    let mut altered = selected.declaration().to_vec();
    *altered.last_mut().unwrap() ^= 1;
    for foreign in [other.declaration().to_vec(), altered] {
        assert!(matches!(
            play(selected.clone(), foreign),
            Err(conduit_composite::KernelCompositeError::Execution {
                reason: conduit_composite::ChildExecutionError::Scheduler(
                    conduit_kernel::scheduler::SchedulerError::BackFailed(
                        conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::InvalidInput,
                            detail: 5
                        }
                    )
                ),
                ..
            })
        ));
    }
}

#[test]
fn checked_source_refuses_cross_kind_fores_before_placement() {
    let (mut startup, profile) = catalogs();
    for (name, ty) in [
        (
            "ConfidencePermille",
            ConfidencePermille::semantic_type().unwrap(),
        ),
        (
            "MeasurementSample",
            MeasurementSample::semantic_type().unwrap(),
        ),
        (
            "NumericalResult",
            conduit_semantic_catalog::numerical_result_type(),
        ),
    ] {
        startup.insert_structured_type(name, ty).unwrap();
        for original in ["DeclaredDistance", "ProjectedDistance"] {
            let source = SOURCE.replace(original, name);
            let syntax = parse_syntax_document(&source);
            assert!(syntax.diagnostics.is_empty());
            let document = check_syntax_document(&syntax, &startup).unwrap();
            let error = expand_canonical_plot_for_authoring(&document, ENTRY, &profile)
                .err()
                .expect("nominal mismatch");
            assert_eq!(error.code, "CND-FRM-045", "{name} as {original}: {error:?}");
        }
    }
}

#[test]
fn live_fore_refuses_foreign_kinds_without_consuming_the_input_slot() {
    let d = Declaration::new(42);
    let selected = factory(&d);
    let definition = definition(&selected, SOURCE);
    let admitted = selected.declaration().to_vec();
    let mut registry = KernelOperationRegistry::new();
    registry.install(selected).unwrap();
    let mut kernel = KernelCompositeHost::prepare(definition, &registry).unwrap();
    kernel.start().unwrap();
    let value = MathematicalValue::rational(ExactRational::ratio(3, 5, &mut work()).unwrap());
    let exact = PreparedNumericalRealization::prepare(
        &value,
        NumericalAlgorithm::ExactRational,
        ExactRational::ZERO,
        &mut work(),
    )
    .unwrap();
    for foreign in [
        ConfidencePermille::new(950)
            .unwrap()
            .into_structured()
            .unwrap(),
        d.sample.clone().into_structured().unwrap(),
        conduit_semantic_catalog::numerical_result_value(&exact).unwrap(),
    ] {
        let payload = ValuePayload {
            value_kind: foreign.value_type().profile().unwrap().value_kind().clone(),
            encoded: foreign.canonical_bytes().unwrap(),
        };
        assert!(matches!(
            kernel.admit_input(&port_id("sample"), 0, &payload),
            Err(conduit_composite::KernelCompositeError::Execution {
                reason: conduit_composite::ChildExecutionError::ValueKindMismatch,
                ..
            })
        ));
    }
    let payload = ValuePayload {
        value_kind: kind_id(DECLARATION_KIND),
        encoded: admitted,
    };
    assert!(matches!(
        kernel.admit_input(&port_id("sample"), 0, &payload).unwrap(),
        conduit_kernel::scheduler::RemoteIngressOutcome::Accepted { sequence: 0 }
    ));
    kernel.cancel().unwrap();
}

#[test]
fn short_output_and_relabelled_payload_do_not_publish() {
    let d = Declaration::new(42);
    let op = PreparedDistance::new(d.input(), q("0.000001m")).unwrap();
    let mut full = vec![0; PROJECTED_MAX];
    let n = op.execute(op.declaration(), &mut full).unwrap();
    let mut short = vec![0x55; n - 1];
    assert_eq!(
        op.execute(op.declaration(), &mut short),
        Err(Refusal::Extent)
    );
    let foreign = ConfidencePermille::new(950).unwrap().encode().unwrap();
    assert_eq!(
        op.execute(&foreign, &mut short),
        Err(Refusal::ForeignObservation)
    );
    assert!(short.iter().all(|v| *v == 0x55));
}
