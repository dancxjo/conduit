//! Installed proof receiver. Only the fixture connects the two processes.
//! Use the worker wire format and normal finite-only publication checks.
use super::LIMIT;
use crate::native_model_backing::protocol::reply;
use conduit_ai::*;
use conduit_data::*;
use std::{io::Write, os::unix::net::UnixStream};

#[path = "waveform_play_test.rs"]
mod waveform;

const BYTES: usize = LIMIT * 4;

fn port(
    name: &str,
    element: TensorElement,
    axes: Vec<(TensorAxisRole, ModelDimensionConstraint)>,
    bytes: u64,
) -> ModelPortConstraint {
    let constraint = ModelTensorConstraint::from_parts(
        vec![element],
        axes.into_iter()
            .map(|(role, d)| ModelAxisConstraint::new(d, role).unwrap())
            .collect(),
        bytes,
        ModelTensorNumericPolicy::FiniteOnly,
    )
    .unwrap();
    ModelPortConstraint::from_parts(
        name.into(),
        "data/tensor@1".into(),
        ModelPortPresence::Required,
        ModelValueConstraint::tensor(constraint).unwrap(),
    )
    .unwrap()
}

pub(super) fn signature() -> ModelSignature {
    use TensorAxisRole::{Batch, Channel, Feature, Time};
    let fixed = |n| ModelDimensionConstraint::fixed(n).unwrap();
    let bounded = |n| ModelDimensionConstraint::bounded(n, 1).unwrap();
    ModelSignature::from_parts(
        "proof/variable-result@1".into(),
        1,
        vec![ModelOperation::Infer],
        vec![
            port(
                "tokens",
                TensorElement::I64,
                vec![(Batch, fixed(1)), (Feature, bounded(1024))],
                8192,
            ),
            port("length", TensorElement::I64, vec![(Batch, fixed(1))], 8),
            port("scales", TensorElement::F32, vec![(Feature, fixed(3))], 12),
        ],
        vec![port(
            "waveform",
            TensorElement::F32,
            vec![
                (Batch, fixed(1)),
                (Feature, fixed(1)),
                (Channel, fixed(1)),
                (Time, bounded(LIMIT as u64)),
            ],
            BYTES as u64,
        )],
    )
    .unwrap()
}
pub(super) fn receive(
    mut pipe: UnixStream,
    signature: &ModelSignature,
    verify_mappings: impl Fn(),
    project: bool,
) {
    use TensorAxisRole::{Batch, Channel, Feature, Time};
    let io = PreparedModelTensorIo::prepare(signature).unwrap();
    let axes = [Batch, Feature, Channel, Time].map(|role| TensorAxis {
        role,
        identity: None,
        unit: None,
    });
    let mut writer = PreparedTensorGenerationOutput::prepare(
        "waveform",
        TensorElement::F32,
        &[1, 1, 1, LIMIT as u64],
        &axes,
    )
    .unwrap();
    let mut store = PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("proof/frozen-output").unwrap(),
        TensorElement::F32,
        4,
        BYTES,
        4 * BYTES,
    )
    .unwrap();
    let mut frame = reply::prepare(BYTES + 4).unwrap();
    let mut total = 0;
    let mut references = Vec::with_capacity(4);
    let mut request = super::named_request::frame();
    let mut projector = project.then(super::projection_test::Projector::prepare);
    // Optional independent local observation of these four synthetic clauses
    // only. Never route microphone input or write audio to a recording.
    let mut observer = project
        .then(|| std::env::var_os("CONDUIT_TEST_SYNTHETIC_OBSERVER"))
        .flatten()
        .map(|path| {
            let socket = UnixStream::connect(path).unwrap();
            socket
                .set_write_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            socket
        });
    let started = std::time::Instant::now();
    let mut pending: Option<usize> = None;
    let mut deliver = |(sequence, reference): (u32, &[u8]),
                       store: &PreparedTensorGenerationStore| {
        let bytes = store.load_encoded(reference).unwrap();
        if let Some(socket) = &mut observer {
            socket
                .write_all(&u32::try_from(bytes.len()).unwrap().to_le_bytes())
                .unwrap();
            socket.write_all(bytes).unwrap();
            eprintln!(
                "observer sequence={sequence} elapsed_us={}",
                started.elapsed().as_micros()
            );
        }
    };
    // The second sequence was never used during worker warmup.
    let unseen = &[1, 0, 35, 0, 120, 0, 62, 0, 88, 0, 24, 0, 17, 0, 10, 0, 2];
    for (sequence, ids) in (1u32..=4).zip([super::LONG, unseen, super::LONG, super::SHORT]) {
        if let Some(projector) = &mut projector {
            projector.request(sequence, &mut request);
        } else {
            super::named_request::encode(&mut request, sequence, ids);
        }
        let mut sent = 0;
        while !crate::native_model_backing::protocol::request::poll(&mut pipe, &request, &mut sent)
            .unwrap()
        {}

        // The worker can compute this request while the observer consumes
        // its predecessor. Only retained, published generations are visible.
        if let Some(index) = pending.take() {
            let (reference, _): &(Vec<u8>, _) = &references[index];
            deliver((sequence - 1, reference), &store);
        }
        let mut received = 0;
        while !reply::poll_bounded(
            &mut pipe,
            sequence.to_le_bytes(),
            &mut frame,
            &mut received,
            4,
        )
        .unwrap()
        {}
        verify_mappings();
        let payload = &frame[reply::BOUNDED_HEADER..received];
        let candidate = store.stage(payload).unwrap();
        let view = writer.write_extent(&candidate).unwrap();
        let tensor = view.values().next().unwrap();
        assert_eq!(tensor.dimensions(), &[1, 1, 1, payload.len() as u64 / 4]);
        assert_eq!(tensor.content_digest, tensor_content_digest(payload));
        let reference = io
            .publish_tensor_output(&view, "waveform", candidate)
            .unwrap()
            .to_vec();
        assert_eq!(store.load_encoded(&reference).unwrap(), payload);
        references.push((reference, tensor.content_digest));
        pending = Some(references.len() - 1);
        total += payload.len();
        pipe.write_all(b"C").unwrap();
    }
    let last = pending.unwrap();
    deliver((references.len() as u32, &references[last].0), &store);
    drop(observer);
    assert_eq!(store.retained_bytes(), total);
    assert_eq!(store.generation_count(), 4);
    // Earlier results must still resolve after the receive buffer is reused.
    let mut artifact = project
        .then(|| std::env::var_os("CONDUIT_TEST_RYAN_WAV"))
        .flatten()
        .map(|path| (path, waveform::Waveforms::default()));
    for (reference, digest) in references {
        let bytes = store.load_encoded(&reference).unwrap();
        assert_eq!(tensor_content_digest(bytes), digest);
        if let Some((_, frames)) = &mut artifact {
            frames.append(bytes);
        }
    }

    if let Some((path, frames)) = artifact {
        frames.play(std::path::Path::new(&path));
    }
}
