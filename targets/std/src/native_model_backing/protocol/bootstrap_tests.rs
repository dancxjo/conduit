use super::*;
use crate::native_model_backing::{profile, Layout};
use sha2::{Digest, Sha256};

fn header(graph_sha256: [u8; 32]) -> Bootstrap {
    Bootstrap {
        reply_format: ReplyFormat::BoundedV1,
        profile: NativeCpuProfile {
            runtime_library: "/fixture/runtime".into(),
            runtime_sha256: profile::RUNTIME_SHA256,
            maximum_calls: 1,
        },
        grant: NativeBackingGrant {
            maximum_private_bytes: 1024,
            maximum_fixed_mapping_bytes: 1024,
        },
        graph_sha256,
    }
}

#[test]
fn binary_graph_preserves_following_command_and_refuses_mismatched_bytes() {
    let graph = include_bytes!("../../../tests/fixtures/model-pair-f32.onnx");
    let digest = Layout::Pair.graph_digest();
    let mut wire = Vec::new();
    send_bootstrap(&mut wire, &header(digest), graph).unwrap();
    wire.push(b'G');
    let mut input = wire.as_slice();
    let control: Bootstrap = receive(&mut input).unwrap();
    let (layout, bytes) = receive_graph(&mut input, control.graph_sha256).unwrap();
    assert_eq!(layout, Layout::Pair);
    assert_eq!(bytes, graph);
    assert_eq!(input, b"G");
    let mut wrong = *graph;
    wrong[0] ^= 1;
    assert_eq!(
        receive_graph(&mut &wrong[..], digest),
        Err(NativeBackingRefusal::IdentityMismatch)
    );
    assert_eq!(
        receive_graph(&mut &graph[..graph.len() - 1], digest),
        Err(NativeBackingRefusal::Io)
    );
    let mut untouched = &graph[..];
    assert_eq!(
        receive_graph(&mut untouched, [0; 32]),
        Err(NativeBackingRefusal::IdentityMismatch)
    );
    assert_eq!(untouched, graph);
}

#[test]
fn large_raw_transfer_keeps_control_bound_without_admitting_unlisted_model() {
    let graph = vec![255; 3_273_561];
    let digest = Sha256::digest(&graph).into();
    let mut wire = Vec::new();
    send_bootstrap(&mut wire, &header(digest), &graph).unwrap();
    assert!(wire.len() - graph.len() <= MAX_FRAME + 4);
    let mut input = wire.as_slice();
    let control: Bootstrap = receive(&mut input).unwrap();
    assert_eq!(
        receive_graph(&mut input, control.graph_sha256),
        Err(NativeBackingRefusal::IdentityMismatch)
    );
    assert_eq!(
        read_exact_graph(&mut input, graph.len(), digest).unwrap(),
        graph
    );
    assert!(input.is_empty());
}

#[test]
fn incompatible_or_missing_reply_format_refuses_preparation() {
    let mut wire = serde_json::to_value(header(Layout::Sequence.graph_digest())).unwrap();
    wire.as_object_mut().unwrap().remove("reply_format");
    assert!(serde_json::from_value::<Bootstrap>(wire.clone()).is_err());
    wire["reply_format"] = serde_json::json!("unknown");
    assert!(serde_json::from_value::<Bootstrap>(wire).is_err());
}
