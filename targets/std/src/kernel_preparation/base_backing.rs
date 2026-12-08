//! Base-owned backing is reserved before initialization and outlives child Plays.
//! This token is not a Plan, a grant, or permission to perform a Host Call.
use super::{pool_usage::PoolUsage, KernelResourceLedger};
use conduit_core::{
    BaseInstanceId, BaseLifecycle, BaseRegistry, HostAdvertisement, ResourceBinding,
    ResourcePoolId, RUNTIME_MEMORY_RESOURCE_CLASS,
};

/// Affine accounting custody. Dropping a token never makes live backing free.
/// The native owner must first establish actual quiescence and retirement.
pub(crate) struct BaseBackingReservation {
    identity: (
        conduit_core::HostId,
        conduit_core::BootId,
        conduit_core::OfferGeneration,
    ),
    base: BaseInstanceId,
    generation: u64,
    binding: ResourceBinding,
}
impl BaseBackingReservation {
    #[cfg(all(target_os = "linux", feature = "linux-display"))]
    pub(crate) fn matches_operation_provider(
        &self,
        claim: &conduit_core::BaseOperationClaim,
    ) -> bool {
        self.identity.0 == claim.host_id
            && self.identity.1 == claim.boot_id
            && self.base == claim.base_instance_id
            && self.generation == claim.base_provider_generation
    }

    #[cfg(all(target_os = "linux", feature = "linux-display"))]
    pub(crate) fn owned_identity_bytes(&self) -> Option<usize> {
        self.identity
            .0
             .0
            .capacity()
            .checked_add(self.identity.1 .0.capacity())?
            .checked_add(self.base.0.capacity())?
            .checked_add(self.binding.pool_id.0.capacity())?
            .checked_add(self.binding.class_id.0.capacity())
    }
    pub(crate) fn bytes(&self) -> u32 {
        self.binding.units
    }
    pub(crate) fn adopt_refreshed_ledger(&mut self, ledger: &KernelResourceLedger) {
        self.identity = ledger.identity.clone();
    }
}
impl KernelResourceLedger {
    /// Add capability offers between child Plays without retiring or freeing
    /// the actual Base owner. Existing resources/providers must be unchanged.
    pub(crate) fn prepare_capability_refresh(
        &self,
        current: &HostAdvertisement,
        next: &HostAdvertisement,
        backing: Option<&BaseBackingReservation>,
    ) -> Result<Self, String> {
        self.require_available()?;
        self.require_reference_reconfiguration()?;
        if self.identity
            != (
                current.host_id.clone(),
                current.boot_id.clone(),
                current.offer_generation,
            )
            || next.host_id != current.host_id
            || next.boot_id != current.boot_id
            || next.offer_generation.0
                != current
                    .offer_generation
                    .0
                    .checked_add(1)
                    .ok_or("offer generation exhausted")?
            || next.resources != current.resources
            || next.bases != current.bases
            || !current
                .capabilities
                .iter()
                .all(|offer| next.capabilities.contains(offer))
            || !match backing {
                Some(token) => self.only_base_backing_is_reserved(token),
                None => self.is_idle(),
            }
        {
            return Err(
                "capability refresh requires unchanged Base resources and quiescent child Plays"
                    .into(),
            );
        }
        let mut staged = Self::new(next)?;
        if let Some(token) = backing {
            // Transfer accounting into the staged generation, not a second
            // owner/token and not a release/reacquire of physical backing.
            PoolUsage::reserve_all(&mut staged.pools, core::slice::from_ref(&token.binding))?;
        }
        Ok(staged)
    }
    /// The native Root supplies an independently configured current pool and
    /// finite backing size. A received Plan cannot provide this expectation.
    pub(crate) fn reserve_base_backing(
        &mut self,
        host: &HostAdvertisement,
        registry: &BaseRegistry,
        base: &BaseInstanceId,
        generation: u64,
        pool: &ResourcePoolId,
        bytes: u32,
    ) -> Result<BaseBackingReservation, String> {
        self.require_available()?;
        if bytes == 0
            || self.identity.0 != host.host_id
            || self.identity.1 != host.boot_id
            || self.identity.2 != host.offer_generation
        {
            return Err("Base backing requires the exact initialized Host ledger".into());
        }
        let provider = registry
            .entries()
            .iter()
            .find(|entry| {
                &entry.provider_instance_id == base
                    && entry.provider_generation == generation
                    && entry.lifecycle == BaseLifecycle::Ready
            })
            .ok_or("Base backing provider is not current and ready")?;
        if !host.bases.iter().any(|entry| {
            entry.base_id == provider.base_id
                && entry.provider_instance_id == provider.provider_instance_id
                && entry.provider_generation == provider.provider_generation
                && entry.implementation_id == provider.implementation_id
                && entry.mechanism_family == provider.mechanism_family
                && entry.enforcement_class == provider.enforcement_class
        }) {
            return Err("Base backing provider is absent from the staged current offer".into());
        }
        let offer = provider
            .resources
            .iter()
            .find(|offer| {
                &offer.pool_id == pool && offer.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS
            })
            .ok_or("Base backing pool is not independently configured on this provider")?;
        if !host.resources.iter().any(|current| current == offer)
            || !self
                .pools
                .iter()
                .any(|current| current.matches_offer(offer))
            || offer.compute.is_some()
            || offer.content.is_some()
        {
            return Err("Base backing pool differs from the initialized resource ledger".into());
        }
        let binding = ResourceBinding {
            pool_id: pool.clone(),
            class_id: RUNTIME_MEMORY_RESOURCE_CLASS.into(),
            units: bytes,
            protected: None,
            compute: None,
            content: None,
        };
        PoolUsage::reserve_all(&mut self.pools, core::slice::from_ref(&binding))?;
        Ok(BaseBackingReservation {
            identity: self.identity.clone(),
            base: base.clone(),
            generation,
            binding,
        })
    }
    pub(crate) fn only_base_backing_is_reserved(&self, token: &BaseBackingReservation) -> bool {
        token.identity == self.identity
            && self.instances.iter().all(|(_, used)| *used == 0)
            && self.pools.iter().all(|pool| {
                pool.used_units
                    == if pool.pool_id == token.binding.pool_id
                        && pool.class_id == token.binding.class_id
                    {
                        token.binding.units
                    } else {
                        0
                    }
            })
    }
    /// Call only after the actual native owner has joined/retired. Refusal
    /// returns the unchanged token; it cannot silently discard live custody.
    #[allow(clippy::result_large_err)] // Refusal returns affine custody without another allocation.
    pub(crate) fn release_base_backing(
        &mut self,
        token: BaseBackingReservation,
    ) -> Result<(), (BaseBackingReservation, String)> {
        if token.identity != self.identity
            || token.base.as_str().is_empty()
            || token.generation == 0
        {
            return Err((
                token,
                "Base backing retirement targets a different ledger".into(),
            ));
        }
        if let Err(reason) =
            PoolUsage::release_all(&mut self.pools, core::slice::from_ref(&token.binding))
        {
            return Err((token, reason));
        }
        Ok(())
    }
}
