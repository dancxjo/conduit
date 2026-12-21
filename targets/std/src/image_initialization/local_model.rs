//! Bind reviewed local model equipment to its checked IMAGE Base and pools.
use super::*;
use crate::hosted_local_model::{resource_offers, HostedLocalModelAdapter, LocalModelKindProfile};
use conduit_std_offers::installed_model as model;

pub(crate) struct InitialLocalModel {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: Box<dyn HostedLocalModelAdapter>,
}

impl StdHost {
    /// Initialize a headless IMAGE with the explicitly supplied model provider.
    /// Installing the IMAGE alone leaves model equipment uninitialized.
    pub fn from_selected_timer_and_local_model_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
        adapter: Box<dyn HostedLocalModelAdapter>,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = crate::kernel_preparation::StagedImageMemory::verified(
            &config, image, checked, catalog,
        )?;
        let local_model = InitialLocalModel::prepare(&config, image, checked, adapter)?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                local_model: Some(local_model),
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
        adapter: Box<dyn HostedLocalModelAdapter>,
    ) -> Result<Self, String> {
        let selection = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == model::BASE)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("checked IMAGE has no local model initialization")?;
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == model::BASE);
        let base = bases.next().ok_or("IMAGE has no local model Base")?;
        let offer = adapter.offer();
        if image.manifest.source_configuration_id.as_deref() != Some(checked.configuration_id())
            || bases.next().is_some()
            || base.driver != model::LOCAL_MODEL_IMPLEMENTATION
            || offer.supported_profiles.as_slice() != [LocalModelKindProfile::StreamGenerateTurns]
            || selection
                .values
                .get(model::MODEL_CONTENT_IDENTITY_FIELD)
                .and_then(serde_json::Value::as_str)
                != Some(offer.identity.model_content_identity.as_str())
        {
            return Err(
                "local model identity or streaming profile differs from the checked IMAGE".into(),
            );
        }
        let capabilities = offer
            .capability_offers()
            .map_err(|error| format!("invalid initialized model offer: {error:?}"))?;
        let mut resources = resource_offers(&offer.limits);
        for resource in &mut resources {
            let mut budgets = image
                .manifest
                .resource_budgets
                .iter()
                .filter(|budget| budget.class == resource.class_id.as_str());
            let budget = budgets
                .next()
                .ok_or("IMAGE model resource pool is missing")?;
            let bytes_per_unit = match resource.class_id.as_str() {
                model::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
                model::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
                _ => 1,
            };
            if budgets.next().is_some()
                || budget.slots != resource.capacity_units
                || budget.bytes < u64::from(budget.slots) * bytes_per_unit
            {
                return Err(format!(
                    "IMAGE model resource pool differs for {}",
                    resource.class_id.as_str()
                ));
            }
            resource.pool_id = budget.id.as_str().into();
        }
        Ok(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: format!(
                    "{}/{}/ollama",
                    config.host_id.as_str(),
                    config.boot_id.as_str()
                )
                .into(),
                provider_generation: config.offer_generation.0,
                implementation_id: model::LOCAL_MODEL_IMPLEMENTATION.into(),
                mechanism_family: model::BASE.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources,
            },
            adapter,
        })
    }
}
