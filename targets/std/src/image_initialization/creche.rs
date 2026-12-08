//! One initialized Crèche encounter factory bound to the original IMAGE.
use super::*;
use crate::kernel_preparation::{ImageMemoryLease, StagedImageMemory};
use conduit_body_make::deployment_runtime_catalog::{
    creche_std_offer, CRECHE_IMPLEMENTATION, CRECHE_RESOURCE,
};
use std::any::Any;

pub struct ImageCrecheSlot<'a> {
    pub pool: ResourcePoolId,
    pub preparation_bytes: usize,
    pub retained_bytes: usize,
    pub prepare: Box<dyn FnOnce() -> Result<Box<dyn Any + Send>, String> + 'a>,
}

pub(crate) struct PreparedImageCreche {
    pub(crate) entry: BaseProviderEntry,
    factory: Box<dyn Any + Send>,
    _memory: ImageMemoryLease,
}

impl ImageCrecheSlot<'_> {
    pub(crate) fn stage(
        self,
        config: &StdHostConfig,
        image: &HostImage,
        memory: &StagedImageMemory<'_>,
    ) -> Result<PreparedImageCreche, String> {
        let manifest = &image.manifest;
        let mut bases = manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == "creche/encounter");
        let selected = bases.next().ok_or("IMAGE lacks a Crèche encounter Base")?;
        if selected.driver != CRECHE_IMPLEMENTATION
            || bases.next().is_some()
            || !manifest
                .implementations
                .iter()
                .any(|id| id == CRECHE_IMPLEMENTATION)
            || !manifest.resource_budgets.iter().any(|pool| {
                pool.id == self.pool.as_str()
                    && pool.class == CRECHE_RESOURCE
                    && pool.slots == 1
                    && pool.bytes > 0
            })
            || self.retained_bytes < ImageMemoryLease::owned_backing_bytes()
            || self.retained_bytes > self.preparation_bytes
        {
            return Err("Crèche requires its exact finite initialized IMAGE slot".into());
        }
        let mut backing = memory.reserve(self.preparation_bytes)?;
        let factory = (self.prepare)()?;
        backing.retain_result(self.retained_bytes);
        Ok(PreparedImageCreche {
            entry: BaseProviderEntry {
                base_id: selected.id.as_str().into(),
                provider_instance_id: format!("{}/creche-encounter", config.boot_id.as_str())
                    .into(),
                provider_generation: config.offer_generation.0,
                implementation_id: CRECHE_IMPLEMENTATION.into(),
                mechanism_family: "creche/encounter".into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities: vec![creche_std_offer()],
                resources: vec![resource_offer(self.pool.as_str(), CRECHE_RESOURCE, 1)],
            },
            factory,
            _memory: backing,
        })
    }
}

impl StdHost {
    /// Borrow the exact typed factory retained by this selected IMAGE. The
    /// owner's operation still needs independent invitation and review.
    pub fn selected_creche_factory<T: Any>(&self) -> Option<&T> {
        self.selected_creche.as_ref()?.factory.downcast_ref()
    }
}
