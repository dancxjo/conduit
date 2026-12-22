use super::*;
use ModelOutputRetentionRefusal as Refusal;

fn writer(port: &str, identity: Option<&str>) -> PreparedTensorGenerationOutput {
    PreparedTensorGenerationOutput::prepare(
        port,
        TensorElement::F32,
        &[4],
        &[TensorAxis {
            role: TensorAxisRole::Feature,
            identity: identity.map(Into::into),
            unit: None,
        }],
    )
    .unwrap()
}

#[test]
fn retention_preserves_metadata_checks_actual_values_and_refuses_pressure() {
    let io =
        PreparedModelTensorIo::prepare(&signature(TensorElement::F32, false, Policy::FiniteOnly))
            .unwrap();
    let reader = PreparedNamedTensorBundleView::prepare().unwrap();
    let mut store = PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("test/owner").unwrap(),
        TensorElement::F32,
        1,
        16,
        16,
    )
    .unwrap();
    let bytes = (-0.0f32).to_le_bytes();
    let encoded = bundle("output", TensorElement::F32, false, &bytes)
        .encode()
        .unwrap();
    let source = reader.read(&encoded).unwrap();
    for mut wrong in [writer("other", None), writer("output", Some("other-axis"))] {
        assert_eq!(
            io.retain_inline_output(&source, &mut store, &mut wrong)
                .err(),
            Some(Refusal::MetadataMismatch)
        );
    }
    let mut output = writer("output", None);
    let invalid = bundle("output", TensorElement::F32, false, &f32::NAN.to_le_bytes())
        .encode()
        .unwrap();
    assert_eq!(
        io.retain_inline_output(&reader.read(&invalid).unwrap(), &mut store, &mut output)
            .err(),
        Some(Refusal::Model(R::NonFinite))
    );
    assert_eq!((store.generation_count(), store.retained_bytes()), (0, 0));
    let (view, counts) = allocation_probe::observe(|| {
        io.retain_inline_output(&source, &mut store, &mut output)
            .unwrap()
    });
    assert_eq!((counts.allocations, counts.reallocations), (0, 0));
    let TensorBackingView::Resource { encoded, .. } = view.values().next().unwrap().backing else {
        panic!("missing retained output")
    };
    let reference = encoded.to_vec();
    assert_eq!(
        io.retain_inline_output(&source, &mut store, &mut output)
            .err(),
        Some(Refusal::Storage(
            DataGenerationRefusal::GenerationCapacityExhausted
        ))
    );
    assert_eq!(store.load_encoded(&reference).unwrap(), bytes);
}
