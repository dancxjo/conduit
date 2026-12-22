//! Model output may report its last dimension only after the producer finishes.
use super::*;
use conduit_data::DataGenerationRefusal as G;

const LIMIT: usize = 661_500;
const BYTES: usize = LIMIT * 4;

fn store() -> PreparedTensorGenerationStore {
    PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("test/variable-output").unwrap(),
        TensorElement::F32,
        2,
        BYTES,
        BYTES + 29_696 * 4,
    )
    .unwrap()
}

#[test]
fn terminal_extent_must_cover_exactly_the_received_whole_elements() {
    let mut store = store();
    for (written, items) in [(0, 0), (3, 1), (4, 0), (4, 2), (8, 1), (4, u64::MAX)] {
        let mut fill = store.begin_bounded_fill(8).unwrap();
        if written > 0 {
            fill.fill_next::<G>(8, |slot| {
                slot.fill(1);
                Ok(written)
            })
            .unwrap();
        }
        assert_eq!(fill.finish(items).err(), Some(G::ExtentMismatch));
    }
    let mut exact = store.begin_fill(8).unwrap();
    exact.fill_next::<G>(8, |_| Ok(4)).unwrap();
    assert_eq!(exact.finish().err(), Some(G::ExtentMismatch));
    assert_eq!((store.generation_count(), store.retained_bytes()), (0, 0));
    assert_eq!(
        store.begin_bounded_fill(BYTES + 4).err(),
        Some(G::ValueTooLarge)
    );
    let mut full = store.begin_bounded_fill(BYTES).unwrap();
    full.fill_next::<G>(BYTES, |slot| Ok(slot.len())).unwrap();
    full.finish(LIMIT as u64).unwrap().publish();
    assert_eq!(
        store.begin_bounded_fill(BYTES).err(),
        Some(G::ByteCapacityExhausted)
    );
}

#[test]
fn dynamic_rank_four_output_excludes_unused_bytes_and_retains_numeric_policy() {
    use TensorAxisRole::{Batch, Channel, Feature, Time};
    let mut store = store();
    let roles = [Batch, Feature, Channel, Time];
    let axes = roles.clone().map(|role| TensorAxis {
        role,
        identity: None,
        unit: None,
    });
    let constraint = ModelTensorConstraint::from_parts(
        vec![TensorElement::F32],
        roles
            .into_iter()
            .enumerate()
            .map(|(index, role)| {
                let dimension = if index == 3 {
                    ModelDimensionConstraint::bounded(LIMIT as u64, 1)
                } else {
                    ModelDimensionConstraint::fixed(1)
                };
                ModelAxisConstraint::new(dimension.unwrap(), role).unwrap()
            })
            .collect(),
        BYTES as u64,
        Policy::FiniteOnly,
    )
    .unwrap();
    let port = |name: &str| {
        ModelPortConstraint::from_parts(
            name.into(),
            "data/tensor@1".into(),
            ModelPortPresence::Required,
            ModelValueConstraint::tensor(constraint.clone()).unwrap(),
        )
        .unwrap()
    };
    let signature = ModelSignature::from_parts(
        "test/variable-output@1".into(),
        1,
        vec![ModelOperation::Infer],
        vec![port("input")],
        vec![port("output")],
    )
    .unwrap();
    let io = PreparedModelTensorIo::prepare(&signature).unwrap();
    let mut writer = PreparedTensorGenerationOutput::prepare(
        "output",
        TensorElement::F32,
        &[1, 1, 1, LIMIT as u64],
        &axes,
    )
    .unwrap();
    for (items, last) in [(29_696, 0.5f32), (20_992, f32::NAN), (20_992, -0.5)] {
        let mut bytes = vec![0; items * 4];
        bytes
            .last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&last.to_le_bytes());
        let (result, storage) = allocation_probe::observe(|| {
            let mut fill = store.begin_bounded_fill(BYTES).unwrap();
            for chunk in bytes.chunks(4093) {
                fill.fill_next::<G>(4096, |slot| {
                    slot.fill(0xff);
                    slot[..chunk.len()].copy_from_slice(chunk);
                    Ok(chunk.len())
                })
                .unwrap();
            }
            assert_eq!(fill.remaining(), BYTES - bytes.len());
            let candidate = fill.finish(items as u64).unwrap();
            assert_eq!(candidate.bytes(), bytes);
            assert!(writer
                .write(&candidate, &[1, 1, 1, items as u64 + 1])
                .is_err());
            let view = writer.write_extent(&candidate).unwrap();
            assert_eq!(
                view.values().next().unwrap().dimensions(),
                &[1, 1, 1, items as u64]
            );
            io.publish_tensor_output(&view, "output", candidate)
        });
        assert_eq!((storage.allocations, storage.reallocations), (0, 0));
        if last.is_finite() {
            let reference = result.unwrap().to_vec();
            assert_eq!(store.load_encoded(&reference).unwrap(), bytes);
            let decoded = BoundedResourceRef::decode(&reference).unwrap();
            assert_eq!(decoded.extent.items, Some(items as u64));
            assert_eq!(decoded.identity.digest(), tensor_content_digest(&bytes));
        } else {
            assert_eq!(result, Err(R::NonFinite));
        }
    }
    assert_eq!(
        (store.generation_count(), store.retained_bytes()),
        (2, (29_696 + 20_992) * 4)
    );
}

#[test]
fn sealed_extent_must_cover_whole_rows_within_the_prepared_tail() {
    let axes = [TensorAxisRole::Batch, TensorAxisRole::Feature].map(|role| TensorAxis {
        role,
        identity: None,
        unit: None,
    });
    let mut writer =
        PreparedTensorGenerationOutput::prepare("output", TensorElement::F32, &[2, 3], &axes)
            .unwrap();
    let mut store = store();
    for items in [3, 8, 6, 2] {
        let bytes = [0u8; 32];
        let candidate = store.stage(&bytes[..items * 4]).unwrap();
        let result = writer.write_extent(&candidate);
        if items == 3 || items == 8 {
            assert!(matches!(
                result,
                Err(NamedTensorOutputRefusal::MetadataMismatch)
            ));
        } else {
            assert_eq!(
                result.unwrap().values().next().unwrap().dimensions(),
                &[2, items as u64 / 2]
            );
        }
    }
    assert_eq!(store.generation_count(), 0);
}
