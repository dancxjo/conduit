//! Exercise data generations with real borrowed named-output validation.
//! Compare prepared descriptor bytes with an independent owned encoding.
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
    let template = bundle("output", TensorElement::F32, false, &[0; 4]);
    let mut writer = PreparedTensorGenerationOutput::prepare(
        "output",
        TensorElement::F32,
        &[SAMPLES as u64],
        template.get()[0].value.axes.as_slice(),
    )
    .unwrap();
    let mut receipts = Vec::new();
    for size in [BYTES, 20_992 * 4] {
        let mut bytes = vec![0; size];
        bytes
            .last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&0.25f32.to_le_bytes());
        let ((published, view), storage) = allocation_probe::observe(|| {
            let mut destination = core::ptr::null();
            let candidate = store
                .stage_with::<G>(size, |slot| {
                    destination = slot.as_ptr();
                    slot.last_chunk_mut::<4>()
                        .unwrap()
                        .copy_from_slice(&0.25f32.to_le_bytes());
                    Ok(slot.len())
                })
                .unwrap();
            assert_eq!(candidate.bytes().as_ptr(), destination);
            let view = writer.write(&candidate, &[(size / 4) as u64]).unwrap();
            (
                io.publish_tensor_output(&view, "output", candidate)
                    .unwrap(),
                view,
            )
        });
        assert_eq!((storage.allocations, storage.reallocations), (0, 0));
        assert_eq!(view.encoded(), descriptor(published));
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

#[test]
fn generation_descriptor_checks_the_complete_shape_and_recovers_after_refusal() {
    use NamedTensorOutputRefusal as E;
    let axes = vec![
        TensorAxis {
            role: TensorAxisRole::Feature,
            identity: None,
            unit: None
        };
        4
    ];
    let prepare = |shape: &[u64]| {
        PreparedTensorGenerationOutput::prepare("output", TensorElement::F32, shape, &axes)
    };
    assert!(matches!(prepare(&[1, 1, 1, 0]), Err(E::Template)));
    assert!(matches!(prepare(&[2, 1, 1, u64::MAX]), Err(E::Template)));
    let mut writer = prepare(&[1, 1, 1, 8]).unwrap();
    let mut store = residence();
    let candidate = store.stage(&[0; 16]).unwrap();
    for shape in [&[4][..], &[1, 1, 2, 2], &[1, 1, 1, 0], &[1, 1, 1, 9]] {
        assert!(matches!(
            writer.write(&candidate, shape),
            Err(E::MetadataMismatch)
        ));
    }
    assert!(matches!(
        writer.write(&candidate, &[1, 1, 1, 3]),
        Err(E::InvalidTensor)
    ));
    let mut other = PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("test/integer").unwrap(),
        TensorElement::I32,
        1,
        16,
        16,
    )
    .unwrap();
    let integer = other.stage(&[0; 16]).unwrap();
    assert!(matches!(
        writer.write(&integer, &[1, 1, 1, 4]),
        Err(E::MetadataMismatch)
    ));
    let view = writer.write(&candidate, &[1, 1, 1, 4]).unwrap();
    assert_eq!(view.values().next().unwrap().dimensions(), &[1, 1, 1, 4]);
    assert_eq!(store.generation_count(), 0);
}

#[cfg(unix)]
#[test]
fn fragmented_nonblocking_tensor_is_published_only_after_exact_receipt() {
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::net::UnixStream;
    #[derive(Debug, PartialEq)]
    enum Failure {
        Store(G),
        Transport(ErrorKind),
    }
    impl From<G> for Failure {
        fn from(value: G) -> Self {
            Self::Store(value)
        }
    }
    let (mut sender, mut receiver) = UnixStream::pair().unwrap();
    receiver.set_nonblocking(true).unwrap();
    let mut store = residence();
    let signature = bounded_signature(
        TensorElement::F32,
        false,
        Policy::FiniteOnly,
        SAMPLES as u64,
    );
    let io = PreparedModelTensorIo::prepare(&signature).unwrap();
    let template = bundle("output", TensorElement::F32, false, &[0; 4]);
    let mut writer = PreparedTensorGenerationOutput::prepare(
        "output",
        TensorElement::F32,
        &[SAMPLES as u64],
        template.get()[0].value.axes.as_slice(),
    )
    .unwrap();
    let bytes: Vec<_> = (0..SAMPLES)
        .flat_map(|n| (n as f32).to_le_bytes())
        .collect();
    let mut read = |slot: &mut [u8]| {
        receiver
            .read(slot)
            .map_err(|e| Failure::Transport(e.kind()))
    };
    let (reference, storage) = allocation_probe::observe(|| {
        let mut fill = store.begin_fill(BYTES).unwrap();
        for chunk in bytes.chunks(4093) {
            let before = fill.remaining();
            assert_eq!(
                fill.fill_next(1601, &mut read),
                Err(Failure::Transport(ErrorKind::WouldBlock))
            );
            assert_eq!(fill.remaining(), before);
            sender.write_all(chunk).unwrap();
            let mut left = chunk.len();
            while left > 0 {
                let count = fill.fill_next(1601, &mut read).unwrap();
                assert!(count <= 1601);
                left -= count;
            }
            assert_eq!(fill.remaining(), before - chunk.len());
        }
        sender.write_all(b"next").unwrap();
        assert_eq!(
            fill.fill_next(1, &mut read),
            Err(Failure::Store(G::ExtentMismatch))
        );
        let candidate = fill.finish().unwrap();
        assert_eq!(candidate.bytes(), bytes);
        let view = writer.write(&candidate, &[SAMPLES as u64]).unwrap();
        io.publish_tensor_output(&view, "output", candidate)
            .unwrap()
    });
    assert_eq!((storage.allocations, storage.reallocations), (0, 0));
    let reference = reference.to_vec();
    assert_eq!(store.load_encoded(&reference).unwrap(), bytes);
    let mut next = [0; 4];
    receiver.read_exact(&mut next).unwrap();
    assert_eq!(&next, b"next");
}

#[test]
fn interrupted_fills_never_seal_stale_bytes_or_consume_slots() {
    let mut store = residence();
    {
        let mut fill = store.begin_fill(8).unwrap();
        fill.fill_next::<G>(3, |slot| {
            slot.fill(1);
            Ok(3)
        })
        .unwrap();
    }
    let mut short = store.begin_fill(8).unwrap();
    short
        .fill_next::<G>(8, |slot| {
            slot.fill(2);
            Ok(7)
        })
        .unwrap();
    assert_eq!(short.finish().err(), Some(G::ExtentMismatch));
    assert_eq!((store.generation_count(), store.retained_bytes()), (0, 0));
    let mut fill = store.begin_fill(8).unwrap();
    assert_eq!(
        fill.fill_next::<G>(0, |_| unreachable!()),
        Err(G::ExtentMismatch)
    );
    fill.fill_next::<G>(8, |slot| {
        assert_eq!(slot, &[0; 8]);
        slot.fill(3);
        Ok(1)
    })
    .unwrap();
    for count in [0, 8] {
        assert_eq!(
            fill.fill_next::<G>(usize::MAX, |slot| {
                assert_eq!(slot, &[0; 7]);
                slot.fill(4);
                Ok(count)
            }),
            Err(G::ExtentMismatch)
        );
        assert_eq!(fill.remaining(), 7);
    }
    fill.fill_next::<G>(7, |slot| {
        assert_eq!(slot, &[0; 7]);
        slot.fill(5);
        Ok(7)
    })
    .unwrap();
    assert_eq!(fill.finish().unwrap().bytes(), &[3, 5, 5, 5, 5, 5, 5, 5]);
}

#[test]
fn receiving_model_checks_the_exact_generation_and_its_own_numeric_policy() {
    let mut store = residence();
    let producer = PreparedModelTensorIo::prepare(&bounded_signature(
        TensorElement::F32,
        false,
        Policy::Ieee,
        SAMPLES as u64,
    ))
    .unwrap();
    let consumer = PreparedModelTensorIo::prepare(&bounded_signature(
        TensorElement::F32,
        false,
        Policy::FiniteOnly,
        SAMPLES as u64,
    ))
    .unwrap();
    let reader = PreparedNamedTensorBundleView::prepare().unwrap();
    let mut data = vec![0; BYTES];
    for last in [0.25f32, f32::NAN] {
        data.last_chunk_mut::<4>()
            .unwrap()
            .copy_from_slice(&last.to_le_bytes());
        let candidate = store.stage(&data).unwrap();
        let encoded = descriptor(candidate.encoded_reference());
        let output = reader.read(&encoded).unwrap();
        let receipt = producer
            .publish_tensor_output(&output, "output", candidate)
            .unwrap()
            .to_vec();
        // The receiving Fore uses its own port name, preserving the reference.
        let mut input = NamedTensorBundle::decode(&encoded).unwrap().get()[0].clone();
        input.name = "input".into();
        let encoded = NamedTensorBundle::from_values(vec![input])
            .unwrap()
            .encode()
            .unwrap();
        let view = reader.read(&encoded).unwrap();
        let held = ModelTensorResource {
            port: "input",
            encoded_reference: &receipt,
            bytes: store.load_encoded(&receipt).unwrap(),
        };
        let check = |bindings: &[ModelTensorResource<'_>]| {
            consumer.validate_inputs_with_resources(&view, bindings)
        };
        let (result, storage) = allocation_probe::observe(|| check(&[held]));
        assert_eq!((storage.allocations, storage.reallocations), (0, 0));
        assert_eq!(
            result,
            if last.is_finite() {
                Ok(())
            } else {
                Err(R::NonFinite)
            }
        );
        assert_eq!(
            producer.validate_inputs_with_resources(&view, &[]),
            Err(R::ResourceBinding)
        );
        assert_eq!(
            producer.validate_inputs_with_resources(&view, &[held]),
            Ok(())
        );
        assert_eq!(check(&[held, held]), Err(R::ResourceBinding));
        assert_eq!(
            check(&[ModelTensorResource {
                port: "output",
                ..held
            }]),
            Err(R::ResourceBinding)
        );
        let mut stale = BoundedResourceRef::decode(&receipt).unwrap();
        stale.lifetime.version = ResourceVersionIdentity::from_digest([42; 32]);
        assert_eq!(
            check(&[ModelTensorResource {
                encoded_reference: &stale.encode().unwrap(),
                ..held
            }]),
            Err(R::ResourceBinding)
        );
        data[0] ^= 1;
        assert_eq!(
            check(&[ModelTensorResource {
                bytes: &data,
                ..held
            }]),
            Err(R::ResourceContentMismatch)
        );
        data[0] ^= 1;
    }
}
