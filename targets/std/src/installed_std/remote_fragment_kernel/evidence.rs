//! Borrow the authoritative identity and retained Signs without changing the Play.
use super::InstalledRemoteFragment;
use crate::remote_cord_sessions::member::MemberCordRefusal;
use conduit_kernel::{
    CordId, HostedSignLog, KernelEvent, KernelEventKind, RemoteEndpointId, RemoteLifecycleIdentity,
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

/// One accepted offer on the original kernel's ingress.
pub(crate) struct RemoteIngressDeliveryEvidence {
    pub(crate) sequence: u64,
    basis: IngressDeliveryBasis,
}

enum IngressDeliveryBasis {
    Ordered {
        endpoint: RemoteEndpointId,
        cord: CordId,
    },
    Observed {
        admitted: KernelEvent,
        queued_through_offer: u16,
    },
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
        if self
            .scheduler
            .ordered_ingress_delivered(endpoint, cord, sequence)
            .map_err(|_| MemberCordRefusal::DeliveryEvidence)?
            .is_some()
        {
            return Ok(RemoteIngressDeliveryEvidence {
                sequence,
                basis: IngressDeliveryBasis::Ordered { endpoint, cord },
            });
        }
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
            basis: IngressDeliveryBasis::Observed {
                admitted,
                queued_through_offer,
            },
        })
    }

    pub(crate) fn ingress_delivery_observed(
        &self,
        evidence: &RemoteIngressDeliveryEvidence,
    ) -> Result<bool, MemberCordRefusal> {
        let (admitted, queued_through_offer) = match evidence.basis {
            IngressDeliveryBasis::Ordered { endpoint, cord } => {
                return self
                    .scheduler
                    .ordered_ingress_delivered(endpoint, cord, evidence.sequence)
                    .map_err(|_| MemberCordRefusal::DeliveryEvidence)?
                    .ok_or(MemberCordRefusal::DeliveryEvidence);
            }
            IngressDeliveryBasis::Observed {
                admitted,
                queued_through_offer,
            } => (admitted, queued_through_offer),
        };
        let signs = self.kernel_signs();
        if signs.consumption_evidence_lost_after(admitted.sequence) {
            return Err(MemberCordRefusal::DeliveryEvidence);
        }
        let mut remaining = queued_through_offer;
        for event in signs
            .events()
            .filter(|event| event.sequence > admitted.sequence)
        {
            // A planned local input port has exactly one incoming Cord.
            if event.node != admitted.node || event.port != admitted.port {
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
