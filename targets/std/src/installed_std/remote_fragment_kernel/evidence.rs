//! Borrow the authoritative identity and retained Signs without changing the Play.
use super::InstalledRemoteFragment;
use crate::remote_cord_sessions::member::MemberCordRefusal;
use conduit_kernel::{
    HostedSignLog, KernelEvent, KernelEventKind, RemoteEndpointId, RemoteLifecycleIdentity,
    SignQuery,
};
use conduit_plan_lowering::lowering::KernelIdentityMap;
use conduit_plan_lowering::lowering::RemoteCordDirection;

impl InstalledRemoteFragment {
    pub(crate) fn ordered_ingress_delivered(
        &self,
        endpoint: RemoteEndpointId,
        sequence: u64,
    ) -> Result<bool, MemberCordRefusal> {
        let cord = self
            .endpoint_cord(endpoint, RemoteCordDirection::Ingress)
            .map_err(MemberCordRefusal::Kernel)?;
        self.scheduler
            .ordered_ingress_consumed_before(endpoint, cord)
            .map(|watermark| sequence < watermark)
            .map_err(|error| {
                MemberCordRefusal::Kernel(format!("observe ordered ingress delivery: {error:?}"))
            })
    }

    pub(crate) fn retire_confirmed_cord_delivery(
        &mut self,
        endpoint: RemoteEndpointId,
        direction: RemoteCordDirection,
        sequence: u64,
    ) -> Result<(), MemberCordRefusal> {
        let cord = self
            .endpoint_cord(endpoint, direction)
            .map_err(MemberCordRefusal::Kernel)?;
        let direction = match direction {
            RemoteCordDirection::Ingress => conduit_kernel::RemoteCordDirection::Ingress,
            RemoteCordDirection::Egress => conduit_kernel::RemoteCordDirection::Egress,
        };
        self.scheduler
            .retire_confirmed_remote_delivery(endpoint, cord, direction, sequence)
            .map(|_| ())
            .map_err(|error| {
                MemberCordRefusal::Kernel(format!("retire confirmed Cord delivery: {error:?}"))
            })
    }

    /// Exact Plan/fragment mapping used by this kernel. This is not a new identity.
    pub fn kernel_identity(&self) -> &KernelIdentityMap {
        &self.lowered.identity
    }

    /// Read-only retained evidence, including its explicit retention gap and
    /// remote lifecycle identities. Reading does not acknowledge a value or
    /// release any kernel ownership. Callers own any descriptive reconstruction.
    pub fn kernel_signs(&self) -> &HostedSignLog {
        self.scheduler.signs()
    }
}

/// A cursor into the original kernel's Sign log, plus this offer's queue position.
pub(crate) struct RemoteIngressDeliveryEvidence {
    pub(crate) sequence: u64,
    admitted: KernelEvent,
    queued_through_offer: u16,
}

impl InstalledRemoteFragment {
    pub(crate) fn retain_ingress_delivery_evidence(
        &self,
        endpoint: RemoteEndpointId,
        sequence: u64,
    ) -> Result<RemoteIngressDeliveryEvidence, MemberCordRefusal> {
        let cord = self
            .endpoint_cord(endpoint, RemoteCordDirection::Ingress)
            .map_err(MemberCordRefusal::Kernel)?;
        let signs = self.kernel_signs();
        let identity = RemoteLifecycleIdentity {
            endpoint,
            cord,
            direction: conduit_kernel::RemoteCordDirection::Ingress,
            sequence,
        };
        let admitted = signs
            .events()
            .find(|event| {
                event.kind == KernelEventKind::RemoteInputAdmitted
                    && signs.remote_identity(event.sequence) == Some(identity)
            })
            .ok_or(MemberCordRefusal::DeliveryEvidence)?;
        let (queued_through_offer, _) = self
            .scheduler
            .cord_usage(cord)
            .map_err(|_| MemberCordRefusal::DeliveryEvidence)?;
        if queued_through_offer == 0 {
            return Err(MemberCordRefusal::DeliveryEvidence);
        }
        Ok(RemoteIngressDeliveryEvidence {
            sequence,
            admitted,
            queued_through_offer,
        })
    }

    pub(crate) fn ingress_delivery_observed(
        &self,
        evidence: &RemoteIngressDeliveryEvidence,
    ) -> Result<bool, MemberCordRefusal> {
        let signs = self.kernel_signs();
        if signs
            .retention_gap()
            .is_some_and(|gap| gap.last_sequence > evidence.admitted.sequence)
        {
            return Err(MemberCordRefusal::DeliveryEvidence);
        }
        let mut remaining = evidence.queued_through_offer;
        for event in signs
            .events()
            .filter(|event| event.sequence > evidence.admitted.sequence)
        {
            // A planned local input port has exactly one incoming Cord.
            if event.node != evidence.admitted.node || event.port != evidence.admitted.port {
                continue;
            }
            match event.kind {
                KernelEventKind::RemoteInputAdmitted => {
                    return Err(MemberCordRefusal::DeliveryEvidence)
                }
                KernelEventKind::ValueConsumed => {
                    remaining -= 1;
                    if remaining == 0 {
                        return Ok(true);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

#[cfg(feature = "playback-fixture")]
impl InstalledRemoteFragment {
    /// Observe the same consumption evidence used by the retained Cord driver
    /// while the caller advances the fixture sink.
    pub fn observe_fixture_ingress_delivery(
        &mut self,
        endpoint: RemoteEndpointId,
        sequence: u64,
        advance: impl FnOnce(&mut Self),
    ) -> Result<bool, MemberCordRefusal> {
        let evidence = self.retain_ingress_delivery_evidence(endpoint, sequence)?;
        if self.ingress_delivery_observed(&evidence)? {
            return Err(MemberCordRefusal::DeliveryEvidence);
        }
        advance(self);
        self.ingress_delivery_observed(&evidence)
    }
}
