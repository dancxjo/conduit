//! Authoring checks for exact finite traversal and source reductions.
use conduit_composite::{BoundedFoldAdmission, BoundedFoldState};
use conduit_core::*;
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_activations,
    plan_expanded_authoring_with_options, ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    CanonicalBackCatalog, ExpandedAuthoringPlot, PortableExpressionProgram, ProfileCatalog,
    StartupCatalog,
};
use conduit_std_host::flow_activation::{
    install_planned_activation, standard_child_registry, PreparedValuePairFactory,
    StdActivationHost,
};
use conduit_std_host::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost, TimerAdapter,
};
use std::collections::BTreeMap;

#[test]
fn one_authored_bridge_expands_against_exact_sizes() {
    const SOURCE: &str = "type Vector = collection I32 = N\nplot elements (\n >> source: Vector <= 1024B\n values: I32...| <= 4B >>\n) {\n source >> flow/traverse() >> values\n}\n";
    for count in [3, 64] {
        let source = SOURCE.replace("= N", &format!("= {count}"));
        let syntax = parse_syntax_document(&source);
        let types = check_syntax_document(
            &parse_syntax_document(source.lines().next().unwrap()),
            &StartupCatalog::new(),
        )
        .unwrap();
        let collection = &types.native_types[0].value_type;
        let element = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_flow_traverse_kind(
            collection,
            1024,
            &element,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let checked = check_syntax_document(&syntax, &startup).unwrap();
        let authored =
            expand_canonical_plot_for_authoring(&checked, "elements", &profiles).unwrap();
        let [gear] = authored.expanded.gears.as_slice() else {
            panic!("one traversal");
        };
        let offer = conduit_std_offers::flow_traverse_offer(collection, 1024, &element).unwrap();
        assert!(gear.accepts_realization(&offer));
        assert_eq!(
            gear.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
    }
}

#[test]
fn same_source_reduction_runs_at_three_and_sixty_four_items() {
    const REDUCTION: &str = include_str!("../../../semantics/ai/finite_numeric_reductions.conduit");
    let accumulator_type = StructuredInfoType::leaf(kind_id("value/i64")).unwrap();
    let item_type = StructuredInfoType::leaf(kind_id("value/i32")).unwrap();
    let accumulator = CheckedValueContract::new(kind_id("value/i64"), 8, vec![]).unwrap();
    let item = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
    for (count, scale) in [(3, 1_i64), (64, 1), (64, 2)] {
        let declaration = format!("type IntegerVector<N: U16> = collection I32 = N\ntype Vector = IntegerVector<{count}>\n");
        let types =
            check_syntax_document(&parse_syntax_document(&declaration), &StartupCatalog::new())
                .unwrap();
        let collection = &types
            .native_types
            .iter()
            .find(|entry| entry.name == "Vector")
            .unwrap()
            .value_type;
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_flow_traverse_kind(
            collection,
            1024,
            &item,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_value_pair_kind(
            &accumulator,
            &accumulator_type,
            &item,
            &item_type,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let (import, reduction) = REDUCTION.split_once('\n').unwrap();
        let edited;
        let reduction = if scale == 1 {
            reduction
        } else {
            edited = reduction.replace(
                ".0 + value/i64(.1) * value/i64(.1)",
                ".0 + 2 * value/i64(.1) * value/i64(.1)",
            );
            assert_ne!(edited, reduction);
            &edited
        };
        let source = format!("{import}\n{declaration}{reduction}\nplot fixture (\n >> vector: Vector <= 1024B\n total: I64 <= 8B >>\n) {{\n reduce: numeric/squared-norm(samples = Vector, capacity = {count})\n vector >> reduce.vector\n reduce.result >> total\n}}\nplot fixture/traverse (\n >> vector: Vector <= 1024B\n values: I32...| <= 4B >>\n) {{\n vector >> flow/traverse() >> values\n}}\n");
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let authored = expand_canonical_plot_for_authoring(&checked, "fixture", &profiles).unwrap();
        let traversal =
            expand_canonical_plot_for_authoring(&checked, "fixture/traverse", &profiles).unwrap();
        let combine =
            expand_canonical_plot_for_authoring(&checked, "numeric/combine-square", &profiles)
                .unwrap();
        authored.expanded.validate_expansion().unwrap();
        assert_eq!(
            authored.expanded.activations[0].mode.maximum_items(),
            Some(count)
        );
        assert_eq!(
            authored.expanded.activations[0]
                .initial_accumulator_bytes
                .as_deref(),
            Some(0_i64.to_le_bytes().as_slice())
        );

        let traversal_offer =
            conduit_std_offers::flow_traverse_offer(collection, 1024, &item).unwrap();
        let pair =
            PreparedValuePairFactory::new(&accumulator, &accumulator_type, &item, &item_type)
                .unwrap();
        let connection_bytes = pair.offer().limits.max_queue_bytes;
        let mut advertisement = StdHost::new().advertisement().clone();
        advertisement.capabilities.push(traversal_offer);
        let mut std_host = StdHost::from_advertisement(advertisement.clone()).unwrap();
        advertisement.capabilities.push(pair.offer().clone());
        for gear in &combine.expanded.gears {
            if gear.kind_id.as_str() == conduit_semantic_catalog::VALUE_PAIR_KIND {
                continue;
            }
            let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
                panic!("authored arithmetic");
            };
            let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
            let offer = conduit_std_offers::pure_expression_local_offer(&program).unwrap();
            if !advertisement
                .capabilities
                .iter()
                .any(|known| known.capability_id == offer.capability_id)
            {
                advertisement.capabilities.push(offer);
            }
        }
        // The fold owner is driven by the receipt-backed composite API below.
        // This fixture offer names that boundary and does not advertise a production
        // parent-kernel Fold Back.
        let mut coordinator = conduit_semantic_catalog::flow_fold_semantic_contract(
            &item,
            &accumulator,
            &0_i64.to_le_bytes(),
            None,
            count,
        )
        .unwrap();
        coordinator.inputs[0].port_id = port_id("item");
        coordinator.outputs[0].port_id = port_id("combined");
        coordinator.semantic_laws = flow_fold_activation_contract(
            &item,
            &accumulator,
            0_i64.to_le_bytes().to_vec(),
            None,
            port_id("item"),
            port_id("combined"),
            port_id("accumulator"),
            port_id("item"),
            port_id("combined"),
            count,
        )
        .laws;
        coordinator.shorthand = Some((
            coordinator.inputs[0].port_id.clone(),
            coordinator.outputs[0].port_id.clone(),
        ));
        coordinator.limits.max_queue_bytes = connection_bytes;
        advertisement.capabilities.push(
            BackOfferBuilder::new(
                coordinator,
                Back {
                    capability_id: "fixture/fold-coordinator@1".into(),
                    execution_profile_id: "fixture/fold-coordinator@1".into(),
                    implementation_id: "fixture/fold-coordinator@1".into(),
                    artifact_id: "fixture/fold-coordinator@1".into(),
                    host_calls: vec![],
                    resource_requirements: vec![],
                    authority_requirements: vec![],
                },
            )
            .build(),
        );
        let checked_fold = authored
            .expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == "flow/fold")
            .unwrap();
        let offered_fold = advertisement.capabilities.last().unwrap();
        assert_eq!(
            checked_fold.kind_contract_revision,
            offered_fold.kind_contract_revision
        );
        assert_eq!(
            checked_fold.semantic_contract,
            offered_fold.semantic_contract
        );
        assert_eq!(checked_fold.inputs, offered_fold.inputs);
        assert_eq!(checked_fold.outputs, offered_fold.outputs);
        let hosts = [advertisement];
        let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
        let plan = plan_expanded_authoring_with_activations(
            &checked,
            &authored,
            &profiles,
            &CanonicalBackCatalog::new(),
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            options(connection_bytes),
            &boundaries(&authored),
        )
        .unwrap();
        let [PlannedActivationEntry::Fold(activation)] = plan.activations.as_slice() else {
            panic!("one exact Fold");
        };
        let mut registry = standard_child_registry().unwrap();
        registry.install(pair).unwrap();
        let fragment = &plan.fragments[0];
        let mut activation_host = StdActivationHost::new(
            PreparationHostIdentity {
                host_id: fragment.host_id.clone(),
                boot_id: fragment.boot_id.clone(),
                offer_generation: fragment.offer_generation,
            },
            registry,
        );
        let mut prepared = prepare_plan_on_hosts(&plan, &mut [&mut activation_host]).unwrap();
        let mut fold = install_planned_activation(
            &plan,
            &mut prepared,
            &activation.activation_id,
            &mut activation_host,
        )
        .unwrap()
        .into_fold()
        .unwrap();

        let host = [std_host.advertisement().clone()];
        let placements = default_expanded_placements(&traversal.expanded, &host).unwrap();
        let traverse_plan = plan_expanded_authoring_with_options(
            &traversal,
            &host,
            &placements,
            &["conduit.base/local@1".into()],
            options(1024),
            &boundaries(&traversal),
        )
        .unwrap();
        let samples = (0..i32::from(count))
            .map(|index| index - 33)
            .collect::<Vec<_>>();
        let items = samples
            .iter()
            .map(|value| {
                StructuredInfoValue::leaf(item_type.clone(), value.to_le_bytes().to_vec()).unwrap()
            })
            .collect();
        let value = if let StructuredInfoTypeShape::Nominal { representation, .. } =
            collection.shape()
        {
            let payload = StructuredInfoValue::collection(representation.clone(), items).unwrap();
            StructuredInfoValue::nominal(collection.clone(), payload).unwrap()
        } else {
            StructuredInfoValue::collection(collection.clone(), items).unwrap()
        };
        let inputs = [ExternalForeInput {
            front_port_id: "vector".into(),
            track: ConnectionTrack::Payload,
            bytes: value.canonical_bytes().unwrap(),
        }];
        let mut outputs = Outputs(Vec::new());
        std_host
            .run_external_plot_to(
                traverse_plan.fragments[0].clone(),
                &inputs,
                &mut outputs,
                &mut std::io::sink(),
                &mut NoTimer,
            )
            .unwrap();
        assert_eq!(outputs.0.len(), usize::from(count));
        for (output, sample) in outputs.0.into_iter().zip(&samples) {
            assert_eq!(&*output.bytes, &sample.to_le_bytes());
            let item = ValuePayload {
                value_kind: output.value_kind.clone(),
                encoded: output.bytes.to_vec(),
            };
            assert_eq!(fold.admit(&item).unwrap(), BoundedFoldAdmission::Accepted);
            assert!((0..256).any(|_| matches!(fold.step().unwrap(), BoundedFoldState::Idle)));
        }
        assert!(fold.final_value().unwrap().is_none());
        fold.close_input().unwrap();
        let total = fold.final_value().unwrap().unwrap();
        let reference = samples
            .iter()
            .map(|&sample| scale * i64::from(sample).pow(2))
            .sum::<i64>();
        assert_eq!(total.encoded, reference.to_le_bytes());
        assert!(fold.final_value().unwrap().is_none());
    }
}

fn options(bytes: u32) -> PlanningOptions<'static> {
    static BASES: BTreeMap<(GearId, GearId), BaseImplementationId> = BTreeMap::new();
    static LINES: BTreeMap<(GearId, GearId), Vec<LineId>> = BTreeMap::new();
    PlanningOptions {
        connection_bases: &BASES,
        line_candidates: &LINES,
        connection_item_capacity: 1,
        connection_byte_capacity: bytes,
        authority_grants: &[],
        protected_resource_grants: &[],
        line_offers: &[],
    }
}

fn boundaries(
    authored: &ExpandedAuthoringPlot,
) -> BTreeMap<ForeBoundaryKey, ConnectionQueueLimits> {
    authored
        .front
        .inputs()
        .iter()
        .chain(authored.front.outputs())
        .map(|port| {
            let bound = authored
                .front
                .value_contracts()
                .iter()
                .find(|entry| match &entry.location {
                    FrontValueLocation::Input(id) => {
                        port.direction == PortDirection::Input && id == &port.port_id
                    }
                    FrontValueLocation::Output(id) => {
                        port.direction == PortDirection::Output && id == &port.port_id
                    }
                    _ => false,
                })
                .unwrap()
                .contract
                .maximum_bytes;
            (
                ForeBoundaryKey {
                    direction: port.direction,
                    front_port_id: port.port_id.clone(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bound,
                },
            )
        })
        .collect()
}

struct NoTimer;

impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("finite arithmetic has no timer");
    }
}

struct Outputs(Vec<ExternalForeDelivery>);

impl ExternalForeOutputAdapter for Outputs {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        self.0.push(output);
        Ok(())
    }
}

#[test]
fn paired_dot_source_requires_matching_exact_shapes() {
    const DOT: &str = include_str!("../../../semantics/ai/finite_integer_dot.conduit");
    let left = StructuredInfoType::leaf(kind_id("value/i32")).unwrap();
    let scalar = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
    let integer_pair = tuple_info_type(vec![left.clone(), left.clone()]).unwrap();
    let paired = CheckedValueContract::new(
        integer_pair.profile().unwrap().value_kind().clone(),
        256,
        vec![],
    )
    .unwrap();
    let accumulator_type = StructuredInfoType::leaf(kind_id("value/i64")).unwrap();
    let accumulator = CheckedValueContract::new(kind_id("value/i64"), 8, vec![]).unwrap();

    for count in [3, 64] {
        let declaration = format!("type IntegerVector<N: U16> = collection I32 = N\ntype Vector = IntegerVector<{count}>\ntype Other = IntegerVector<2>\n");
        let types =
            check_syntax_document(&parse_syntax_document(&declaration), &StartupCatalog::new())
                .unwrap();
        let collection = &types
            .native_types
            .iter()
            .find(|entry| entry.name == "Vector")
            .unwrap()
            .value_type;
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_flow_traverse_kind(
            collection,
            1024,
            &scalar,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_flow_zip_exact_kind(
            &scalar,
            &left,
            &scalar,
            &left,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_value_pair_kind(
            &accumulator,
            &accumulator_type,
            &paired,
            &integer_pair,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let offset = DOT.find("\n\n").unwrap();
        let (imports, definitions) = DOT.split_at(offset);
        let source = format!("{imports}\n{declaration}{definitions}\nplot fixture/dot (\n >> left: Vector <= 1024B\n >> right: Vector <= 1024B\n total: I64 <= 8B >>\n) {{\n dot: numeric/dot(samples = Vector, capacity = {count})\n left >> dot.left\n right >> dot.right\n dot.result >> total\n}}\n");
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let expanded =
            expand_canonical_plot_for_authoring(&checked, "fixture/dot", &profiles).unwrap();
        assert_eq!(
            expanded.expanded.activations[0].mode.maximum_items(),
            Some(count)
        );
        assert_eq!(
            expanded
                .expanded
                .gears
                .iter()
                .filter(|gear| gear.kind_id.as_str() == "flow/zip/exact")
                .count(),
            1
        );

        let malformed = source.replace(">> right: Vector", ">> right: Other");
        let checked = check_syntax_document(&parse_syntax_document(&malformed), &startup).unwrap();
        assert!(expand_canonical_plot_for_authoring(&checked, "fixture/dot", &profiles).is_err());
    }
}
