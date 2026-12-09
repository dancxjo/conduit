//! Exact provider selections shared by the native speech and model proofs.
use crate::hosted_local_model::{
    HostedLocalModelAdapter, OllamaLocalModelAdapter, DEFAULT_OLLAMA_ENDPOINT,
};
use conduit_host_hosted::ollama_initialization::{
    OLLAMA_BASE_KIND, OLLAMA_PROVIDER_IMPLEMENTATION,
};
use conduit_host_make::{CapabilityIntent, ConfigurationBase, HostConfiguration, ResourceBudget};
use sha2::{Digest, Sha256};

pub(crate) fn add_ollama(
    source: &mut HostConfiguration,
    adapter: &OllamaLocalModelAdapter,
    model: &str,
) {
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(adapter.offer()).unwrap())
    );
    source.bases.push(ConfigurationBase {
        kind: OLLAMA_BASE_KIND.into(),
        implementation: Some(OLLAMA_PROVIDER_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "endpoint": DEFAULT_OLLAMA_ENDPOINT,
                "model": model,
                "model_memory_mib": adapter.offer().limits.admitted_memory_mib,
                "offer_sha256": digest,
            }))
            .unwrap(),
        ),
    });
    for offer in adapter
        .offer()
        .capability_offers()
        .unwrap()
        .into_iter()
        .chain(std::iter::once(
            conduit_std_offers::model_result_flow_to_text_std_offer(),
        ))
    {
        source.capabilities.push(CapabilityIntent {
            kind: offer.kind_id.as_str().into(),
            pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
        });
    }
    source.resources.extend(
        crate::hosted_local_model::resource_offers(&adapter.offer().limits)
            .into_iter()
            .map(|pool| ResourceBudget {
                id: pool.pool_id.as_str().into(),
                class: pool.class_id.as_str().into(),
                slots: pool.capacity_units,
                bytes: u64::from(pool.capacity_units),
            }),
    );
}

pub(crate) fn add_ryan(source: &mut HostConfiguration) {
    add_ryan_with_reply_events(source, false);
}

pub(crate) fn add_ryan_with_reply_events(source: &mut HostConfiguration, ordered: bool) {
    use conduit_host_hosted::ryan_initialization::{
        RYAN_BASE_KIND, RYAN_CONTENT_BYTES, RYAN_PROVIDER_IMPLEMENTATION, RYAN_PROVIDER_POOL,
    };
    use std::{fs, path::PathBuf};
    #[derive(serde::Deserialize)]
    struct Assets {
        checkpoint: PathBuf,
        config: PathBuf,
        pronunciation_library: PathBuf,
        runtime_library: String,
    }
    let assets: Assets = serde_json::from_slice(
        &fs::read(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap()).unwrap(),
    )
    .unwrap();
    let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
    let mut identity = Sha256::new();
    for path in [
        worker.as_path(),
        assets.pronunciation_library.as_path(),
        std::path::Path::new(&assets.runtime_library),
        assets.checkpoint.as_path(),
        assets.config.as_path(),
    ] {
        identity.update(Sha256::digest(fs::read(path).unwrap()));
    }
    identity.update(8u16.to_le_bytes());
    source.bases.push(ConfigurationBase {
        kind: RYAN_BASE_KIND.into(),
        implementation: Some(RYAN_PROVIDER_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "worker": worker,
                "pronunciation_library": assets.pronunciation_library,
                "config": assets.config,
                "checkpoint": assets.checkpoint,
                "runtime_library": assets.runtime_library,
                "content_sha256": format!("{:x}", identity.finalize()),
                "maximum_calls": 8,
            }))
            .unwrap(),
        ),
    });
    source.resources.push(ResourceBudget {
        id: RYAN_PROVIDER_POOL.into(),
        class: conduit_std_offers::RYAN_RESOURCE_CLASS.into(),
        slots: 1,
        bytes: RYAN_CONTENT_BYTES,
    });
    let (voice, implementation, commit) = if ordered {
        (
            conduit_std_offers::ryan_reply_streaming_kind(),
            conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION,
            conduit_std_offers::generated_reply_events_commit_offer(),
        )
    } else {
        (
            conduit_std_offers::ryan_streaming_kind(),
            conduit_std_offers::RYAN_STREAM_IMPLEMENTATION,
            conduit_std_offers::generated_reply_commit_offer(),
        )
    };
    for (kind, implementation) in [
        (voice.kind_id, implementation.to_owned()),
        (
            commit.kind_id,
            commit.implementation.implementation_id.as_str().to_owned(),
        ),
    ] {
        source.capabilities.push(CapabilityIntent {
            kind: kind.as_str().into(),
            pinned_implementation: Some(implementation),
        });
    }
}
