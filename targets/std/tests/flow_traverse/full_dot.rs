//! Complete sealed hosted Plays for explicit and concise dot products.
use super::*;
use conduit_composite::{KernelCompositeError, KernelCompositeStatus};

pub(super) fn compare(
    concise: &str,
    startup: &StartupCatalog,
    profiles: &ProfileCatalog,
    offers: &[CapabilityOffer],
    inputs: &[ExternalForeInput],
    pair_factory: impl Fn() -> PreparedValuePairFactory,
    expected: i64,
) {
    let explicit = concise
        .replace(
            "    left >> flow/traverse() >> zipped.left\n    right >> flow/traverse() >> zipped.right",
            "    first: flow/traverse()\n    second: flow/traverse()\n    left >> first.collection\n    right >> second.collection\n    first.values >> zipped.left\n    second.values >> zipped.right",
        )
        .replace(
            "    pair.paired >> numeric/add-product() >> numeric/retain-dot() >> combined",
            "    product: numeric/add-product()\n    retain: numeric/retain-dot()\n    pair.paired >> product.pair\n    product.result >> retain.value\n    retain.total >> combined",
        );
    assert_ne!(concise, explicit);
    let alias = |glyph| {
        let body = explicit.replace(
            "    first.values >> zipped.left\n    second.values >> zipped.right\n    zipped.paired >> sum.item",
            &format!("    first.values {glyph} second.values >> sum.item"),
        );
        assert_ne!(body, explicit);
        format!(
            "sans glyphs\nwith flow/zip/exact as {glyph}\n{}",
            body.replace("    zipped: flow/zip/exact\n", ""),
        )
    };
    let unicode = alias("⋈");
    let ascii = alias("&>");
    let host = StdHost::new();
    let mut plans = Vec::new();
    let mut steps_to_completion = Vec::new();
    for source in [concise, &explicit, &unicode, &ascii] {
        let checked = check_syntax_document(&parse_syntax_document(source), startup).unwrap();
        if source == unicode || source == ascii {
            let mut bindings = checked
                .source_sugar_expansions
                .iter()
                .filter(|entry| matches!(entry.authored.as_str(), "⋈" | "&>"));
            let expansion = bindings
                .next()
                .expect("glyph in the concrete dot specialization");
            assert!(bindings.next().is_none());
            assert_eq!(expansion.plot, "numeric/dot");
            assert_eq!(expansion.ordinary_kind, "flow/zip/exact");
            assert_eq!(
                &source[expansion.source_span.start..expansion.source_span.end],
                expansion.authored
            );
            assert!(checked
                .plots
                .iter()
                .any(|plot| plot.checked_plot_id == expansion.checked_plot_id));
        }
        let authored =
            expand_canonical_plot_for_authoring(&checked, "fixture/dot", profiles).unwrap();
        let combine =
            expand_canonical_plot_for_authoring(&checked, "numeric/combine-product", profiles)
                .unwrap();
        let pair = pair_factory();
        let mut advertisement = host.advertisement().clone();
        advertisement.capabilities.extend_from_slice(offers);
        advertisement.capabilities.push(pair.offer().clone());
        let plan = common_numeric_fold::plan_numeric_activations(
            &checked,
            profiles,
            &authored,
            &[&combine],
            advertisement,
            pair.offer().limits.max_queue_bytes,
        );
        assert!(verify_plan(&plan));
        plans.push(plan.clone());
        let mut result = None;
        let vectors: Vec<_> = authored
            .front
            .inputs()
            .iter()
            .map(|port| {
                inputs
                    .iter()
                    .find(|input| input.front_port_id == port.port_id)
                    .unwrap()
                    .bytes
                    .clone()
            })
            .collect();
        check_cancel_with_held_result(
            plan.clone(),
            &authored.front,
            pair_factory(),
            vectors.clone(),
        );
        refuses_empty_collection(
            plan.clone(),
            &authored.front,
            pair_factory(),
            vectors.clone(),
        );
        steps_to_completion.push(collection_play::run(
            plan,
            &authored.front,
            pair,
            vectors,
            |sequence, bytes| {
                assert_eq!(sequence, 0);
                assert!(result
                    .replace(i64::from_le_bytes(bytes.try_into().unwrap()))
                    .is_none());
            },
        ));
        assert_eq!(result, Some(expected));
    }

    eprintln!(
        "sealed dot Plays: {} parent scheduler calls (concise), {} (explicit)",
        steps_to_completion[0], steps_to_completion[1],
    );

    let [short, long, unicode, ascii] = plans.as_slice() else {
        panic!("four sealed Plans");
    };
    assert_eq!(unicode.checked_plot_id, ascii.checked_plot_id);
    assert_eq!(unicode.expanded_plot_id, ascii.expanded_plot_id);
    assert_ne!(unicode.source_document_id, ascii.source_document_id);
    for variant in [long, unicode, ascii] {
        compare_plan(short, variant);
    }
}

fn compare_plan(short: &Plan, long: &Plan) {
    assert_ne!(short.source_document_id, long.source_document_id);
    compare_fragment(&short.fragments[0], &long.fragments[0]);
    let [PlannedActivationEntry::Fold(short)] = short.activations.as_slice() else {
        panic!("one concise Fold");
    };
    let [PlannedActivationEntry::Fold(long)] = long.activations.as_slice() else {
        panic!("one explicit Fold");
    };
    assert_eq!(short.limits, long.limits);
    assert_eq!(
        short.retained_accumulator_bytes,
        long.retained_accumulator_bytes
    );
    assert_eq!(short.retained_item_bytes, long.retained_item_bytes);
    assert_eq!(short.effect_multiplicity, long.effect_multiplicity);
    assert_eq!(short.initial_accumulator, long.initial_accumulator);
    compare_fragment(
        &short.selected_plan.fragments[0],
        &long.selected_plan.fragments[0],
    );
}

fn compare_fragment(left: &PlanFragment, right: &PlanFragment) {
    let envelopes = |fragment: &PlanFragment| {
        let mut cords = fragment
            .connections
            .iter()
            .map(|cord| {
                (
                    cord.value_kind.clone(),
                    cord.track,
                    cord.temporal.as_str(),
                    cord.item_capacity,
                    cord.byte_capacity,
                )
            })
            .collect::<Vec<_>>();
        cords.sort();
        let mut fronts = fragment
            .fore_ports
            .iter()
            .map(|port| {
                (
                    port.front_port_id.clone(),
                    port.value_contract.clone(),
                    port.track,
                    port.temporal.as_str(),
                    port.item_capacity,
                    port.byte_capacity,
                )
            })
            .collect::<Vec<_>>();
        fronts.sort();
        (cords, fronts)
    };
    assert_eq!(envelopes(left), envelopes(right));
    let placements = |fragment: &PlanFragment| {
        let mut placements = fragment.placements.clone();
        placements.sort_by(|a, b| a.kind_id.cmp(&b.kind_id));
        placements
    };
    let left = placements(left);
    let right = placements(right);
    assert_eq!(left.len(), right.len());
    for (left, right) in left.iter().zip(&right) {
        assert_eq!(left.kind_id, right.kind_id);
        assert_eq!(left.implementation_id, right.implementation_id);
        assert_eq!(left.semantic_contract, right.semantic_contract);
        assert_eq!(left.limits, right.limits);
        assert_eq!(left.configuration, right.configuration);
        assert_eq!(left.host_calls, right.host_calls);
    }
}
fn check_cancel_with_held_result(
    plan: Plan,
    front: &CheckedFront,
    pair: PreparedValuePairFactory,
    vectors: Vec<Vec<u8>>,
) {
    let mut kernel = collection_play::prepare(plan, front, pair);
    let output = &front.outputs()[0];
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(256),
    };
    kernel.start().unwrap();
    collection_play::admit_collections(&mut kernel, front, vectors);
    let held = (0..32768).find_map(|_| {
        kernel.step().unwrap();
        kernel.output_into(&output.port_id, &mut captured).unwrap()
    });
    assert_eq!(held, Some(0));
    kernel.cancel().unwrap();
    assert_eq!(kernel.step().unwrap(), KernelCompositeStatus::Cancelled);
    assert!(kernel.cancellation_failures().is_empty());
    assert!(matches!(
        kernel.complete_output(&output.port_id, 0),
        Err(KernelCompositeError::InvalidLifecycle)
    ));
    assert!(kernel.output_into(&output.port_id, &mut captured).is_err());
}

fn refuses_empty_collection(
    plan: Plan,
    front: &CheckedFront,
    pair: PreparedValuePairFactory,
    mut vectors: Vec<Vec<u8>>,
) {
    let mut kernel = collection_play::prepare(plan, front, pair);
    let output = &front.outputs()[0];
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(256),
    };
    vectors[0].clear();
    kernel.start().unwrap();
    collection_play::admit_collections(&mut kernel, front, vectors);
    let failure = (0..32768).find_map(|_| match kernel.step() {
        Ok(KernelCompositeStatus::Active) => {
            assert_eq!(
                kernel.output_into(&output.port_id, &mut captured).unwrap(),
                None
            );
            None
        }
        result => Some(result),
    });
    assert!(
        matches!(failure, Some(Err(KernelCompositeError::Execution { .. }))),
        "{failure:?}"
    );
}
