//! Initialized resource ledger state, current observations and release.
use super::*;

#[derive(Debug, Clone)]
pub(crate) struct KernelResourceLedger {
    pub(super) image_memory: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    pub(super) image_bounds: Option<conduit_host_make::HostBounds>,
    // Exact charged tokens retained after uncertain platform retirement.
    // Terminal quarantine: there is deliberately no automatic recovery API.
    pub(super) retirement_hold: Option<Vec<KernelResourceReservation>>,
    pub(super) identity: (
        conduit_core::HostId,
        conduit_core::BootId,
        conduit_core::OfferGeneration,
    ),
    pub(super) pools: Vec<PoolUsage>,
    pub(super) instances: Vec<(conduit_core::CapabilityId, u16)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KernelResourceReservation {
    pub(super) plan_id: PlanId,
    pub(super) bindings: Vec<ResourceBinding>,
    pub(super) instances: Vec<(conduit_core::CapabilityId, u16)>,
}

impl KernelResourceLedger {
    pub(super) fn counter_backing_bytes() -> usize {
        core::mem::size_of::<std::sync::atomic::AtomicUsize>() + 2 * core::mem::size_of::<usize>()
    }

    /// Retain already charged tokens without releasing, cloning or allocating.
    /// Process drop is not proof that an external provider has quiesced; a
    /// replacement Host requires its own real provider admission.
    pub(crate) fn quarantine_retirement(&mut self, reservations: Vec<KernelResourceReservation>) {
        assert!(
            self.retirement_hold.is_none(),
            "Host retirement already quarantined"
        );
        self.retirement_hold = Some(reservations);
    }

    pub(crate) fn require_available(&self) -> Result<(), String> {
        if self.retirement_hold.is_some() {
            return Err("Host quarantined: Creche platform retirement is uncertain".into());
        }
        Ok(())
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.retirement_hold.is_none()
            && self.pools.iter().all(|pool| pool.used_units == 0)
            && self.instances.iter().all(|(_, active)| *active == 0)
    }

    /// Initialized Base backing may remain owned during fixed owner setup;
    /// an admitted kernel instance or uncertain retirement may not.
    pub(crate) fn require_owner_identity_preparation(&self) -> Result<(), String> {
        self.require_available()?;
        if self.instances.iter().any(|(_, active)| *active != 0) {
            return Err("fixed owner preparation requires no admitted kernel instances".into());
        }
        Ok(())
    }

    pub(crate) fn new(advertisement: &HostAdvertisement) -> Result<Self, String> {
        if advertisement.protocol_version != PROTOCOL_VERSION {
            return Err("kernel host advertisement uses the wrong protocol version".to_string());
        }
        let mut pools = Vec::with_capacity(advertisement.resources.len());
        for offer in &advertisement.resources {
            if pools
                .iter()
                .any(|pool: &PoolUsage| pool.pool_id == offer.pool_id)
            {
                return Err("kernel host resource offers are malformed".into());
            }
            pools.push(PoolUsage::new(offer)?);
        }
        let mut instances = Vec::with_capacity(advertisement.capabilities.len());
        for capability in &advertisement.capabilities {
            if instances
                .iter()
                .any(|(id, _)| id == &capability.capability_id)
            {
                return Err("kernel host capability identities are duplicated".into());
            }
            instances.push((capability.capability_id.clone(), 0));
        }
        Ok(Self {
            image_bounds: None,
            image_memory: None,
            retirement_hold: None,
            identity: (
                advertisement.host_id.clone(),
                advertisement.boot_id.clone(),
                advertisement.offer_generation,
            ),
            pools,
            instances,
        })
    }

    pub(crate) fn release(&mut self, reservation: KernelResourceReservation) -> Result<(), String> {
        self.release_borrowed(&reservation)
    }

    /// Validate the entire release before changing either pool or instance usage.
    /// The successful prepared-token path requires no cloning or allocation.
    pub(crate) fn release_borrowed(
        &mut self,
        reservation: &KernelResourceReservation,
    ) -> Result<(), String> {
        for (id, _) in &reservation.instances {
            let (_, used) = self
                .instances
                .iter()
                .find(|(candidate, _)| candidate == id)
                .ok_or("released capability is absent from the ledger")?;
            let released = reservation
                .instances
                .iter()
                .filter(|(candidate, _)| candidate == id)
                .try_fold(0u16, |sum, (_, count)| sum.checked_add(*count))
                .ok_or("capability release exceeded its reservation")?;
            if released > *used {
                return Err("capability release exceeded its reservation".into());
            }
        }
        // Pool release itself checks every pool and group before mutation.
        PoolUsage::release_all(&mut self.pools, &reservation.bindings)?;
        for (id, released) in &reservation.instances {
            let (_, used) = self
                .instances
                .iter_mut()
                .find(|(candidate, _)| candidate == id)
                .expect("validated capability release");
            *used -= released;
        }
        Ok(())
    }

    pub(crate) fn observe_bindings(
        &self,
        advertisement: &HostAdvertisement,
        bindings: &[ResourceBinding],
        sign_ids: &[SignId],
    ) -> Result<Vec<ResourceObservation>, String> {
        self.observe_pools(
            advertisement,
            bindings.iter().map(|b| (&b.pool_id, &b.class_id)),
            sign_ids,
        )
    }

    pub(crate) fn observe_offers(
        &self,
        advertisement: &HostAdvertisement,
        offers: &[conduit_core::ResourceOffer],
        sign_ids: &[SignId],
    ) -> Result<Vec<ResourceObservation>, String> {
        self.observe_pools(
            advertisement,
            offers.iter().map(|o| (&o.pool_id, &o.class_id)),
            sign_ids,
        )
    }

    pub(super) fn require_current_advertisement(
        &self,
        advertisement: &HostAdvertisement,
    ) -> Result<(), String> {
        if (&self.identity.0, &self.identity.1, self.identity.2)
            != (
                &advertisement.host_id,
                &advertisement.boot_id,
                advertisement.offer_generation,
            )
        {
            return Err("resource operation targets a stale initialized Host ledger".into());
        }
        Ok(())
    }

    fn observe_pools<'a>(
        &self,
        advertisement: &HostAdvertisement,
        pools: impl ExactSizeIterator<
            Item = (
                &'a conduit_core::ResourcePoolId,
                &'a conduit_core::ResourceClassId,
            ),
        >,
        sign_ids: &[SignId],
    ) -> Result<Vec<ResourceObservation>, String> {
        self.require_available()?;
        self.require_current_advertisement(advertisement)?;
        if pools.len() != sign_ids.len() {
            return Err(
                "resource observation Sign width does not match the sealed bindings".into(),
            );
        }
        let mut observations = Vec::with_capacity(pools.len());
        for ((pool_id, class_id), sign_id) in pools.zip(sign_ids) {
            if sign_id.as_str().is_empty() {
                return Err("resource observation Sign identity is empty".into());
            }
            let pool = self
                .pools
                .iter()
                .find(|pool| &pool.pool_id == pool_id && &pool.class_id == class_id)
                .ok_or_else(|| {
                    format!(
                        "sealed resource pool '{}' is absent from the current host ledger",
                        pool_id.as_str()
                    )
                })?;
            observations.push(ResourceObservation {
                host_id: advertisement.host_id.clone(),
                boot_id: advertisement.boot_id.clone(),
                offer_generation: advertisement.offer_generation,
                pool_id: pool.pool_id.clone(),
                class_id: pool.class_id.clone(),
                health: ResourceHealth::Ready,
                unreserved_units: pool.capacity_units - pool.used_units,
                utilized_units: pool.used_units,
                sign_id: sign_id.clone(),
            });
        }
        Ok(observations)
    }
}

#[cfg(target_os = "linux")]
impl crate::StdHost {
    /// Local kernel and attachment custody only. The service still owns
    /// protocol sessions, provider workers and any pending transitions.
    pub fn member_resources_idle(&self) -> bool {
        self.kernel_resources.is_idle()
            && self.terminal_attachment.is_none()
            && self.mcp_attachment.is_none()
            && self.body_conversation_context.is_none()
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn member_stop_requires_released_kernel_and_provider_custody() {
    let (mut host, plan, _) = crate::host_execution::scalar_tape_fixture::prepare(
        "plot arithmetic (\n >> value: U64\n result: U64 >>\n) = (. + 1)\n",
        "arithmetic",
        true,
    );
    assert!(host.member_resources_idle());
    let actual = host.advertisement().clone();
    let reservation = host
        .kernel_resources
        .prepare_and_reserve(&actual, &plan.fragments[0])
        .unwrap();
    assert!(!host.member_resources_idle());
    host.kernel_resources.release(reservation).unwrap();
    assert!(host.member_resources_idle());
    let (attached, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
    host.terminal_attachment = Some(attached);
    assert!(!host.member_resources_idle());
    host.terminal_attachment = None;
    host.kernel_resources.quarantine_retirement(Vec::new());
    assert!(!host.member_resources_idle());
}
