//! Shared live model selection for Pete's hosted qualification checks.
pub(super) struct Selection {
    pub model: String,
    pub memory_mib: u32,
    pub expected_digest: Option<String>,
}

pub(super) fn selection() -> Selection {
    Selection {
        model: std::env::var("CONDUIT_PETE_LIVE_MODEL").unwrap_or_else(|_| "gemma3:latest".into()),
        memory_mib: std::env::var("CONDUIT_PETE_LIVE_MEMORY_MIB")
            .unwrap_or_else(|_| "6144".into())
            .parse()
            .expect("CONDUIT_PETE_LIVE_MEMORY_MIB must be an integer"),
        expected_digest: std::env::var("CONDUIT_PETE_LIVE_MODEL_DIGEST").ok(),
    }
}

#[allow(dead_code)] // The CLI proof passes this selection through the public command.
pub(super) fn ollama_episode_model(
) -> Box<dyn conduit_std_host::hosted_local_model::HostedLocalModelAdapter> {
    use conduit_ai::LocalModelKindProfile;
    use conduit_std_host::hosted_local_model::OllamaDiscovery;

    let Selection {
        model,
        memory_mib,
        expected_digest,
    } = selection();
    println!("Live Pete model: {model}; admitted memory: {memory_mib} MiB");
    let discovery = OllamaDiscovery::discover(&model).unwrap();
    if let Some(expected) = expected_digest {
        assert_eq!(
            discovery.model_content_identity, expected,
            "model digest before initialization"
        );
    }
    let adapter = discovery
        .clone()
        .initialize(memory_mib, vec![LocalModelKindProfile::GenerateFlow])
        .unwrap();
    use conduit_std_host::hosted_local_model::HostedLocalModelAdapter;
    println!(
        "CONDUIT_PETE_MODEL_EVIDENCE={}",
        serde_json::json!({
            "proof_class": "local_model_initialization",
            "discovery": discovery,
            "initialized_offer": adapter.offer(),
        })
    );
    Box::new(adapter)
}

#[allow(dead_code)] // Smoke checks share selection without a qualification Plot receipt.
pub(super) fn receipt(
    model: &dyn conduit_std_host::hosted_local_model::HostedLocalModelAdapter,
    source: &str,
    instruction_profile: &str,
) {
    use sha2::{Digest, Sha256};
    println!(
        "CONDUIT_MODEL_QUALIFICATION_EVIDENCE={}",
        serde_json::json!({
            "proof_class": "live_local_model_with_synthetic_inputs",
            "endpoint": "http://127.0.0.1:11434",
            "instruction_profile": instruction_profile,
            "plot_source_sha256": format!("{:x}", Sha256::digest(source.as_bytes())),
            "plot_source": source,
            "initialized_offer": model.offer(),
        })
    );
}
