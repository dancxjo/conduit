//! Exercise both admitted shapes on a single prepared native worker.
use super::*;
use conduit_data::{
    tensor_content_digest, TensorAxis, TensorAxisRole, TensorBacking, TensorElement, TensorValue,
};
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence};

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

#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn native_sequence_reuses_worker_without_publishing_padding() {
    let source = include_str!("../fixtures/model-sequence.conduit");
    let (mut host, plan) = common::host_plan(source, |signature| {
        let model = fixture::imported(
            signature,
            include_bytes!("../fixtures/model-sequence.onnx"),
            "model/sequence-identity@1",
            "bounded-sequence",
            "tensor/i64@1",
            &[("input", "x", "y")],
        );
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
    for values in [&[i64::MAX][..], &[i64::MIN + 37, -1], &[0], &[1, 2, 3]] {
        let expected = bundle(values);
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: expected.clone().encode().unwrap(),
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
        if values.len() > 2 {
            let error = result.err().expect("unadmitted width");
            assert!(
                error.contains("code: InvalidInput") && error.contains("detail: 72"),
                "{error}"
            );
            assert_eq!(sink.calls, 0);
            continue;
        }
        let report = result.unwrap();
        assert_eq!((probe.phases, probe.calls, probe.bytes), (2, 0, 0));
        assert_eq!(sink.calls, 1);
        assert_eq!(
            NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap(),
            expected
        );
        assert!(matches!(
            report.observations.last().map(|event| &event.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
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
}
