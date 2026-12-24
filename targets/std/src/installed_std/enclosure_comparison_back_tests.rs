use super::*;
use crate::host_execution::scalar_tape_fixture::{NoTimer, Outputs};
use crate::{ExternalForeInput, StdHost};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    PortId as KernelPort, ValueRef,
};
use conduit_plot::*;
use std::collections::BTreeMap;

const SOURCE: &str = r#"plot carry (
    >> input: MathematicalValue <= 33059B
    result: MathematicalValue <= 33059B >>
) = (.)

plot result-copy (
    >> input: EnclosureComparisonResult <= 512B
    result: EnclosureComparisonResult <= 512B >>
) = (.)

plot validate (
    >> left: MathematicalValue <= 33059B
    >> right: MathematicalValue <= 33059B
    direct: EnclosureComparisonResult <= 512B >>
    copied: EnclosureComparisonResult <= 512B >>
) {
    left-carry: carry
    right-carry: carry
    left-box: math/enclose(request={maximum-width:0})
    right-box: math/enclose(request={maximum-width:0})
    compare: math/compare-enclosures(request={left-maximum-width:0,right-maximum-width:0,mode:mathematical-equality(false)})
    copy: result-copy
    left >> left-carry.input
    right >> right-carry.input
    left-carry.result >> left-box.value
    right-carry.result >> right-box.value
    left-carry.result >> compare.left-source
    right-carry.result >> compare.right-source
    left-box.result >> compare.left
    right-box.result >> compare.right
    compare.result >> direct
    compare.result >> copy.input
    copy.result >> copied
}
"#;

fn selected() -> (StdHost, Plan) {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let document = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&document, "validate", &profiles).unwrap();
    let mut host = StdHost::new();
    host.prepare_numerical_realizations(&authored.expanded)
        .unwrap();
    host.prepare_expression_realizations(&authored.expanded)
        .unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (
            PortDirection::Input,
            "left",
            MATHEMATICAL_VALUE_MAX_ENCODED_BYTES as u32,
        ),
        (
            PortDirection::Input,
            "right",
            MATHEMATICAL_VALUE_MAX_ENCODED_BYTES as u32,
        ),
        (
            PortDirection::Output,
            "direct",
            ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES,
        ),
        (
            PortDirection::Output,
            "copied",
            ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES,
        ),
    ]
    .into_iter()
    .map(|(direction, port, byte_capacity)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: port.into(),
                track: ConnectionTrack::Payload,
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
        &choices,
        &[BaseImplementationId::from(LOCAL_BASE_IMPLEMENTATION_ID)],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: MATHEMATICAL_ENCLOSE_MAX_BYTES,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    (host, plan)
}

fn numeric(value: i128) -> Vec<u8> {
    let rational = MathematicalValue::rational(ExactRational::from_i128(value));
    let mut storage = vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES];
    let used = rational.encode(&mut storage).unwrap();
    storage.truncate(used);
    storage
}

fn inputs() -> [ExternalForeInput; 2] {
    [("left", 1), ("right", 2)].map(|(port, number)| ExternalForeInput {
        front_port_id: port.into(),
        track: ConnectionTrack::Payload,
        bytes: numeric(number),
    })
}

fn comparator(fragment: &PlanFragment) -> &PlannedGear {
    fragment
        .placements
        .iter()
        .find(|gear| gear.kind_id.as_str() == ENCLOSURE_COMPARE_KIND)
        .unwrap()
}

#[test]
fn permanently_short_result_cord_and_fore_refuse_before_play() {
    let (mut host, plan) = selected();
    for fore in [false, true] {
        let mut fragment = plan.fragments[0].clone();
        let placement = comparator(&fragment).placement_id.clone();
        let short = ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES - 1;
        if fore {
            let route = fragment
                .fore_ports
                .iter_mut()
                .find(|p| p.placement_id == placement)
                .unwrap();
            route.byte_capacity = short;
        } else {
            let route = fragment
                .connections
                .iter_mut()
                .find(|c| c.source_placement_id == placement)
                .unwrap();
            route.byte_capacity = short;
        }
        let resealed = seal_plan_with_completion(
            PlotIdentity {
                source_document_id: plan.source_document_id.clone(),
                checked_plot_id: plan.checked_plot_id.clone(),
                expanded_plot_id: plan.expanded_plot_id.clone(),
            },
            plan.completion_policy,
            vec![fragment],
        );
        assert!(verify_plan(&resealed));
        let mut outputs = Outputs(Vec::new());
        let error = host
            .run_external_plot_to(
                resealed.fragments[0].clone(),
                &inputs(),
                &mut outputs,
                &mut Vec::new(),
                &mut NoTimer,
            )
            .err()
            .expect("undersized result route must refuse");
        let route = if fore { "Fore" } else { "Cord" };
        assert!(
            error.contains(&format!("result {route} lacks its reserved extent")),
            "{error}"
        );
        assert!(outputs.0.is_empty());
    }
}

#[test]
fn resealed_producer_policy_change_refuses_under_original_offer() {
    let (mut host, plan) = selected();
    let mut fragment = plan.fragments[0].clone();
    let producer = fragment
        .placements
        .iter_mut()
        .find(|gear| gear.kind_id.as_str() == MATHEMATICAL_ENCLOSE_KIND)
        .unwrap();
    let alternate_source = SOURCE.replace(
        "request={maximum-width:0}",
        "request={maximum-width:0.000001}",
    );
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let checked =
        check_syntax_document(&parse_syntax_document(&alternate_source), &startup).unwrap();
    let alternate = expand_canonical_plot_for_authoring(&checked, "validate", &profiles).unwrap();
    let request = &alternate
        .expanded
        .gears
        .iter()
        .find(|gear| gear.kind_id.as_str() == MATHEMATICAL_ENCLOSE_KIND)
        .unwrap()
        .configuration;
    assert_ne!(&producer.configuration, request);
    producer.configuration.clone_from(request);
    let resealed = seal_plan_with_completion(
        PlotIdentity {
            source_document_id: plan.source_document_id,
            checked_plot_id: plan.checked_plot_id,
            expanded_plot_id: plan.expanded_plot_id,
        },
        plan.completion_policy,
        vec![fragment],
    );
    assert!(verify_plan(&resealed));
    let mut outputs = Outputs(Vec::new());
    let error = host
        .run_external_plot_to(
            resealed.fragments[0].clone(),
            &inputs(),
            &mut outputs,
            &mut Vec::new(),
            &mut NoTimer,
        )
        .err()
        .expect("the selected producer cannot change its width policy");
    assert!(
        error.contains("enclose-planned-realization-differs")
            || error.contains("exact realization property"),
        "{error}"
    );
    assert!(outputs.0.is_empty());
}

#[test]
fn admitted_result_cord_and_fore_publish_without_hot_allocation() {
    let (mut host, plan) = selected();
    let mut outputs = Outputs(Vec::with_capacity(2));
    let report = host
        .run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs(),
            &mut outputs,
            &mut Vec::new(),
            &mut NoTimer,
        )
        .unwrap();
    assert_eq!(outputs.0.len(), 2);
    for bytes in outputs.0 {
        let value = validate_canonical_structured_value(&bytes).unwrap();
        assert_eq!(value.variant_tag().unwrap(), "proved-different");
    }
    let kernel = report.kernel.unwrap();
    assert_eq!(kernel.post_play_start_allocations, 0);
    assert_eq!(
        kernel.value_allocation_capacity_before,
        kernel.value_allocation_capacity_after
    );
}

fn envelope(source: &[u8]) -> Vec<u8> {
    let ty = mathematical_enclosure_type();
    let value = MathematicalValue::decode(source, &mut ExactNumericWork::new(WORK)).unwrap();
    let point = value.as_rational().unwrap();
    let zero = numeric(0);
    let point = numeric(if point == ExactRational::ONE { 1 } else { 2 });
    let mathematical = StructuredInfoType::leaf(kind_id(MATHEMATICAL_VALUE_ID)).unwrap();
    let fields = [
        ("lower", point.as_slice()),
        ("upper", &point),
        ("width", &zero),
        ("maximum-width", &zero),
        ("source", source),
    ]
    .into_iter()
    .map(|(name, data)| {
        StructuredFieldValue::new(
            name,
            StructuredInfoValue::leaf(mathematical.clone(), data.to_vec()).unwrap(),
        )
        .unwrap()
    })
    .collect();
    StructuredInfoValue::record(ty, fields)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

#[test]
fn transient_result_pressure_preserves_all_four_inputs_until_resume() {
    let (_, plan) = selected();
    let fragment = &plan.fragments[0];
    let mut back = prepare(
        fragment,
        comparator(fragment),
        super::super::enclosure_back::admitted_requirements,
    )
    .unwrap();
    let left = numeric(1);
    let right = numeric(2);
    let left_box = envelope(&left);
    let right_box = envelope(&right);
    let bytes = [left_box.as_slice(), &left, &right_box, &right];
    let values = core::array::from_fn(|i| {
        Some(ValueRef {
            slot: i as u16,
            generation: 1,
            byte_len: bytes[i].len() as u32,
        })
    });
    let bytes = StepInputBytes::test_frame(bytes.map(Some), None);
    let mut full = StepIo::test_frame(values, [false; 4], [Some(0), None, None, None], None, 64);
    assert_eq!(back.step(&mut full, &bytes), StepOutcome::Await);
    assert!((0..4).all(|port| !full.test_consumed(KernelPort(port))));
    assert!(
        <EnclosureComparisonBack as StepBack<4>>::prepared_output(&back, KernelPort(0)).is_none()
    );
    let mut available = StepIo::test_frame(
        values,
        [false; 4],
        [Some(ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES), None, None, None],
        None,
        64,
    );
    let allocations = crate::allocation_probe::begin();
    assert_eq!(back.step(&mut available, &bytes), StepOutcome::Progress);
    assert_eq!(allocations.finish(), 0);
    assert!((0..4).all(|port| available.test_consumed(KernelPort(port))));
    <EnclosureComparisonBack as StepBack<4>>::step_committed(&mut back);
    assert_eq!(back.step(&mut available, &bytes), StepOutcome::Complete);
}
