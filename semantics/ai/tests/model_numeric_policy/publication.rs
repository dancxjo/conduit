//! Exercise data generations with real borrowed named-output validation.
//! Descriptor construction is a fixture operation, outside measured calls.
use super::*;
use conduit_data::DataGenerationRefusal as G;

const SAMPLES: usize = 29_696;
const BYTES: usize = SAMPLES * 4;

fn residence() -> PreparedTensorGenerationStore {
    PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("test/model-output").unwrap(),
        TensorElement::F32,
        2,
        BYTES,
        2 * BYTES,
    )
    .unwrap()
}

fn descriptor(encoded: &[u8]) -> Vec<u8> {
    let reference = BoundedResourceRef::decode(encoded).unwrap();
    let mut output = bundle("output", TensorElement::F32, false, &[0; 4]).get()[0].clone();
    output.value.dimensions =
        BoundedSequence::try_from_iter([reference.extent.items.unwrap()]).unwrap();
    output.value.content_digest = reference.identity.digest();
    output.value.backing = TensorBacking::Resource(reference);
    NamedTensorBundle::from_values(vec![output])
        .unwrap()
        .encode()
        .unwrap()
}

#[test]
fn changing_output_extents_keep_exact_versions_without_growing_payload_storage() {
    let mut store = residence();
    let signature = bounded_signature(
        TensorElement::F32,
        false,
        Policy::FiniteOnly,
        SAMPLES as u64,
    );
    let io = PreparedModelTensorIo::prepare(&signature).unwrap();
    let reader = PreparedNamedTensorBundleView::prepare().unwrap();
    let mut receipts = Vec::new();
    for size in [BYTES, 20_992 * 4] {
        let mut bytes = vec![0; size];
        bytes
            .last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&0.25f32.to_le_bytes());
        let (candidate, storage) = allocation_probe::observe(|| store.stage(&bytes).unwrap());
        assert_eq!((storage.allocations, storage.reallocations), (0, 0));
        let encoded = descriptor(candidate.encoded_reference());
        let view = reader.read(&encoded).unwrap();
        let (published, storage) = allocation_probe::observe(|| {
            io.publish_tensor_output(&view, "output", candidate)
                .unwrap()
        });
        assert_eq!((storage.allocations, storage.reallocations), (0, 0));
        receipts.push((published.to_vec(), bytes));
    }
    assert_eq!(store.generation_count(), 2);
    assert_eq!(store.retained_bytes(), BYTES + 20_992 * 4);
    assert!(matches!(
        store.stage(&[0; 4]),
        Err(G::GenerationCapacityExhausted)
    ));
    for (reference, bytes) in receipts {
        let (read, storage) = allocation_probe::observe(|| store.load_encoded(&reference).unwrap());
        assert_eq!((storage.allocations, storage.reallocations), (0, 0));
        assert_eq!(read, bytes);
    }
}

#[test]
fn refused_or_abandoned_candidates_never_become_readable_or_reuse_a_version() {
    let mut store = residence();
    let signature = bounded_signature(
        TensorElement::F32,
        false,
        Policy::FiniteOnly,
        SAMPLES as u64,
    );
    let io = PreparedModelTensorIo::prepare(&signature).unwrap();
    let reader = PreparedNamedTensorBundleView::prepare().unwrap();
    let mut bytes = vec![0; BYTES];
    for last in [f32::NAN, f32::INFINITY] {
        bytes
            .last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&last.to_le_bytes());
        let candidate = store.stage(&bytes).unwrap();
        let id = candidate.encoded_reference().to_vec();
        let encoded = descriptor(&id);
        let view = reader.read(&encoded).unwrap();
        assert_eq!(
            io.publish_tensor_output(&view, "output", candidate),
            Err(R::NonFinite)
        );
        assert_eq!(store.load_encoded(&id), Err(G::GenerationNotRetained));
    }
    bytes.fill(0);
    let abandoned = store.stage(&bytes).unwrap().encoded_reference().to_vec();
    let stale = descriptor(&abandoned);
    let view = reader.read(&stale).unwrap();
    assert_eq!(
        io.publish_tensor_output(&view, "output", store.stage(&bytes).unwrap()),
        Err(R::ResourceBinding)
    );
    let candidate = store.stage(&bytes).unwrap();
    let encoded = descriptor(candidate.encoded_reference());
    let view = reader.read(&encoded).unwrap();
    assert_eq!(
        io.publish_tensor_output(&view, "wrong", candidate),
        Err(R::ResourceBinding)
    );
    assert_eq!((store.generation_count(), store.retained_bytes()), (0, 0));
    let candidate = store.stage(&bytes).unwrap();
    let encoded = descriptor(candidate.encoded_reference());
    let view = reader.read(&encoded).unwrap();
    let current = io
        .publish_tensor_output(&view, "output", candidate)
        .unwrap()
        .to_vec();
    assert_ne!(current, abandoned);
    assert_eq!(
        store.load_encoded(&abandoned),
        Err(G::GenerationNotRetained)
    );
    assert_eq!(store.load_encoded(&current).unwrap(), bytes);
}
