//! Installs the exact configured model in the original IMAGE offer ledger.
use super::*;
use crate::{
    hosted_local_model::{HostedLocalModelAdapter, OllamaDiscovery, OllamaLocalModelAdapter},
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
};
use conduit_host_make::{CheckedHostConfiguration, ConfigurationValue};
use conduit_std_offers::{OLLAMA_BASE_KIND, OLLAMA_PROVIDER_IMPLEMENTATION};

pub(crate) struct InitialOllama {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: OllamaLocalModelAdapter,
}

impl InitialOllama {
    pub(super) fn stage_if_selected(
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Option<Self>, String> {
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == OLLAMA_BASE_KIND);
        let Some(base) = bases.next() else {
            return Ok(None);
        };
        if bases.next().is_some() || base.driver != OLLAMA_PROVIDER_IMPLEMENTATION {
            return Err("selected IMAGE requires one exact Ollama Base".into());
        }
        let contract = catalog
            .initialization_contracts
            .get(&base.driver)
            .ok_or("selected Ollama initialization contract missing")?;
        let values = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == OLLAMA_BASE_KIND)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("selected Ollama initialization missing")?
            .checked_values(contract)?;
        let text = |key| match values.get(key) {
            Some(ConfigurationValue::Text(value)) => Ok(value.as_str()),
            _ => Err(format!("invalid Ollama field {key}")),
        };
        let digest = text("offer_sha256")?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("selected Ollama requires a lowercase SHA-256 offer digest".into());
        }
        let memory_mib = match values.get("model_memory_mib") {
            Some(ConfigurationValue::U64(value)) => {
                u32::try_from(*value).map_err(|_| "Ollama memory exceeds its range")?
            }
            _ => return Err("selected Ollama memory reservation missing".into()),
        };
        // Account for bounded inventory, discovery decoding and retained adapter
        // storage. The model's own memory is represented by its separate pool.
        let lease = memory.reserve(8 * 1024 * 1024 + ImageMemoryLease::owned_backing_bytes())?;
        let selected = &image.manifest.implementations;
        let profiles = [
            (
                conduit_ai::LOCAL_MODEL_IMPLEMENTATION,
                conduit_ai::LocalModelKindProfile::GenerateFlow,
            ),
            (
                conduit_ai::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION,
                conduit_ai::LocalModelKindProfile::StreamGenerate,
            ),
        ]
        .into_iter()
        .filter_map(|(implementation, profile)| {
            selected
                .iter()
                .any(|id| id == implementation)
                .then_some(profile)
        })
        .collect::<Vec<_>>();
        if profiles.is_empty() {
            return Err("selected Ollama Base has no admitted generation operation".into());
        }
        let mut adapter = OllamaDiscovery::discover_at(text("endpoint")?, text("model")?)?
            .initialize_reviewed_generation(memory_mib, profiles, digest)?;
        let resources = crate::hosted_local_model::resource_offers(&adapter.offer().limits);
        for resource in &resources {
            let mut selected = image.manifest.resource_budgets.iter().filter(|budget| {
                budget.id == resource.pool_id.as_str() || budget.class == resource.class_id.as_str()
            });
            let budget = selected
                .next()
                .filter(|_| selected.next().is_none())
                .ok_or("selected IMAGE requires one budget per Ollama pool")?;
            if budget.id != resource.pool_id.as_str()
                || budget.class != resource.class_id.as_str()
                || budget.slots != resource.capacity_units
                || budget.bytes == 0
            {
                return Err("selected Ollama budget differs from its initialized provider".into());
            }
        }
        let capabilities = adapter
            .offer()
            .capability_offers()
            .map_err(|error| format!("Ollama Back: {error:?}"))?
            .into_iter()
            .filter(|offer| {
                checked.profile().capabilities.iter().any(|selection| {
                    selection.kind == offer.kind_id.as_str()
                        && selection.implementation
                            == offer.implementation.implementation_id.as_str()
                })
            })
            .collect();
        adapter._image_backing = Some(lease);
        Ok(Some(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: format!("ollama/{digest}").into(),
                provider_generation: config.offer_generation.0,
                mechanism_family: OLLAMA_BASE_KIND.into(),
                implementation_id: OLLAMA_PROVIDER_IMPLEMENTATION.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources,
            },
            adapter,
        }))
    }
}

#[cfg(test)]
mod tests;
