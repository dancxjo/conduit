//! Bind the initialized streaming model to one exact checked IMAGE.
use super::*;
use crate::hosted_local_model::{
    resource_offers, HostedLocalModelAdapter, LocalModelKindProfile, OllamaDiscovery,
    OllamaLocalModelAdapter,
};
use crate::kernel_preparation::{ImageMemoryLease, StagedImageMemory};
use conduit_std_offers::{LOCAL_MODEL_IMAGE_BASE, LOCAL_MODEL_IMAGE_DRIVER};

pub(crate) struct InitialLocalModel {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: OllamaLocalModelAdapter,
}

impl StdHost {
    /// Initialize the exact selected streaming provider alongside an optional
    /// checked recognition Base before publishing the joined Host.
    pub fn from_selected_model_worker_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
        recognizer: Option<crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = crate::kernel_preparation::StagedImageMemory::verified(
            &config, image, checked, catalog,
        )?;
        let local_model = InitialLocalModel::prepare(&config, image, checked, &memory)?;
        let recognition = recognizer
            .map(|adapter| InitialWhisper::prepare(&config, image, checked, adapter))
            .transpose()?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                local_model: Some(local_model),
                recognition,
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}

impl InitialLocalModel {
    pub(crate) fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        checked: &conduit_host_make::CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Self, String> {
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == LOCAL_MODEL_IMAGE_BASE);
        let base = bases.next().ok_or("IMAGE has no model inference Base")?;
        if bases.next().is_some() {
            return Err("IMAGE must select exactly one model inference Base".into());
        }
        if base.driver != LOCAL_MODEL_IMAGE_DRIVER
            || image.manifest.source_configuration_id.as_deref() != Some(checked.configuration_id())
        {
            return Err("model inference Base differs from its checked IMAGE".into());
        }
        let initialization = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == LOCAL_MODEL_IMAGE_BASE)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("selected model inference Base has no initialization")?;
        let text = |key: &str| {
            initialization
                .values
                .get(key)
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| format!("missing checked model {key}"))
        };
        let expected_digest = text("offer_sha256")?;
        if expected_digest.len() != 64
            || !expected_digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("checked Ollama requires a lowercase SHA-256 offer digest".into());
        }
        let memory_mib = initialization
            .values
            .get("model_memory_mib")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or("invalid checked model memory extent")?;
        // Reuse the retained discovery and adapter envelope from the installed
        // Ollama Base. The provider model itself has a separate memory pool.
        let lease = memory.reserve(8 * 1024 * 1024 + ImageMemoryLease::owned_backing_bytes())?;
        let model = text("model")?;
        let discovered = OllamaDiscovery::discover_at(text("endpoint")?, model)?;
        if discovered.model_name != model {
            return Err("initialized Ollama model name differs from checked Source".into());
        }
        let (mut adapter, resources) = discovered.initialize_checked(
            memory_mib,
            vec![LocalModelKindProfile::StreamGenerate],
            |offer| {
                check_offer_digest(offer, expected_digest)?;
                checked_resources(image, &offer.limits)
            },
        )?;
        adapter._image_backing = Some(lease);
        let mut capabilities = adapter
            .offer()
            .capability_offers()
            .map_err(|error| format!("initialized model offer: {error:?}"))?;
        capabilities.retain(|offer| {
            image.manifest.implementations.iter().any(|selected| {
                selected.as_str() == offer.implementation.implementation_id.as_str()
            })
        });
        if capabilities.is_empty() {
            return Err("checked IMAGE selects no initialized model back".into());
        }
        Ok(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: format!("ollama/{expected_digest}").into(),
                provider_generation: config.offer_generation.0,
                implementation_id: LOCAL_MODEL_IMAGE_DRIVER.into(),
                mechanism_family: LOCAL_MODEL_IMAGE_BASE.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources,
            },
            adapter,
        })
    }
}

fn check_offer_digest(offer: &conduit_ai::LocalModelOffer, expected: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let canonical = serde_json::to_vec(offer).map_err(|error| error.to_string())?;
    if format!("{:x}", Sha256::digest(canonical)) != expected {
        return Err("initialized Ollama offer differs from checked Source".into());
    }
    Ok(())
}

fn checked_resources(
    image: &HostImage,
    limits: &conduit_ai::LocalModelLimits,
) -> Result<Vec<ResourceOffer>, String> {
    let resources = resource_offers(limits);
    for resource in &resources {
        let mut budgets = image.manifest.resource_budgets.iter().filter(|budget| {
            budget.class == resource.class_id.as_str() || budget.id == resource.pool_id.as_str()
        });
        let selected = budgets
            .next()
            .ok_or("checked IMAGE omitted a model budget")?;
        if budgets.next().is_some()
            || selected.class != resource.class_id.as_str()
            || selected.id != resource.pool_id.as_str()
            || selected.slots != resource.capacity_units
            || selected.bytes == 0
        {
            return Err(format!(
                "checked model budget differs from initialized capacity for {}",
                resource.class_id.as_str(),
            ));
        }
    }
    Ok(resources)
}

#[cfg(test)]
mod tests;
