//! Test-only checkpoint contract, independent of the production offer list.
use super::{result_custody_test, NativeCpuProfile, GRAPH, SIZE};
use conduit_ai::{imported_back_admission::*, imported_onnx::*, onnx_metadata::OnnxOperator, *};
use conduit_core::*;
use std::sync::Arc;

const OPERATORS:&str="Add And Cast Ceil Clip Concat ConstantOfShape Conv ConvTranspose CumSum Div Equal Erf Exp Expand Gather GatherElements GatherND GreaterOrEqual LeakyRelu Less LessOrEqual MatMul Mul Neg NonZero Not Pad Pow RandomNormalLike Range ReduceMax ReduceMean ReduceSum Relu Reshape ScatterND Shape Sigmoid Slice Softmax Softplus Split Sqrt Squeeze Sub Tanh Transpose Unsqueeze Where";

pub(super) fn admit(graph: Vec<u8>, cpu: &NativeCpuProfile) -> ImportedOnnxResource {
    let signature = result_custody_test::signature();
    let signature_identity = signature.semantic_digest().unwrap();
    let binding = |semantic: &str, graph: &str| ImportedPortBinding {
        semantic_port: semantic.into(),
        graph_name: graph.into(),
    };
    let sidecar = OnnxSidecar {
        graph_sha256: GRAPH,
        graph_name: "torch_jit".into(),
        signature_identity,
        inputs: vec![
            binding("tokens", "input"),
            binding("length", "input_lengths"),
            binding("scales", "scales"),
        ],
        outputs: vec![binding("waveform", "output")],
    };
    let bytes: Arc<[u8]> = graph.into();
    let content = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest(model_content_digest(&bytes)),
        content_profile: ONNX_FORMAT_PROFILE.into(),
        access_class: "proof/immutable-checkpoint".into(),
        extent: ResourceExtent {
            bytes: SIZE as u64,
            items: None,
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest(GRAPH),
            expires_at: None,
        },
    };
    let read = ResourceReferenceBinding {
        identity: content.identity,
        version: content.lifetime.version,
        content_profile: content.content_profile.clone(),
        access_class: content.access_class.clone(),
        handle: "proof/installed-checkpoint".into(),
        authority_contract: MODEL_READ_AUTHORITY.into(),
        authority_grant: "proof/installed-checkpoint-read".into(),
        maximum_bytes: SIZE as u64,
        maximum_items: None,
        availability: ResourceReferenceAvailability::Available,
    };
    let artifact = ModelArtifact {
        architecture_profile: "proof/variable-result@1".into(),
        format_profile: ONNX_FORMAT_PROFILE.into(),
        precision_profile: "tensor/i64-f32@1".into(),
        state_schema_version: 1,
        signature_identity,
        content,
    };
    let resource = AdmittedModelResource::adopt(artifact, signature, bytes, &read).unwrap();
    let model =
        ImportedOnnxResource::bind_with_inspection_budget(resource, &sidecar, SIZE).unwrap();
    check_native_ports(&model);
    let runtime = ModelComputeRuntimeIdentity {
        provider_name: "CPUExecutionProvider".into(),
        runtime_name: "onnxruntime".into(),
        runtime_version: "1.23.2".into(),
        runtime_build_identity: cpu
            .runtime_sha256
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        adapter_artifact_identity: "proof/frozen-result-adapter@1".into(),
        device_evidence: "linux-x86_64-glibc/cpu/sequential".into(),
        precision_profile: "tensor/i64-f32@1".into(),
    };
    let profile = ExactImportedBackProfile {
        profile_identity: "proof/variable-f32@1".into(),
        implementation_identity: "proof/isolated-cpu@1".into(),
        adapter_artifact_identity: runtime.adapter_artifact_identity.clone(),
        runtime: runtime.clone(),
        execution_profile: "proof/frozen-cpu@1".into(),
        // Pin semantic identity separately from the graph digest. An edited
        // signature or sidecar must not certify its own replacement.
        checkpoint: ImportedCheckpointIdentity {
            descriptor: [
                114, 173, 14, 232, 46, 86, 223, 117, 83, 99, 26, 32, 240, 141, 243, 251, 18, 109,
                253, 254, 50, 112, 186, 56, 224, 25, 106, 112, 197, 166, 10, 177,
            ],
            graph: GRAPH,
            signature: [
                209, 195, 108, 132, 96, 237, 221, 114, 173, 11, 67, 30, 64, 136, 174, 15, 172, 129,
                223, 2, 88, 78, 24, 186, 127, 83, 2, 7, 179, 35, 137, 45,
            ],
            sidecar: [
                110, 69, 173, 205, 20, 19, 139, 150, 150, 194, 215, 131, 100, 200, 107, 240, 108,
                147, 158, 84, 185, 126, 225, 2, 171, 208, 57, 27, 255, 190, 184, 25,
            ],
        },
        minimum_ir: 8,
        maximum_ir: 8,
        opsets: vec![ImportedOpsetRange {
            domain: String::new(),
            minimum: 15,
            maximum: 15,
        }],
        operators: OPERATORS
            .split_ascii_whitespace()
            .map(|name| OnnxOperator {
                domain: String::new(),
                name: name.into(),
            })
            .collect(),
    };
    let check = |p: &ExactImportedBackProfile| {
        admit_imported_back(
            &model,
            p,
            "proof/isolated-cpu@1",
            "proof/frozen-result-adapter@1",
            &runtime,
            "proof/frozen-cpu@1",
        )
    };
    let mut changed = profile.clone();
    changed.checkpoint.signature[0] ^= 1;
    assert!(matches!(
        check(&changed),
        Err(ImportedBackRefusal::Signature)
    ));
    changed.checkpoint.signature = profile.checkpoint.signature;
    changed.checkpoint.sidecar[0] ^= 1;
    assert!(matches!(check(&changed), Err(ImportedBackRefusal::Sidecar)));
    let mut incomplete = profile.clone();
    incomplete
        .operators
        .retain(|op| op.name != "RandomNormalLike");
    assert!(
        matches!(check(&incomplete),Err(ImportedBackRefusal::UnsupportedOperator(op)) if op.name=="RandomNormalLike")
    );
    let receipt = check(&profile).unwrap();
    assert_eq!(receipt.checkpoint().graph, GRAPH);
    model
}

// The checkpoint remains outside the installed offer set. Exercise the same
// semantic admission checks before opening its isolated test session.
fn check_native_ports(model: &ImportedOnnxResource) {
    use crate::hosted_native_model::port::{Extent::*, Port};
    use conduit_data::{TensorAxisRole::*, TensorElement::*};
    let signature = model.resource().signature();
    let inputs = [
        Port {
            name: "tokens",
            graph: c"input",
            element: I64,
            axes: &[(Batch, Fixed(1)), (Feature, Bounded(1, 1024))],
            finite: true,
        },
        Port {
            name: "length",
            graph: c"input_lengths",
            element: I64,
            axes: &[(Batch, Fixed(1))],
            finite: true,
        },
        Port {
            name: "scales",
            graph: c"scales",
            element: F32,
            axes: &[(Feature, Fixed(3))],
            finite: true,
        },
    ];
    assert_eq!(signature.inputs.get().len(), inputs.len());
    assert_eq!(model.sidecar().inputs.len(), inputs.len());
    for (i, expected) in inputs.iter().enumerate() {
        expected
            .check(&signature.inputs.get()[i], &model.sidecar().inputs[i])
            .unwrap();
    }
    let mut output = Port {
        name: "waveform",
        graph: c"output",
        element: F32,
        axes: &[
            (Batch, Fixed(1)),
            (Feature, Fixed(1)),
            (Channel, Fixed(1)),
            (Time, Bounded(1, super::LIMIT as u64)),
        ],
        finite: true,
    };
    assert_eq!(signature.outputs.get().len(), 1);
    assert_eq!(model.sidecar().outputs.len(), 1);
    let port = &signature.outputs.get()[0];
    let binding = &model.sidecar().outputs[0];
    output.check(port, binding).unwrap();
    output.axes = &[
        (Batch, Fixed(1)),
        (Channel, Fixed(1)),
        (Feature, Fixed(1)),
        (Time, Bounded(1, super::LIMIT as u64)),
    ];
    assert!(matches!(
        output.check(port, binding),
        Err(ModelComputeRefusal::UnsupportedShape)
    ));
}
