//! Authoring checks for exact finite traversal and source reductions.
use conduit_core::*;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{flow_activation::PreparedValuePairFactory, ExternalForeInput, StdHost};
#[path = "common_numeric_fold/collection_play.rs"]
mod collection_play;
mod common_numeric_fold;
#[path = "flow_traverse/exact_zip_alias.rs"]
mod exact_zip_alias;
#[path = "flow_traverse/full_dot.rs"]
mod full_dot;
use exact_zip_alias::ExactZipComparison;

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
        let mut advertisement = StdHost::new().advertisement().clone();
        advertisement.capabilities.push(traversal_offer.clone());
        let fold = common_numeric_fold::prepare_fold(
            &checked,
            &profiles,
            &authored,
            &combine,
            advertisement,
            pair,
        );
        let samples = (0..i32::from(count))
            .map(|index| index - 33)
            .collect::<Vec<_>>();
        let inputs = [ExternalForeInput {
            front_port_id: "vector".into(),
            track: ConnectionTrack::Payload,
            bytes: vector_value(collection, &item_type, &samples),
        }];
        let outputs =
            common_numeric_fold::run_producer(&traversal, vec![traversal_offer], 1024, &inputs);
        assert_eq!(outputs.len(), usize::from(count));
        for (output, sample) in outputs.iter().zip(&samples) {
            assert_eq!(&*output.bytes, &sample.to_le_bytes());
        }
        let total = common_numeric_fold::finish_fold(fold, outputs);
        let reference = samples
            .iter()
            .map(|&sample| scale * i64::from(sample).pow(2))
            .sum::<i64>();
        assert_eq!(total, reference);
    }
}

#[test]
fn paired_dot_runs_at_two_sizes_and_refuses_mismatched_shapes() {
    const DOT: &str = include_str!("../../../semantics/ai/finite_integer_dot.conduit");
    let left = StructuredInfoType::leaf(kind_id("value/i32")).unwrap();
    let scalar = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
    let integer_pair = tuple_info_type(vec![left.clone(), left.clone()]).unwrap();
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
        conduit_semantic_catalog::install_flow_zip_bounded_exact_kind(
            &scalar,
            &left,
            &scalar,
            &left,
            count,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let exact = conduit_std_offers::flow_zip_exact_offer(&scalar, &left, &scalar, &left, count)
            .unwrap();
        let paired = exact
            .semantic_contract
            .value_contracts()
            .iter()
            .find(|port| matches!(&port.location, FrontValueLocation::Output(_)))
            .unwrap()
            .contract
            .clone();
        let paired_bytes = paired.maximum_bytes;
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
        let source = format!(
            "{imports}\n{declaration}{definitions}
plot fixture/dot (
 >> left: Vector <= 1024B
 >> right: Vector <= 1024B
 total: I64 <= 8B >>
) {{
 dot: numeric/dot(samples = Vector)
 left >> dot.left
 right >> dot.right
 dot.result >> total
}}
plot fixture/pairs (
 >> left: Vector <= 1024B
 >> right: Vector <= 1024B
 paired: IntegerPair...| <= {paired_bytes}B >>
) {{
 left-elements: flow/traverse()
 right-elements: flow/traverse()
 zip: flow/zip/exact()
 left >> left-elements.collection
 right >> right-elements.collection
 left-elements.values >> zip.left
 right-elements.values >> zip.right
 zip.paired >> paired
}}
plot fixture/dot-fold (
 >> paired: IntegerPair...| <= {paired_bytes}B
 total: I64 <= 8B >>
) {{
 fold: fold(0, maximum-items = extent(Vector)) numeric/combine-product()
 paired >> fold.item
 fold.combined >> total
}}
"
        );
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

        let producer =
            expand_canonical_plot_for_authoring(&checked, "fixture/pairs", &profiles).unwrap();
        let reducer =
            expand_canonical_plot_for_authoring(&checked, "fixture/dot-fold", &profiles).unwrap();
        let combine =
            expand_canonical_plot_for_authoring(&checked, "numeric/combine-product", &profiles)
                .unwrap();
        let host = StdHost::new();
        let [owner] = reducer.expanded.gears.as_slice() else {
            panic!("one bounded Fold coordinator");
        };
        let mut unsupported = host.advertisement().clone();
        unsupported
            .capabilities
            .retain(|offer| !owner.accepts_realization(offer));
        assert!(matches!(
            conduit_planner::default_expanded_placements(&reducer.expanded, &[unsupported]),
            Err(conduit_planner::PlannerError::UnknownCapability(kind))
                if kind == owner.kind_id.as_str()
        ));
        let traversal = conduit_std_offers::flow_traverse_offer(collection, 1024, &scalar).unwrap();
        let connection_bytes = exact.limits.max_queue_bytes;
        let pair =
            PreparedValuePairFactory::new(&accumulator, &accumulator_type, &paired, &integer_pair)
                .unwrap();
        let fold = common_numeric_fold::prepare_fold(
            &checked,
            &profiles,
            &reducer,
            &combine,
            host.advertisement().clone(),
            pair,
        );
        let a = (0..i32::from(count)).map(|i| i - 31).collect::<Vec<_>>();
        let b = (0..i32::from(count))
            .map(|i| 7 - (i % 11))
            .collect::<Vec<_>>();
        let inputs = [
            ExternalForeInput {
                front_port_id: "left".into(),
                track: ConnectionTrack::Payload,
                bytes: vector_value(collection, &left, &a),
            },
            ExternalForeInput {
                front_port_id: "right".into(),
                track: ConnectionTrack::Payload,
                bytes: vector_value(collection, &left, &b),
            },
        ];
        let offers = vec![traversal, exact];
        let (plan, outputs) = common_numeric_fold::run_producer_with_plan(
            &producer,
            offers.clone(),
            connection_bytes,
            &inputs,
        );
        assert_eq!(outputs.len(), usize::from(count));
        let comparison = ExactZipComparison {
            source: &source,
            startup: &startup,
            profiles: &profiles,
            offers: &offers,
            connection_bytes,
            inputs: &inputs,
            named_plan: &plan,
            named_outputs: &outputs,
        };
        comparison.compare_aliases();
        let reference = a
            .iter()
            .zip(&b)
            .map(|(&x, &y)| i64::from(x) * i64::from(y))
            .sum::<i64>();
        assert_eq!(
            common_numeric_fold::finish_fold(fold, outputs.clone()),
            reference
        );
        let explicit_source = source.replace(
            "maximum-items = extent(Vector)",
            &format!("maximum-items = {count}"),
        );
        assert_ne!(explicit_source, source);
        let explicit =
            check_syntax_document(&parse_syntax_document(&explicit_source), &startup).unwrap();
        let explicit_reducer =
            expand_canonical_plot_for_authoring(&explicit, "fixture/dot-fold", &profiles).unwrap();
        assert_eq!(
            reducer.expanded.checked_plot_id,
            explicit_reducer.expanded.checked_plot_id
        );
        assert_eq!(
            reducer.expanded.expanded_plot_id,
            explicit_reducer.expanded.expanded_plot_id
        );
        assert_ne!(
            reducer.expanded.source_document_id,
            explicit_reducer.expanded.source_document_id
        );
        let explicit_combine =
            expand_canonical_plot_for_authoring(&explicit, "numeric/combine-product", &profiles)
                .unwrap();
        let pair =
            PreparedValuePairFactory::new(&accumulator, &accumulator_type, &paired, &integer_pair)
                .unwrap();
        let explicit_fold = common_numeric_fold::prepare_fold(
            &explicit,
            &profiles,
            &explicit_reducer,
            &explicit_combine,
            host.advertisement().clone(),
            pair,
        );
        let smaller = count - 1;
        let limited_source = source.replace(
            "maximum-items = extent(Vector)",
            &format!("maximum-items = {smaller}"),
        );
        let limited =
            check_syntax_document(&parse_syntax_document(&limited_source), &startup).unwrap();
        let limited_reducer =
            expand_canonical_plot_for_authoring(&limited, "fixture/dot-fold", &profiles).unwrap();
        let limited_combine =
            expand_canonical_plot_for_authoring(&limited, "numeric/combine-product", &profiles)
                .unwrap();
        let pair =
            PreparedValuePairFactory::new(&accumulator, &accumulator_type, &paired, &integer_pair)
                .unwrap();
        let mut limited_fold = common_numeric_fold::prepare_fold(
            &limited,
            &profiles,
            &limited_reducer,
            &limited_combine,
            host.advertisement().clone(),
            pair,
        );
        verify_fold_capacity(&mut limited_fold, &outputs, smaller);
        assert_eq!(
            common_numeric_fold::finish_fold(explicit_fold, outputs),
            reference
        );
        full_dot::compare(
            &source,
            &startup,
            &profiles,
            &offers,
            &inputs,
            || {
                PreparedValuePairFactory::new(
                    &accumulator,
                    &accumulator_type,
                    &paired,
                    &integer_pair,
                )
                .unwrap()
            },
            reference,
        );

        let malformed = source.replacen(">> right: Vector", ">> right: Other", 1);
        let checked = check_syntax_document(&parse_syntax_document(&malformed), &startup).unwrap();
        assert!(expand_canonical_plot_for_authoring(&checked, "fixture/dot", &profiles).is_err());
    }
}

fn verify_fold_capacity(
    fold: &mut conduit_composite::BoundedFoldActivationHost,
    outputs: &[conduit_std_host::ExternalForeDelivery],
    maximum_items: u16,
) {
    use conduit_composite::{BoundedFoldAdmission, BoundedFoldState};
    let (excess, admitted) = outputs.split_last().unwrap();
    for output in admitted {
        let payload = ValuePayload {
            value_kind: output.value_kind.clone(),
            encoded: output.bytes.to_vec(),
        };
        assert_eq!(
            fold.admit(&payload).unwrap(),
            BoundedFoldAdmission::Accepted
        );
        assert!((0..256).any(|_| matches!(fold.step().unwrap(), BoundedFoldState::Idle)));
    }
    let payload = ValuePayload {
        value_kind: excess.value_kind.clone(),
        encoded: excess.bytes.to_vec(),
    };
    assert_eq!(
        fold.admit(&payload).unwrap(),
        BoundedFoldAdmission::MaximumItemsExceeded { maximum_items }
    );
}

fn vector_value(
    collection: &StructuredInfoType,
    item_type: &StructuredInfoType,
    samples: &[i32],
) -> Vec<u8> {
    let items = samples
        .iter()
        .map(|value| {
            StructuredInfoValue::leaf(item_type.clone(), value.to_le_bytes().to_vec()).unwrap()
        })
        .collect();
    let value = if let StructuredInfoTypeShape::Nominal { representation, .. } = collection.shape()
    {
        let payload = StructuredInfoValue::collection(representation.clone(), items).unwrap();
        StructuredInfoValue::nominal(collection.clone(), payload).unwrap()
    } else {
        StructuredInfoValue::collection(collection.clone(), items).unwrap()
    };
    value.canonical_bytes().unwrap()
}
