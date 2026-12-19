//! Match the initialized Ryan reply Back to its checked IMAGE resource.
use super::*;
use crate::{
    hosted_speech_synthesis::{EspeakDiscovery, EspeakSpeechAdapter},
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
};
use conduit_host_make::{CheckedHostConfiguration, ConfigurationValue};
use std::{path::Path, time::Duration};

use conduit_std_offers::RYAN_SYNTHESIZER_BASE_KIND as BASE_KIND;

pub(crate) struct InitialRyan {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: EspeakSpeechAdapter,
}

impl InitialRyan {
    pub(in crate::image_initialization) fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Self, String> {
        let implementation = conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION;
        let class = conduit_std_offers::RYAN_PROVIDER_RESOURCE_CLASS;
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == BASE_KIND);
        let base = bases
            .next()
            .filter(|_| bases.next().is_none())
            .ok_or("selected IMAGE requires exactly one Ryan Base")?;
        if base.driver != implementation
            || !image
                .manifest
                .implementations
                .iter()
                .any(|id| id == implementation)
        {
            return Err("selected IMAGE does not bind the Ryan reply Back".into());
        }
        let contract = catalog
            .initialization_contracts
            .get(implementation)
            .ok_or("selected Ryan initialization contract is missing")?;
        let values = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == BASE_KIND)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("selected Ryan initialization is missing")?
            .checked_values(contract)?;
        let text = |field| match values.get(field) {
            Some(ConfigurationValue::Text(value)) => Ok(value.as_str()),
            _ => Err(format!(
                "selected Ryan initialization requires text field {field}"
            )),
        };
        let mut budgets = image
            .manifest
            .resource_budgets
            .iter()
            .filter(|budget| budget.class == class);
        let budget = budgets
            .next()
            .filter(|_| budgets.next().is_none())
            .ok_or("selected IMAGE requires exactly one Ryan resource budget")?;
        if budget.slots != 1 || budget.bytes == 0 {
            return Err("selected Ryan provider requires one bounded slot".into());
        }

        let python = Path::new(text("python")?);
        let runtime = Path::new(text("runtime")?);
        let bytes = EspeakDiscovery::ryan_verification_backing(python, runtime)
            .and_then(|bytes| bytes.checked_add(ImageMemoryLease::owned_backing_bytes()))
            .ok_or("checked Ryan verification backing overflow")?;
        let backing = memory.reserve(bytes)?;
        let discovery = EspeakDiscovery::inspect_ryan(python, runtime)
            .and_then(EspeakDiscovery::declare_ryan_english)
            .map_err(|error| format!("inspect checked Ryan provider: {error:?}"))?;
        if discovery.provider_sha256 != text("provider_sha256")? {
            return Err("initialized Ryan provider differs from the checked closure".into());
        }
        let provider_identity = discovery.provider_identity();
        let mut adapter = discovery
            .initialize(
                config.host_id.clone(),
                config.boot_id.clone(),
                config.offer_generation,
                format!("grant/checked-ryan/{}", config.boot_id.as_str()).into(),
                Duration::from_secs(30),
            )
            .map_err(|error| format!("initialize checked Ryan provider: {error:?}"))?;
        let offer = adapter
            .reply_streaming_offer()
            .ok_or("initialized provider does not offer Ryan replies")?;
        adapter.bind_image_base(&base.id, backing);
        let pool = adapter.resource_offer();
        if pool.pool_id.as_str() != budget.id {
            return Err("initialized Ryan pool differs from the checked budget".into());
        }
        Ok(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: provider_identity.into(),
                provider_generation: config.offer_generation.0,
                implementation_id: implementation.into(),
                mechanism_family: BASE_KIND.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities: vec![offer],
                resources: vec![pool],
            },
            adapter,
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "ryan/tests.rs"]
mod tests;
