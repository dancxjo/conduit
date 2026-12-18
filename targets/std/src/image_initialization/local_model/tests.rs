use super::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use std::{io::ErrorKind, net::TcpListener};

#[test]
fn checked_worker_refuses_undersized_image_memory_before_provider_warmup() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let digest = format!("sha256:{}", "a".repeat(64));
    let mut equipment = format!(
        r#"  base = {{kind: "{LOCAL_MODEL_IMAGE_BASE}", implementation: "{LOCAL_MODEL_IMAGE_DRIVER}", initialization: {{endpoint: "{endpoint}", model: "fixture:latest", offer_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", model_memory_mib: 8}}}}
  capability = {{kind: "llm/generate-stream", pinned_implementation: "std/local-open-weight-model@1"}}
"#,
    );
    for (id, class, slots) in [
        (
            "std/local-model-memory",
            conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE,
            7,
        ),
        (
            "std/local-model-compute",
            conduit_ai::LOCAL_MODEL_COMPUTE_RESOURCE,
            4,
        ),
        (
            "std/local-model-inference-slots",
            conduit_ai::LOCAL_MODEL_INFERENCE_SLOT_RESOURCE,
            1,
        ),
        (
            "std/local-model-queue-items",
            conduit_ai::LOCAL_MODEL_QUEUE_ITEM_RESOURCE,
            1,
        ),
        (
            "std/local-model-queue-kib",
            conduit_ai::LOCAL_MODEL_QUEUE_KIB_RESOURCE,
            8,
        ),
    ] {
        use std::fmt::Write as _;
        writeln!(
            equipment,
            r#"  need = {{id: "{id}", class: "{class}", slots: {slots}, bytes: 1}}"#,
        )
        .unwrap();
    }
    equipment.push_str("  limits =");
    let source = include_str!("../../../profiles/linux-computer.host.conduit")
        .replace("  limits =", &equipment);
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/model-image-capacity".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let discovery = OllamaDiscovery {
        endpoint,
        runtime_version: "fixture/1".into(),
        model_name: "fixture:latest".into(),
        model_content_identity: digest,
        model_bytes: 1024,
        architecture: "fixture".into(),
        parameter_profile: "tiny".into(),
        quantization: "fixture".into(),
        context_length: 4096,
        completion_supported: true,
        embedding_supported: false,
        vision_supported: false,
    };
    let result =
        discovery.initialize_checked(8, vec![LocalModelKindProfile::StreamGenerate], |offer| {
            checked_resources(&image, &offer.limits)
        });
    let Err(refusal) = result else {
        panic!("undersized model budget unexpectedly admitted");
    };
    assert!(
        refusal.contains(conduit_ai::LOCAL_MODEL_MEMORY_RESOURCE),
        "{refusal}"
    );
    let Err(error) = listener.accept() else {
        panic!("model worker contacted the provider before budget admission");
    };
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
}
