//! Exercise both admitted shapes on a single prepared native worker.
use super::*;
use conduit_ai::PreparedModelTensorIo;
use conduit_data::{
    tensor_content_digest, TensorAxis, TensorAxisRole, TensorBacking, TensorElement, TensorValue,
};
use conduit_data::{
    DataGenerationNamespace, PreparedNamedTensorBundleView, PreparedTensorGenerationOutput,
    PreparedTensorGenerationStore, TensorBackingView,
};
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence};
use conduit_std_host::{ExternalForeDelivery, ExternalForeOutputAdapter};

fn bundle(values: &[i64]) -> NamedTensorBundle {
    let bytes = values
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>();
    common::bundle(TensorValue {
        element: TensorElement::I64,
        dimensions: BoundedSequence::try_from_iter([values.len() as u64]).unwrap(),
        axes: BoundedSequence::try_from_iter([TensorAxis {
            role: TensorAxisRole::Feature,
            identity: None,
            unit: None,
        }])
        .unwrap(),
        content_digest: tensor_content_digest(&bytes),
        backing: TensorBacking::Inline(BoundedBytes::new(&bytes).unwrap()),
    })
}

/// The receiving owner chooses retention. Keep the existing inline proof
/// alongside it so the two representations can be compared independently.
struct RetainingSink<'a> {
    inline: allocation::Sink,
    io: &'a PreparedModelTensorIo,
    reader: &'a PreparedNamedTensorBundleView,
    writer: &'a mut PreparedTensorGenerationOutput,
    store: &'a mut PreparedTensorGenerationStore,
    reference: Vec<u8>,
    descriptor: Vec<u8>,
}

impl ExternalForeOutputAdapter for RetainingSink<'_> {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if value.track == ConnectionTrack::Payload {
            assert_eq!(value.front_port_id.as_str(), "outputs");
            assert!(self.reference.is_empty());
            let source = self.reader.read(&value.bytes).unwrap();
            let descriptor = self
                .io
                .retain_inline_output(&source, self.store, self.writer)
                .unwrap();
            let TensorBackingView::Resource { encoded, .. } =
                descriptor.values().next().unwrap().backing
            else {
                panic!("expected retained output")
            };
            assert!(encoded.len() <= self.reference.capacity());
            self.reference.extend_from_slice(encoded);
            assert!(descriptor.encoded().len() <= self.descriptor.capacity());
            self.descriptor.extend_from_slice(descriptor.encoded());
        }
        self.inline.deliver(value)
    }
}

#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn native_sequence_reuses_worker_without_publishing_padding() {
    let source = include_str!("../fixtures/model-sequence.conduit");
    let mut io = None;
    let (mut host, plan) = common::host_plan(source, |signature| {
        io = Some(PreparedModelTensorIo::prepare(&signature).unwrap());
        let model = sequence_model(signature);
        let prepared = prepare_native_model(
            model,
            fixture::worker(),
            fixture::profile(),
            fixture::grant(),
        )
        .unwrap();
        assert_eq!(
            prepared.runtime_identity().provider_name,
            "CPUExecutionProvider"
        );
        Box::new(prepared)
    });
    let inspection =
        ImportedModelInspection::from_planned_gear(&plan.fragments[0].placements[0]).unwrap();
    assert_eq!(
        inspection.back_profile_identity,
        "std/ort-cpu-bounded-i64@1"
    );
    let io = io.unwrap();
    let reader = PreparedNamedTensorBundleView::prepare().unwrap();
    let mut writer = PreparedTensorGenerationOutput::prepare(
        "input",
        TensorElement::I64,
        &[2],
        bundle(&[0]).get()[0].value.axes.as_slice(),
    )
    .unwrap();
    let mut store = PreparedTensorGenerationStore::new(
        DataGenerationNamespace::new("test/native-sequence").unwrap(),
        TensorElement::I64,
        3,
        16,
        32,
    )
    .unwrap();
    let mut receipts = Vec::new();
    for values in [&[i64::MAX][..], &[i64::MIN + 37, -1], &[0], &[1, 2, 3]] {
        let expected = bundle(values);
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: expected.clone().encode().unwrap(),
        }];
        let mut sink = RetainingSink {
            inline: allocation::Sink::new(),
            io: &io,
            reader: &reader,
            writer: &mut writer,
            store: &mut store,
            descriptor: Vec::with_capacity(4096),
            reference: Vec::with_capacity(conduit_core::MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES),
        };
        let mut probe = allocation::Probe::default();
        let result = host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut sink,
            &mut Vec::new(),
            &mut probe,
        );
        allocation::stop();
        if values.len() > 2 {
            let error = result.expect_err("unadmitted width");
            assert!(
                error.contains("code: InvalidInput") && error.contains("detail: 72"),
                "{error}"
            );
            assert_eq!(sink.inline.calls, 0);
            assert!(sink.reference.is_empty());
            continue;
        }
        let report = result.unwrap();
        assert_eq!((probe.phases, probe.calls, probe.bytes), (2, 0, 0));
        assert_eq!(sink.inline.calls, 1);
        assert_eq!(
            NamedTensorBundle::decode(&sink.inline.bytes[..sink.inline.length]).unwrap(),
            expected
        );
        assert!(matches!(
            report.observations.last().map(|event| &event.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        let bytes = values
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>();
        receipts.push((sink.reference, bytes, sink.descriptor));
        let kernel = report.kernel.unwrap();
        assert_eq!(kernel.active_play.plan_id, plan.plan_id);
        assert_eq!(
            kernel.value_allocation_capacity_before,
            kernel.value_allocation_capacity_after
        );
        println!(
            "native-sequence source={} plan={} play={} width={} parent_allocations={}",
            plan.source_document_id.as_str(),
            plan.plan_id.as_str(),
            kernel.active_play_id.as_str(),
            values.len(),
            probe.calls
        );
    }
    assert_eq!((store.generation_count(), store.retained_bytes()), (3, 32));
    for (reference, bytes, _) in &receipts {
        assert_eq!(store.load_encoded(reference).unwrap(), bytes);
    }
    // Keep an older, wider generation across a subsequent narrow result and
    // teardown of the producing Host. Pass the exact descriptor without re-encoding.
    drop(host);
    let (reference, _, descriptor) = receipts.swap_remove(1);
    let (mut receiver, next_plan) = common::host_plan(source, |signature| {
        let prepared = prepare_native_model(
            sequence_model(signature),
            fixture::worker(),
            fixture::profile(),
            fixture::grant(),
        )
        .unwrap();
        Box::new(
            prepared
                .with_input_generation("input", std::sync::Arc::new(store), &reference)
                .unwrap(),
        )
    });
    let inputs = [ExternalForeInput {
        front_port_id: "inputs".into(),
        track: ConnectionTrack::Payload,
        bytes: descriptor,
    }];
    let mut sink = allocation::Sink::new();
    let mut probe = allocation::Probe::default();
    let result = receiver.run_external_plot_to(
        next_plan.fragments[0].clone(),
        &inputs,
        &mut sink,
        &mut Vec::new(),
        &mut probe,
    );
    allocation::stop();
    let report = result.unwrap();
    assert!(matches!(
        report.observations.last().map(|e| &e.kind),
        Some(ObservationKind::PlanTerminal {
            disposition: TerminalDisposition::Completed
        })
    ));
    assert_eq!((probe.phases, probe.calls, probe.bytes), (2, 0, 0));
    assert_eq!(sink.calls, 1);
    assert_eq!(
        NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap(),
        bundle(&[i64::MIN + 37, -1])
    );
}

fn sequence_model(
    signature: conduit_ai::ModelSignature,
) -> conduit_ai::imported_onnx::ImportedOnnxResource {
    fixture::imported(
        signature,
        include_bytes!("../fixtures/model-sequence.onnx"),
        "model/sequence-identity@1",
        "bounded-sequence",
        "tensor/i64@1",
        &[("input", "x", "y")],
    )
}

#[test]
#[ignore = "explicit installed CPU ONNX Runtime required"]
fn retained_sequence_uses_one_residence_across_active_widths() {
    use conduit_std_host::hosted_native_model::prepare_retained_native_model;
    let mut reader = None;
    let (mut host, plan) = common::host_plan(
        include_str!("../fixtures/model-sequence.conduit"),
        |signature| {
            let mut profile = fixture::profile();
            profile.maximum_calls = 3;
            let prepared = prepare_retained_native_model(
                sequence_model(signature),
                fixture::worker(),
                profile,
                fixture::grant(),
            )
            .unwrap();
            assert!(prepared.output_reader("other").is_none());
            reader = prepared.output_reader("input");
            Box::new(prepared)
        },
    );
    let inspection =
        ImportedModelInspection::from_planned_gear(&plan.fragments[0].placements[0]).unwrap();
    assert_eq!(
        inspection.back_profile_identity,
        "std/ort-cpu-retained-i64@1"
    );
    assert_eq!(
        inspection.adapter_artifact_identity,
        "adapter/std-ort-1.23.2-cpu-retained-i64@1"
    );
    let reader = reader.unwrap();
    let mut retained = Vec::new();
    for values in [&[i64::MIN, i64::MAX][..], &[-1], &[i64::MIN, i64::MAX]] {
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: bundle(values).encode().unwrap(),
        }];
        let mut sink = allocation::Sink::new();
        let mut probe = allocation::Probe::default();
        let result = host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut sink,
            &mut Vec::new(),
            &mut probe,
        );
        allocation::stop();
        let report = result.unwrap();
        assert!(matches!(
            report.observations.last().map(|entry| &entry.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        assert_eq!((probe.phases, probe.calls, probe.bytes), (2, 0, 0));
        assert_eq!(sink.calls, 1);
        let result = NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap();
        let tensor = &result.get()[0].value;
        let TensorBacking::Resource(reference) = &tensor.backing else {
            panic!("expected retained tensor")
        };
        let bytes = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>();
        assert_eq!(tensor.dimensions.as_slice(), &[values.len() as u64]);
        assert_eq!(tensor.content_digest, tensor_content_digest(&bytes));
        assert_eq!(reference.extent.items, Some(values.len() as u64));
        assert_eq!(reference.extent.bytes, bytes.len() as u64);
        retained.push((reference.encode().unwrap(), bytes));
        for (reference, expected) in &retained {
            assert_eq!(reader.read(&host, reference).unwrap(), expected);
        }
    }
    assert_ne!(retained[0].0, retained[2].0);
}
