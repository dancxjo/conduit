//! Explicit installed-runtime proof; normal CI compiles, supported xtask executes.
#![cfg(all(
    feature = "native-model-backing",
    target_os = "linux",
    target_arch = "x86_64",
    target_env = "gnu"
))]
#[path = "native_model_infer/allocation.rs"]
mod allocation;
#[path = "common_model_infer/mod.rs"]
mod common;
#[path = "native_model_infer/expand.rs"]
mod expand;
#[path = "native_model_infer/fixture.rs"]
mod fixture;
#[path = "native_model_infer/input_generation.rs"]
mod input_generation;
#[path = "native_model_infer/planning_offer.rs"]
mod planning_offer;
#[path = "native_model_infer/sequence.rs"]
mod sequence;
use conduit_ai::{
    imported_back_admission::ImportedBackAdmissionReceipt,
    imported_model_descriptor::ImportedModelInspection, ModelComputeRuntimeIdentity,
};
use conduit_core::{ConnectionTrack, ObservationKind, TerminalDisposition};
use conduit_data::NamedTensorBundle;
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_std_host::{
    hosted_native_model::{prepare_native_model, prepare_native_model_for_provider},
    ExternalForeInput,
};
use sha2::{Digest, Sha256};
#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn actual_native_identity_preserves_source_plan_play_bits_without_parent_growth() {
    let runtime = fixture::profile();
    let mut receipts = Vec::new();
    for bits in fixture::BIT_CONTROLS {
        let mut actual: Option<(ModelComputeRuntimeIdentity, ImportedBackAdmissionReceipt)> = None;
        let (mut host, plan) = common::host_plan(fixture::SOURCE, |signature| {
            let prepared = prepare_native_model(
                fixture::model(signature),
                fixture::worker(),
                runtime.clone(),
                fixture::grant(),
            )
            .unwrap();
            actual = Some((
                prepared.runtime_identity().clone(),
                prepared.imported_admission().unwrap().clone(),
            ));
            Box::new(prepared)
        });
        let (actual_runtime, admission) = actual.unwrap();
        assert_eq!(actual_runtime.provider_name, "CPUExecutionProvider");
        assert_eq!(actual_runtime.runtime_name, "onnxruntime");
        assert_eq!(actual_runtime.runtime_version, "1.23.2");
        assert_eq!(actual_runtime.precision_profile, "tensor/f32@1");
        let expected_runtime_digest: String = runtime
            .runtime_sha256
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            actual_runtime.runtime_build_identity,
            expected_runtime_digest
        );
        let placement = &plan.fragments[0].placements[0];
        admission
            .verify_selected(
                placement.implementation_id.as_str(),
                placement.artifact_id.as_str(),
                &actual_runtime,
                placement.execution_profile_id.as_str(),
            )
            .unwrap();
        let inspection = ImportedModelInspection::from_planned_gear(placement).unwrap();
        assert_eq!(
            inspection.back_profile_identity,
            "std/ort-cpu-inline-scalar-f32@1"
        );
        assert!(placement.authority.is_empty());
        assert_eq!(placement.host_calls.len(), 1);
        assert_eq!(
            placement.host_calls[0].contract_id.as_str(),
            conduit_std_host::hosted_model_infer::MODEL_INFER_OPERATION
        );
        assert_eq!(inspection.admission_identity, admission.identity());
        assert_eq!(inspection.checkpoint, *admission.checkpoint());
        assert_eq!(inspection.inputs[0].semantic_port, "scalar");
        assert_eq!(inspection.inputs[0].graph_name, "x");
        assert_eq!(inspection.outputs[0].graph_name, "y");
        let input = fixture::scalar(bits);
        let inputs = [ExternalForeInput {
            front_port_id: "inputs".into(),
            track: ConnectionTrack::Payload,
            bytes: input.clone().encode().unwrap(),
        }];
        let mut sink = allocation::Sink::new();
        let mut probe = allocation::Probe::default();
        let mut events = Vec::new();
        let report = host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut sink,
            &mut events,
            &mut probe,
        );
        allocation::stop();
        let report = report.unwrap();
        assert_eq!(probe.phases, 2);
        assert_eq!(probe.calls, 0);
        assert_eq!(probe.bytes, 0);
        assert_eq!(sink.calls, 1);
        assert!(matches!(
            report.observations.last().map(|v| &v.kind),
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
        let output = NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap();
        assert_eq!(output, input);
        let conduit_data::TensorBacking::Inline(actual_bytes) = &output.get()[0].value.backing
        else {
            panic!("admitted scalar output is inline");
        };
        let output_bits = u32::from_le_bytes(actual_bytes.as_slice().try_into().unwrap());
        assert_eq!(output_bits, bits);
        receipts.push(serde_json::json!({"input_bits":bits,"output_bits":output_bits,"source":plan.source_document_id.as_str(),"plan":plan.plan_id.as_str(),"play":kernel.active_play_id.as_str(),"graph":inspection.checkpoint.graph,"sidecar":inspection.checkpoint.sidecar,"admission":inspection.admission_identity,"back_profile":inspection.back_profile_identity,"materialized_input":"inline scalar F32","tensor_read_authority":false,"runtime":{"provider":actual_runtime.provider_name,"name":actual_runtime.runtime_name,"version":actual_runtime.runtime_version,"build":actual_runtime.runtime_build_identity,"precision":actual_runtime.precision_profile},"parent_play_allocations":probe.calls,"parent_play_requested_bytes":probe.bytes}));
    }
    println!(
        "{}",
        serde_json::json!({"proof":"native-model-source-plan-play","outputs":receipts,"runtime_sha256":runtime.runtime_sha256,"worker_sha256":Sha256::digest(std::fs::read(fixture::worker()).unwrap()).as_slice(),"not_established":["interruptible cancellation","cross-session warm reuse/retirement","stable publication"]})
    );
}

#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn native_admission_failures_propagate_before_host_capability_publication() {
    use conduit_std_host::hosted_native_model::NativeModelPrepareRefusal;
    use conduit_std_host::native_model_backing::NativeBackingRefusal;
    let runtime = fixture::profile();
    let _ = common::host_plan(fixture::SOURCE, |signature| {
        // A requested resource output must not silently fall back to inline.
        assert!(matches!(
            conduit_std_host::hosted_native_model::prepare_retained_native_model(
                fixture::model(signature.clone()),
                fixture::worker(),
                runtime.clone(),
                fixture::grant()
            ),
            Err(NativeModelPrepareRefusal::Native(
                NativeBackingRefusal::UnsupportedProfile
            ))
        ));
        let mut wrong = runtime.clone();
        wrong.runtime_sha256[0] ^= 1;
        assert!(matches!(
            prepare_native_model(
                fixture::model(signature.clone()),
                fixture::worker(),
                wrong,
                fixture::grant()
            ),
            Err(NativeModelPrepareRefusal::Native(
                NativeBackingRefusal::UnsupportedProfile
            ))
        ));
        let mut insufficient = fixture::grant();
        insufficient.maximum_private_bytes = 1;
        assert!(matches!(
            prepare_native_model(
                fixture::model(signature.clone()),
                fixture::worker(),
                runtime.clone(),
                insufficient
            ),
            Err(NativeModelPrepareRefusal::Native(
                NativeBackingRefusal::InsufficientBacking { .. }
            ))
        ));
        Box::new(
            prepare_native_model(
                fixture::model(signature),
                fixture::worker(),
                runtime.clone(),
                fixture::grant(),
            )
            .unwrap(),
        )
    });
}

/// This negative exercises the production prepared Host Call owner directly;
/// the 19 positive cases above separately execute the complete Source kernel.
#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn resource_reference_without_authority_leaves_native_call_capacity_untouched() {
    use conduit_std_host::hosted_model_work::{HostedModelWorkAdapter, ModelWorkTerminal};
    let mut runtime = fixture::profile();
    runtime.maximum_calls = 1;
    let mut actual = None;
    let (_planning_host, plan) = common::host_plan(fixture::SOURCE, |signature| {
        let prepared = prepare_native_model(
            fixture::model(signature),
            fixture::worker(),
            runtime.clone(),
            fixture::grant(),
        )
        .unwrap();
        let offer = planning_offer::PlanningOffer::from_prepared(&prepared);
        actual = Some(prepared);
        Box::new(offer)
    });
    let mut prepared = actual.unwrap();
    let placement = &plan.fragments[0].placements[0];
    assert!(placement.authority.is_empty());
    assert_eq!(placement.host_calls.len(), 1);
    assert_eq!(
        placement.host_calls[0].contract_id.as_str(),
        conduit_std_host::hosted_model_infer::MODEL_INFER_OPERATION
    );
    let inspection = ImportedModelInspection::from_planned_gear(placement).unwrap();
    assert_eq!(
        inspection.back_profile_identity,
        "std/ort-cpu-inline-scalar-f32@1"
    );
    let bits = 0x7fc1_2345;
    let reference = fixture::reference(bits).encode().unwrap();
    let inline = fixture::scalar(bits).encode().unwrap();
    let mut output = Vec::with_capacity(262144);
    let (refusal, reference_allocations, reference_bytes) =
        allocation::measure(|| prepared.execute(placement, &reference, &mut output));
    assert_eq!(refusal, ModelWorkTerminal::Refused);
    assert!(output.is_empty());
    assert_eq!((reference_allocations, reference_bytes), (0, 0));
    // Only one native invocation is available. Its success after the reference
    // refusal proves that the reference never reached native execution.
    let (success, inline_allocations, inline_bytes) = allocation::measure(|| {
        let mut terminal = prepared.execute(placement, &inline, &mut output);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while terminal == ModelWorkTerminal::Pending {
            assert!(
                std::time::Instant::now() < deadline,
                "native pending deadline"
            );
            std::thread::yield_now();
            terminal = prepared.poll(&mut output);
        }
        terminal
    });
    assert_eq!(success, ModelWorkTerminal::Produced);
    assert_eq!(
        NamedTensorBundle::decode(&output).unwrap(),
        fixture::scalar(bits)
    );
    assert_eq!((inline_allocations, inline_bytes), (0, 0));
    let (capacity, capacity_allocations, capacity_bytes) =
        allocation::measure(|| prepared.execute(placement, &inline, &mut output));
    assert_eq!(capacity, ModelWorkTerminal::Refused);
    assert!(output.is_empty());
    assert_eq!((capacity_allocations, capacity_bytes), (0, 0));
    println!(
        "{}",
        serde_json::json!({"proof":"native-reference-without-authority","proof_class":"direct production prepared Host Call boundary","plan":plan.plan_id.as_str(),"back_profile":inspection.back_profile_identity,"tensor_read_authority":false,"reference_refused_without_output":true,"single_native_call_remained_available":true,"capacity_then_refused_without_output":true,"parent_host_boundary_allocation_calls":0,"parent_host_boundary_requested_bytes":0})
    );
}

#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn native_pair_swaps_distinct_named_inputs_in_one_ordinary_play() {
    let mut runtime = None;
    let (mut host, plan) = common::host_plan(
        include_str!("fixtures/model-pair-f32.conduit"),
        |signature| {
            let model = || {
                fixture::imported(
                    signature.clone(),
                    include_bytes!("fixtures/model-pair-f32.onnx"),
                    "model/pair-swap@1",
                    "bounded-pair-swap",
                    "tensor/f32@1",
                    &[("left", "a", "c"), ("right", "b", "d")],
                )
            };
            // A missing executable distinguishes early refusal from worker launch.
            assert!(matches!(
                prepare_native_model_for_provider(
                    model(),
                    std::path::Path::new("/absent/worker"),
                    fixture::profile(),
                    fixture::grant(),
                    "CUDAExecutionProvider",
                ),
                Err(
                    conduit_std_host::hosted_native_model::NativeModelPrepareRefusal::Compute(
                        conduit_ai::ModelComputeRefusal::ProviderUnavailable
                    )
                )
            ));
            let prepared = prepare_native_model_for_provider(
                model(),
                fixture::worker(),
                fixture::profile(),
                fixture::grant(),
                "CPUExecutionProvider",
            )
            .unwrap();
            assert_eq!(
                prepared.runtime_identity().provider_name,
                "CPUExecutionProvider"
            );
            runtime = Some(prepared.runtime_identity().clone());
            Box::new(prepared)
        },
    );
    let placement = &plan.fragments[0].placements[0];
    let inspection = ImportedModelInspection::from_planned_gear(placement).unwrap();
    assert_eq!(
        inspection.back_profile_identity,
        "std/ort-cpu-inline-pair-f32@1"
    );
    assert_eq!(inspection.inputs.len(), 2);
    assert_eq!(inspection.outputs.len(), 2);
    for (index, (name, input, output)) in [("left", "a", "c"), ("right", "b", "d")]
        .into_iter()
        .enumerate()
    {
        assert_eq!(inspection.inputs[index].semantic_port, name);
        assert_eq!(inspection.outputs[index].semantic_port, name);
        assert_eq!(inspection.inputs[index].graph_name, input);
        assert_eq!(inspection.outputs[index].graph_name, output);
    }
    assert_eq!(placement.host_calls.len(), 1);
    let bundle = |left: f32, right: f32| {
        NamedTensorBundle::from_values(
            [("left", left), ("right", right)]
                .into_iter()
                .map(|(name, value)| {
                    let mut tensor = fixture::scalar(value.to_bits()).get()[0].clone();
                    tensor.name = name.into();
                    tensor
                })
                .collect(),
        )
        .unwrap()
    };
    verify_pair(
        &mut host,
        &plan,
        runtime.unwrap(),
        bundle(3.5, -17.25),
        bundle(-17.25, 3.5),
    );
}

#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn native_mixed_integer_and_float_keep_exact_bits_through_one_play() {
    use conduit_data::{tensor_content_digest, TensorBacking, TensorElement};
    use conduit_plot::rust_binding::BoundedBytes;
    let mut runtime = None;
    let (mut host, plan) =
        common::host_plan(include_str!("fixtures/model-mixed.conduit"), |signature| {
            let model = fixture::imported(
                signature,
                include_bytes!("fixtures/model-mixed.onnx"),
                "model/mixed-identity@1",
                "bounded-mixed-pair",
                "tensor/i64-f32@1",
                &[("left", "a", "c"), ("right", "b", "d")],
            );
            let prepared = prepare_native_model(
                model,
                fixture::worker(),
                fixture::profile(),
                fixture::grant(),
            )
            .unwrap();
            runtime = Some(prepared.runtime_identity().clone());
            Box::new(prepared)
        });
    let runtime = runtime.unwrap();
    assert_eq!(runtime.precision_profile, "tensor/i64-f32@1");
    assert_eq!(runtime.provider_name, "CPUExecutionProvider");
    let mut right = fixture::scalar(0x80000000).get()[0].clone();
    right.name = "right".into();
    let mut left = right.clone();
    left.name = "left".into();
    let integer = (i64::MIN + 37).to_le_bytes();
    left.value.element = TensorElement::I64;
    left.value.content_digest = tensor_content_digest(&integer);
    left.value.backing = TensorBacking::Inline(BoundedBytes::new(&integer).unwrap());
    let bundle = NamedTensorBundle::from_values(vec![left, right]).unwrap();
    verify_pair(&mut host, &plan, runtime, bundle.clone(), bundle);
}

#[test]
#[ignore = "explicit installed runtime required; cargo xtask check model-native-inference"]
fn native_single_input_reaches_both_distinct_outputs() {
    let mut runtime = None;
    let (mut host, plan) = common::host_plan(
        include_str!("fixtures/model-duplicate.conduit"),
        |signature| {
            let model = fixture::imported_ports(
                signature,
                include_bytes!("fixtures/model-duplicate.onnx"),
                "model/duplicate@1",
                "bounded-duplicate",
                "tensor/f32@1",
                &[("scalar", "a")],
                &[("left", "c"), ("right", "d")],
            );
            let prepared = prepare_native_model(
                model,
                fixture::worker(),
                fixture::profile(),
                fixture::grant(),
            )
            .unwrap();
            runtime = Some(prepared.runtime_identity().clone());
            Box::new(prepared)
        },
    );
    let input = fixture::scalar(0x80000000);
    let mut left = input.get()[0].clone();
    let mut right = left.clone();
    left.name = "left".into();
    right.name = "right".into();
    verify_pair(
        &mut host,
        &plan,
        runtime.unwrap(),
        input,
        NamedTensorBundle::from_values(vec![left, right]).unwrap(),
    );
}

fn verify_pair(
    host: &mut conduit_std_host::StdHost,
    plan: &conduit_core::Plan,
    runtime: ModelComputeRuntimeIdentity,
    input: NamedTensorBundle,
    expected: NamedTensorBundle,
) {
    let inspection =
        ImportedModelInspection::from_planned_gear(&plan.fragments[0].placements[0]).unwrap();
    let inputs = [ExternalForeInput {
        front_port_id: "inputs".into(),
        track: ConnectionTrack::Payload,
        bytes: input.encode().unwrap(),
    }];
    let mut sink = allocation::Sink::new();
    let mut probe = allocation::Probe::default();
    let mut events = Vec::new();
    let report = host.run_external_plot_to(
        plan.fragments[0].clone(),
        &inputs,
        &mut sink,
        &mut events,
        &mut probe,
    );
    allocation::stop();
    let report = report.unwrap();
    assert_eq!(probe.phases, 2);
    assert_eq!((probe.calls, probe.bytes), (0, 0));
    assert_eq!(sink.calls, 1);
    assert!(matches!(
        report.observations.last().map(|v| &v.kind),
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
    assert_eq!(
        NamedTensorBundle::decode(&sink.bytes[..sink.length]).unwrap(),
        expected
    );

    println!(
        "{}",
        serde_json::json!({
            "proof": "native-pair-source-plan-play",
            "source": plan.source_document_id.as_str(),
            "plan": plan.plan_id.as_str(),
            "play": kernel.active_play_id.as_str(),
            "admission": inspection.admission_identity,
            "graph": inspection.checkpoint.graph,
            "sidecar": inspection.checkpoint.sidecar,
            "back_profile": inspection.back_profile_identity,
            "provider": runtime.provider_name,
            "runtime_build": runtime.runtime_build_identity,
            "worker_sha256": Sha256::digest(std::fs::read(fixture::worker()).unwrap()).as_slice(),
            "input_sha256": Sha256::digest(&inputs[0].bytes).as_slice(),
            "output_sha256": Sha256::digest(&sink.bytes[..sink.length]).as_slice(),
            "parent_play_allocations": probe.calls,
            "parent_play_requested_bytes": probe.bytes,
            "terminal": "completed"
        })
    );
}
