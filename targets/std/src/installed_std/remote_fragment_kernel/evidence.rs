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
    pub(crate) fn retire_confirmed_egress_signs(
        &mut self,
        endpoint: RemoteEndpointId,
        sequence: u64,
    ) -> Result<(), MemberCordRefusal> {
        let cord = self
            .endpoint_cord(endpoint, RemoteCordDirection::Egress)
            .map_err(MemberCordRefusal::Kernel)?;
        self.scheduler
            .retire_confirmed_egress_signs(endpoint, cord, sequence)
            .map(|_| ())
            .map_err(|error| {
                MemberCordRefusal::Kernel(format!("retire confirmed egress Signs: {error:?}"))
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
    pub(crate) fn retire_confirmed_ingress_signs(
        &mut self,
        endpoint: RemoteEndpointId,
        sequence: u64,
    ) -> Result<(), MemberCordRefusal> {
        let cord = self
            .endpoint_cord(endpoint, RemoteCordDirection::Ingress)
            .map_err(MemberCordRefusal::Kernel)?;
        self.scheduler
            .retire_confirmed_ingress_signs(endpoint, cord, sequence)
            .map(|_| ())
            .map_err(|error| {
                MemberCordRefusal::Kernel(format!("retire confirmed ingress Signs: {error:?}"))
            })
    }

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
            .ok_or_else(|| MemberCordRefusal::Kernel(format!(
                "ingress admission Sign missing for endpoint {endpoint:?}, Cord {cord:?}, sequence {sequence}"
            )))?;
        let (queued_through_offer, _) = self
            .scheduler
            .cord_usage(cord)
            .map_err(|error| MemberCordRefusal::Kernel(format!(
                "ingress queue unavailable for endpoint {endpoint:?}, Cord {cord:?}, sequence {sequence}: {error:?}"
            )))?;
        if queued_through_offer == 0 {
            return Err(MemberCordRefusal::Kernel(format!(
                "ingress queue empty after admission for endpoint {endpoint:?}, Cord {cord:?}, sequence {sequence}"
            )));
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
        if signs.consumption_evidence_lost_after(evidence.admitted.sequence) {
            return Err(MemberCordRefusal::Kernel(format!(
                "ingress consumption evidence evicted after Sign {} for sequence {}",
                evidence.admitted.sequence, evidence.sequence
            )));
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
                    return Err(MemberCordRefusal::Kernel(format!(
                        "later ingress admission at the same port before delivery for sequence {}",
                        evidence.sequence
                    )))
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
