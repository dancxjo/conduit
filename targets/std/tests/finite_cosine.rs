//! A checked embedding pair feeds the authored binary64 cosine Fold.
mod common_numeric_fold;

use conduit_ai::{
    CompatibleMetrics, Embedding, EmbeddingNormalization, EmbeddingProfile, MetadataFilters,
    SimilarityMetric, SimilarityQuery, SimilarityScore, VectorRefusal,
};
use conduit_core::*;
use conduit_plot::*;
use conduit_std_host::flow_activation::PreparedValuePairFactory;
use conduit_std_host::{ExternalForeInput, StdHost};

const SOURCE: &str = include_str!("../../../semantics/ai/finite_float_cosine.conduit");

fn embedding(elements: &[f32], space: &str) -> Embedding {
    Embedding::from_values(
        EmbeddingProfile {
            identity: "profile/fixture".into(),
            semantic_space_identity: space.into(),
            model_identity: "model/fixture".into(),
            provider_identity: "provider/fixture".into(),
            dimensions: elements.len().try_into().unwrap(),
            normalization: EmbeddingNormalization::None,
            compatible_metrics: CompatibleMetrics::new(true, false, false).unwrap(),
        },
        elements.to_vec(),
    )
    .unwrap()
}

fn checked_cosine(left: &Embedding, right: &Embedding) -> Result<Option<f64>, VectorRefusal> {
    let (left, right) = left.cosine_operands(right)?;
    let count = u16::try_from(*left.dimensions()).unwrap();
    let float = StructuredInfoType::leaf(kind_id(F32_INFO_ID)).unwrap();
    let component = CheckedValueContract::new(kind_id(F32_INFO_ID), 4, vec![]).unwrap();
    let pair_type = tuple_info_type(vec![float.clone(), float.clone()]).unwrap();
    let pair_contract = CheckedValueContract::new(
        pair_type.profile().unwrap().value_kind().clone(),
        256,
        vec![],
    )
    .unwrap();
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_flow_zip_bounded_exact_kind(
        &component,
        &float,
        count,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    let declarations = SOURCE.split_once("type CosineTotals").unwrap().1;
    let totals_source = format!(
        "type CosineTotals{}",
        declarations.split_once("type CosineResult").unwrap().0
    );
    let types = check_syntax_document(&parse_syntax_document(&totals_source), &startup).unwrap();
    let totals = types.native_types[0].value_type.clone();
    let accumulator =
        CheckedValueContract::new(totals.profile().unwrap().value_kind().clone(), 512, vec![])
            .unwrap();
    conduit_semantic_catalog::install_value_pair_kind(
        &accumulator,
        &totals,
        &pair_contract,
        &pair_type,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    let vector_source = format!("type EmbeddingVector = collection F32 = {count}\n");
    let vector_types =
        check_syntax_document(&parse_syntax_document(&vector_source), &startup).unwrap();
    let vector = &vector_types.native_types[0].value_type;
    conduit_semantic_catalog::install_flow_traverse_kind(
        vector,
        1024,
        &component,
        &mut startup,
        &mut profiles,
    )
    .unwrap();
    let traversal = conduit_std_offers::flow_traverse_offer(vector, 1024, &component).unwrap();
    let exact =
        conduit_std_offers::flow_zip_exact_offer(&component, &float, &component, &float, count)
            .unwrap();
    let connection_bytes = exact.limits.max_queue_bytes;
    let paired_bytes = exact
        .semantic_contract
        .value_contracts()
        .iter()
        .find(|port| matches!(&port.location, FrontValueLocation::Output(_)))
        .unwrap()
        .contract
        .maximum_bytes;
    let source = format!(
        "{SOURCE}\n{vector_source}\nplot fixture (\n >> pairs: EmbeddingPair...| <= 256B\n result: CosineResult <= 512B >>\n) {{\n cosine: numeric/cosine(capacity = {count})\n pairs >> cosine.pairs\n cosine.result >> result\n}}\n\nplot fixture/pairs (\n >> left: EmbeddingVector <= 1024B\n >> right: EmbeddingVector <= 1024B\n paired: EmbeddingPair...| <= {paired_bytes}B >>\n) {{\n left-elements: flow/traverse()\n right-elements: flow/traverse()\n zip: flow/zip/exact()\n left >> left-elements.collection\n right >> right-elements.collection\n left-elements.values >> zip.left\n right-elements.values >> zip.right\n zip.paired >> paired\n}}\n"
    );
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "fixture", &profiles).unwrap();
    let combine =
        expand_canonical_plot_for_authoring(&checked, "numeric/combine-cosine", &profiles).unwrap();
    let pair =
        PreparedValuePairFactory::new(&accumulator, &totals, &pair_contract, &pair_type).unwrap();
    let fold = common_numeric_fold::prepare_fold(
        &checked,
        &profiles,
        &authored,
        &combine,
        StdHost::new().advertisement().clone(),
        pair,
    );

    let producer =
        expand_canonical_plot_for_authoring(&checked, "fixture/pairs", &profiles).unwrap();
    let inputs = [("left", left), ("right", right)].map(|(port, embedding)| ExternalForeInput {
        front_port_id: port_id(port),
        track: ConnectionTrack::Payload,
        bytes: encode_vector(vector, &float, &embedding.values_f32()),
    });
    let deliveries = common_numeric_fold::run_producer(
        &producer,
        vec![traversal, exact],
        connection_bytes,
        &inputs,
    );
    let value = common_numeric_fold::finish_fold_value(fold, deliveries);
    let finalize_id = &authored
        .expanded
        .provenance
        .iter()
        .find(|provenance| provenance.source_plot == "numeric/finish-cosine")
        .unwrap()
        .gear_id;
    let finalize = authored
        .expanded
        .gears
        .iter()
        .find(|gear| gear.gear_id.as_str() == finalize_id)
        .unwrap();
    let ConfigurationValue::Text(encoded) = &finalize.configuration[0].value else {
        panic!("cosine expression");
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    let mut evaluator = PreparedPortableExpressionEvaluator::new(&program).unwrap();
    let bytes = evaluator.evaluate(&value.encoded).unwrap();
    let result = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    match result.shape() {
        StructuredInfoValueShape::Variant {
            tag: "zero_norm", ..
        } => Ok(None),
        StructuredInfoValueShape::Variant {
            tag: "score",
            payload,
        } => {
            let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
                panic!("F64 score");
            };
            Ok(Some(f64::from_le_bytes(bytes.try_into().unwrap())))
        }
        outcome => panic!("unexpected cosine outcome {outcome:?}"),
    }
}

fn encode_vector(
    vector: &StructuredInfoType,
    element: &StructuredInfoType,
    values: &[f32],
) -> Vec<u8> {
    let items = values
        .iter()
        .map(|value| {
            StructuredInfoValue::leaf(element.clone(), value.to_le_bytes().to_vec()).unwrap()
        })
        .collect();
    let value = if let StructuredInfoTypeShape::Nominal { representation, .. } = vector.shape() {
        let payload = StructuredInfoValue::collection(representation.clone(), items).unwrap();
        StructuredInfoValue::nominal(vector.clone(), payload).unwrap()
    } else {
        StructuredInfoValue::collection(vector.clone(), items).unwrap()
    };
    value.canonical_bytes().unwrap()
}

#[test]
fn cosine_is_profile_checked_and_retains_binary64_range_at_two_sizes() {
    let query = SimilarityQuery {
        embedding: embedding(&[1.0, 2.0, 3.0], "space"),
        metric: SimilarityMetric::CosineSimilarity,
        top_k: 1,
        threshold: None,
        filters: MetadataFilters::from_values(vec![]).unwrap(),
        temporal_intent: None,
    };
    let candidate = embedding(&[2.0, -2.0, 1.0], "space");
    let SimilarityScore::Similarity(native) = query.score(&candidate).unwrap() else {
        panic!("native cosine score");
    };
    let authored = checked_cosine(&query.embedding, &candidate)
        .unwrap()
        .unwrap();
    assert!((authored - f64::from(native.get().value())).abs() < 1e-7);

    let left = [f32::MAX, f32::MAX, 0.0];
    let right = [f32::MAX, 0.0, f32::MAX];
    let score = checked_cosine(&embedding(&left, "space"), &embedding(&right, "space"))
        .unwrap()
        .unwrap();
    assert!((score - 0.5).abs() < 1e-14);
    assert_eq!(
        checked_cosine(
            &embedding(&left, "space"),
            &embedding(&right, "other-space")
        ),
        Err(VectorRefusal::SemanticSpaceMismatch)
    );
    assert_eq!(
        checked_cosine(&embedding(&left, "space"), &embedding(&[0.; 3], "space")),
        Ok(None)
    );
    let left = (0..64).map(|i| f32::from_bits(i + 1)).collect::<Vec<_>>();
    let right = left.iter().rev().map(|value| -*value).collect::<Vec<_>>();
    let dot = left
        .iter()
        .zip(&right)
        .map(|(&l, &r)| f64::from(l) * f64::from(r))
        .sum::<f64>();
    let norm = |vector: &[f32]| {
        vector
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let score = checked_cosine(&embedding(&left, "space"), &embedding(&right, "space"))
        .unwrap()
        .unwrap();
    assert!((score - dot / (norm(&left) * norm(&right))).abs() < 1e-14);
}
