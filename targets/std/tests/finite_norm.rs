//! Standalone source norm over an installed finite collection traversal.
#[path = "common_numeric_fold/collection_play.rs"]
mod collection_play;
mod common_numeric_fold;

use conduit_core::*;
use conduit_plot::*;
use conduit_std_host::flow_activation::PreparedValuePairFactory;
use conduit_std_host::{ExternalForeInput, StdHost};

const SOURCE: &str = include_str!("../../../semantics/ai/finite_float_norm.conduit");

fn authored_norm(values: &[f32], maximum_items: u16) -> Option<f64> {
    let element = StructuredInfoType::leaf(kind_id(F32_INFO_ID)).unwrap();
    let component = CheckedValueContract::new(kind_id(F32_INFO_ID), 4, vec![]).unwrap();
    let declaration = format!(
        "type Samples = collection F32 = {}\ntype NormTotal = {{\n    squared: F64\n}}\n",
        values.len()
    );
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    let types = check_syntax_document(&parse_syntax_document(&declaration), &startup).unwrap();
    let type_named = |name| {
        &types
            .native_types
            .iter()
            .find(|ty| ty.name == name)
            .unwrap()
            .value_type
    };
    let collection = type_named("Samples");
    let totals = type_named("NormTotal");
    let accumulator =
        CheckedValueContract::new(totals.profile().unwrap().value_kind().clone(), 256, vec![])
            .unwrap();
    conduit_semantic_catalog::install_flow_traverse_kind(
        collection,
        1024,
        &component,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    conduit_semantic_catalog::install_value_pair_kind(
        &accumulator,
        totals,
        &component,
        &element,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    let source = format!(
        "{SOURCE}\ntype Samples = collection F32 = {}\n\
         plot fixture (\n >> vector: Samples <= 1024B\n result: NormResult <= 256B >>\n) {{\n\
         norm: numeric/norm(samples = Samples, capacity = {maximum_items})\n\
         vector >> norm.vector\n norm.result >> result\n}}\n\
         plot fixture/traverse (\n >> vector: Samples <= 1024B\n elements: F32...| <= 4B >>\n) {{\n\
         vector >> flow/traverse() >> elements\n}}\n",
        values.len(),
    );
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let expand = |name| expand_canonical_plot_for_authoring(&checked, name, &profiles).unwrap();
    let authored = expand("fixture");
    let producer = expand("fixture/traverse");
    let combine = expand("numeric/combine-norm");
    let pair = PreparedValuePairFactory::new(&accumulator, totals, &component, &element).unwrap();
    let mut advertisement = StdHost::new().advertisement().clone();
    let traversal = conduit_std_offers::flow_traverse_offer(collection, 1024, &component).unwrap();
    advertisement.capabilities.push(traversal.clone());
    let fold = common_numeric_fold::prepare_fold(
        &checked,
        &profiles,
        &authored,
        &combine,
        advertisement,
        pair,
    );
    let inputs = [ExternalForeInput {
        front_port_id: port_id("vector"),
        track: ConnectionTrack::Payload,
        bytes: common_numeric_fold::encode_vector(collection, &element, values),
    }];
    let deliveries = common_numeric_fold::run_producer(&producer, vec![traversal], 1024, &inputs);
    assert_eq!(deliveries.len(), values.len());
    let value = common_numeric_fold::finish_fold_value(fold, deliveries);
    let result = common_numeric_fold::evaluate_result(&authored, "numeric/finish-norm", &value);
    match result.shape() {
        StructuredInfoValueShape::Variant {
            tag: "zero_norm", ..
        } => None,
        StructuredInfoValueShape::Variant {
            tag: "length",
            payload,
        } => {
            let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
                panic!("F64 norm");
            };
            Some(f64::from_le_bytes(bytes.try_into().unwrap()))
        }
        outcome => panic!("unexpected norm outcome {outcome:?}"),
    }
}

#[test]
fn norm_preserves_exact_shape_and_distinguishes_zero_norm() {
    assert_eq!(authored_norm(&[3.0, 0.0, -4.0], 8), Some(5.0));
    assert_eq!(authored_norm(&[0.0, -0.0, 0.0], 3), None);
    let values = (0..64).map(|i| f32::from_bits(i + 1)).collect::<Vec<_>>();
    let reference = values
        .iter()
        .map(|&v| f64::from(v).powi(2))
        .sum::<f64>()
        .sqrt();
    assert_eq!(authored_norm(&values, 64), Some(reference));
}

#[test]
fn normalization_specializes_the_collection_and_reuses_the_same_norm() {
    use conduit_composite::{BoundedActivationAdmission, BoundedActivationState};
    const NORMALIZE: &str = include_str!("../../../semantics/ai/finite_float_normalize.conduit");
    let (norm_import, norm_source) = SOURCE.split_once('\n').unwrap();
    let (normalize_import, normalize_source) = NORMALIZE.split_once('\n').unwrap();
    let totals = check_syntax_document(
        &parse_syntax_document("type NormTotal = {\n squared: F64\n}\n"),
        &StartupCatalog::new(),
    )
    .unwrap()
    .native_types
    .remove(0)
    .value_type;
    let total_contract =
        CheckedValueContract::new(totals.profile().unwrap().value_kind().clone(), 256, vec![])
            .unwrap();
    let float = StructuredInfoType::leaf(kind_id(F32_INFO_ID)).unwrap();
    let element = CheckedValueContract::new(kind_id(F32_INFO_ID), 4, vec![]).unwrap();
    for count in [3u16, 64] {
        let declarations = format!(
            "type Vector = collection F32 = {count}\ntype NormResult =\n length F64\n | zero_norm\n | invalid_norm\n"
        );
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        let types = check_syntax_document(&parse_syntax_document(&declarations), &startup).unwrap();
        let type_named = |name| {
            &types
                .native_types
                .iter()
                .find(|ty| ty.name == name)
                .unwrap()
                .value_type
        };
        let vector = type_named("Vector");
        let norm = type_named("NormResult");
        let norm_contract =
            CheckedValueContract::new(norm.profile().unwrap().value_kind().clone(), 256, vec![])
                .unwrap();
        conduit_semantic_catalog::install_flow_traverse_kind(
            vector,
            1024,
            &element,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_current_sample_finite_kind(
            &norm_contract,
            &element,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_flow_zip_bounded_exact_kind(
            &element,
            &float,
            &norm_contract,
            norm,
            count,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_value_pair_kind(
            &total_contract,
            &totals,
            &element,
            &float,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_flow_singleton_configured_kind(
            &norm_contract,
            norm,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        conduit_semantic_catalog::install_flow_coalesce_finite_kind(
            &norm_contract,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let singleton = conduit_std_offers::flow_singleton_offer(&norm_contract, norm).unwrap();
        let coalesce = conduit_std_offers::flow_coalesce_finite_offer(&norm_contract);
        let traversal = conduit_std_offers::flow_traverse_offer(vector, 1024, &element).unwrap();
        let sample =
            conduit_std_offers::current_sample_finite_offer(&norm_contract, &element).unwrap();
        let zip =
            conduit_std_offers::flow_zip_exact_offer(&element, &float, &norm_contract, norm, count)
                .unwrap();
        let pair_bytes = zip
            .semantic_contract
            .value_contracts()
            .iter()
            .find(|port| matches!(&port.location, FrontValueLocation::Output(_)))
            .unwrap()
            .contract
            .maximum_bytes;
        let connection_bytes = zip.limits.max_queue_bytes;
        let source = format!(
            "{norm_import}\n{normalize_import}\n{norm_source}\n{normalize_source}\ntype Vector = collection F32 = {count}\n\
            plot normalize-fixture (\n >> vector: Vector <= 1024B\n >> norm: $NormResult <= 256B\n results: NormalizedComponent...| <= 256B >>\n) {{\n\
            normalize: numeric/normalize(samples = Vector, capacity = {count})\n\
            vector >> normalize.vector\n norm >> normalize.norm\n normalize.results >> results\n}}\n\
            plot collection-fixture (\n >> vector: Vector <= 1024B\n results: NormalizedComponent...| <= 256B >>\n) {{\n\
            normalize: numeric/normalize-collection(samples = Vector, capacity = {count})\n\
            vector >> normalize.vector\n normalize.results >> results\n}}\n\n\
            plot pairs-fixture (\n >> vector: Vector <= 1024B\n >> norm: NormResult <= 256B\n pairs: NormalizePair...| <= {pair_bytes}B >>\n) {{\n\
            traverse: flow/traverse()\n lift: flow/singleton()\n retain: flow/coalesce-latest-finite()\n sample: current/sample/finite()\n zip: flow/zip/exact()\n\
            vector >> traverse.collection\n norm >> lift.value\n lift.flow >> retain.in\n retain.out >> sample.current\n traverse.values >> sample.trigger\n\
            traverse.values >> zip.left\n sample.value >> zip.right\n zip.paired >> pairs\n}}\n"
        );
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let expand = |name| expand_canonical_plot_for_authoring(&checked, name, &profiles).unwrap();
        let normalized = expand("normalize-fixture");
        assert_eq!(
            normalized.expanded.activations[0].mode.maximum_items(),
            Some(count)
        );
        let composed = expand("collection-fixture");
        assert_eq!(composed.front.inputs().len(), 1);
        assert_eq!(composed.expanded.activations.len(), 2);
        assert!(composed
            .expanded
            .activations
            .iter()
            .all(|activation| { activation.mode.maximum_items() == Some(count) }));
        let pairs = expand("pairs-fixture");
        let divide = expand("numeric/normalize-component");
        let values = (0..count)
            .map(|i| (f32::from(i) - 15.0) * 0.5)
            .collect::<Vec<_>>();
        let reference_norm = authored_norm(&values, count).unwrap();
        let cases = match norm.shape() {
            StructuredInfoTypeShape::Variant { cases, .. } => cases,
            _ => panic!("norm outcome"),
        };
        let ty = cases
            .iter()
            .find(|case| case.tag() == "length")
            .unwrap()
            .payload_type();
        let payload =
            StructuredInfoValue::leaf(ty.clone(), reference_norm.to_le_bytes().to_vec()).unwrap();
        let length = StructuredInfoValue::variant(norm.clone(), "length", payload)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        let inputs = [
            ExternalForeInput {
                front_port_id: port_id("norm"),
                track: ConnectionTrack::Payload,
                bytes: length,
            },
            ExternalForeInput {
                front_port_id: port_id("vector"),
                track: ConnectionTrack::Payload,
                bytes: common_numeric_fold::encode_vector(vector, &float, &values),
            },
        ];
        let offers = vec![traversal, sample, zip, singleton, coalesce];
        let mut advertisement = StdHost::new().advertisement().clone();
        advertisement.capabilities.extend(offers.iter().cloned());
        let mut composed_advertisement = advertisement.clone();
        let pair =
            PreparedValuePairFactory::new(&total_contract, &totals, &element, &float).unwrap();
        composed_advertisement
            .capabilities
            .push(pair.offer().clone());
        let combine = expand("numeric/combine-norm");
        let composed_plan = common_numeric_fold::plan_numeric_activations(
            &checked,
            &profiles,
            &composed,
            &[&combine, &divide],
            composed_advertisement,
            pair.offer().limits.max_queue_bytes,
        );
        assert!(verify_plan(&composed_plan));
        assert_eq!(composed_plan.activations.len(), 2);

        let mut normalized_count = 0;
        collection_play::run(
            composed_plan,
            &composed.front,
            pair,
            vec![inputs[1].bytes.clone()],
            |sequence, bytes| {
                assert_eq!(sequence, normalized_count as u64);
                let result = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
                assert_eq!(
                    normalized_component(&result),
                    f64::from(values[normalized_count]) / reference_norm
                );
                normalized_count += 1;
            },
        );
        assert_eq!(normalized_count, values.len());

        let mut each = common_numeric_fold::prepare_each(
            &checked,
            &profiles,
            &normalized,
            &divide,
            advertisement,
            connection_bytes,
        );
        let pairs = common_numeric_fold::run_producer(&pairs, offers, connection_bytes, &inputs);
        assert_eq!(pairs.len(), values.len());
        let last = pairs.last().unwrap();
        let extra = ValuePayload {
            value_kind: last.value_kind.clone(),
            encoded: last.bytes.to_vec(),
        };
        let mut squares = 0.0;
        for (sequence, (pair, component)) in pairs.into_iter().zip(values).enumerate() {
            let item = ValuePayload {
                value_kind: pair.value_kind.clone(),
                encoded: pair.bytes.to_vec(),
            };
            let sequence = sequence as u64;
            assert_eq!(
                each.activate(sequence, &item).unwrap(),
                BoundedActivationAdmission::Accepted { sequence }
            );
            let result = (0..128)
                .find_map(|_| {
                    each.step().unwrap();
                    let (output_sequence, output) = each.output().unwrap()?;
                    assert_eq!(output_sequence, sequence);
                    Some(StructuredInfoValue::from_canonical_bytes(&output.encoded).unwrap())
                })
                .expect("admitted normalization child output");
            each.complete_output(sequence).unwrap();
            assert!((0..128).any(|_| {
                each.step().unwrap() == &BoundedActivationState::Succeeded { sequence }
            }));
            let normalized = normalized_component(&result);
            assert_eq!(normalized, f64::from(component) / reference_norm);
            squares += normalized.powi(2);
        }
        assert_eq!(
            each.activate(u64::from(count), &extra).unwrap(),
            BoundedActivationAdmission::MaximumItemsExceeded {
                sequence: u64::from(count),
                maximum_items: count,
            }
        );
        each.close_input().unwrap();
        assert_eq!(each.step().unwrap(), &BoundedActivationState::Drained);
        assert!((squares - 1.0).abs() < 1e-14);
    }
}

fn normalized_component(result: &StructuredInfoValue) -> f64 {
    let StructuredInfoValueShape::Variant {
        tag: "element",
        payload,
    } = result.shape()
    else {
        panic!("normalized element");
    };
    let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
        panic!("F64 element");
    };
    f64::from_le_bytes(bytes.try_into().unwrap())
}
