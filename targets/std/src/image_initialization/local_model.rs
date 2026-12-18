//! Bind the initialized streaming model to one exact checked IMAGE.
use super::*;
use crate::hosted_local_model::{
    resource_offers, HostedLocalModelAdapter, LocalModelKindProfile, OllamaDiscovery,
    OllamaLocalModelAdapter,
};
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
        let local_model = InitialLocalModel::prepare(&config, image, checked)?;
        let recognition = recognizer
            .map(|adapter| InitialWhisper::prepare(&config, image, checked, adapter))
            .transpose()?;
        Self::from_selected_initial_bases(
            config,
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
    fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        checked: &conduit_host_make::CheckedHostConfiguration,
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
        let expected_digest = text("model_digest")?
            .strip_prefix("sha256:")
            .filter(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or("checked model digest must be canonical sha256")?;
        let memory_mib = initialization
            .values
            .get("admitted_memory_mib")
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or("invalid checked model memory extent")?;
        let model = text("model")?;
        let discovered = OllamaDiscovery::discover_at(text("endpoint")?, model)?;
        let digest = discovered
            .model_content_identity
            .strip_prefix("sha256:")
            .unwrap_or(&discovered.model_content_identity);
        if discovered.model_name != model || digest != expected_digest {
            return Err(
                "initialized Ollama model name or digest differs from the checked Base".into(),
            );
        }
        let (adapter, resources) = discovered.initialize_checked(
            memory_mib,
            vec![LocalModelKindProfile::StreamGenerate],
            |limits| checked_resources(image, limits),
        )?;
        let capabilities = adapter
            .offer()
            .capability_offers()
            .map_err(|error| format!("initialized model offer: {error:?}"))?;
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

fn checked_resources(
    image: &HostImage,
    limits: &conduit_ai::LocalModelLimits,
) -> Result<Vec<ResourceOffer>, String> {
    let mut resources = resource_offers(limits);
    for resource in &mut resources {
        let mut budgets = image
            .manifest
            .resource_budgets
            .iter()
            .filter(|budget| budget.class == resource.class_id.as_str());
        let selected = budgets
            .next()
            .ok_or("checked IMAGE omitted a model budget")?;
        if budgets.next().is_some() || selected.slots != resource.capacity_units {
            return Err(format!(
                "checked model budget differs from initialized capacity for {}",
                resource.class_id.as_str(),
            ));
        }
        resource.pool_id = selected.id.as_str().into();
    }
    Ok(resources)
}

#[cfg(test)]
mod tests;
