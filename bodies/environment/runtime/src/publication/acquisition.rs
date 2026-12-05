//! Match the sequential appliance's committed publications to completed pulse calls.
use super::{PublicationChannel, PublicationSnapshot};
use conduit_kernel::{NodeId, RequestId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcquisitionRefusal {
    WrongNode,
    PendingCapture,
    MissingCapture,
    Sequence,
    Disposition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Capture {
    request: RequestId,
    sampled_at_boot_ms: Option<u64>,
}

/// A publication paired with the acquisition that produced its committed value.
#[derive(Debug, PartialEq, Eq)]
pub struct CommittedAcquisition<'a> {
    capture: Capture,
    publication: &'a PublicationSnapshot<'a>,
}

impl<'a> CommittedAcquisition<'a> {
    pub const fn publication(&self) -> &'a PublicationSnapshot<'a> {
        self.publication
    }

    pub const fn request(&self) -> RequestId {
        self.capture.request
    }

    pub const fn sampled_at_boot_ms(&self) -> Option<u64> {
        self.capture.sampled_at_boot_ms
    }
}

/// One slot for a Plan whose sampler commits before requesting another capture.
pub struct PublicationAcquisition {
    pulse_node: NodeId,
    pending: Option<Capture>,
    committed: u64,
}

impl PublicationAcquisition {
    pub const fn prepare(pulse_node: NodeId) -> Self {
        Self {
            pulse_node,
            pending: None,
            committed: 0,
        }
    }

    pub const fn committed(&self) -> u64 {
        self.committed
    }

    pub const fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Register a pulse call only after the kernel accepts its completion.
    pub fn complete_capture(
        &mut self,
        node: NodeId,
        request: RequestId,
        sampled_at_boot_ms: Option<u64>,
    ) -> Result<(), AcquisitionRefusal> {
        if node != self.pulse_node {
            return Err(AcquisitionRefusal::WrongNode);
        }
        if self.has_pending() {
            return Err(AcquisitionRefusal::PendingCapture);
        }
        self.pending = Some(Capture {
            request,
            sampled_at_boot_ms,
        });
        Ok(())
    }

    pub fn commit<'a>(
        &mut self,
        publication: &'a PublicationSnapshot<'a>,
    ) -> Result<CommittedAcquisition<'a>, AcquisitionRefusal> {
        if self.committed.checked_add(1) != Some(publication.sequence) {
            return Err(AcquisitionRefusal::Sequence);
        }
        let capture = self.pending.ok_or(AcquisitionRefusal::MissingCapture)?;
        if capture.sampled_at_boot_ms.is_none()
            != (publication.channel == PublicationChannel::GeometryRefusal)
        {
            return Err(AcquisitionRefusal::Disposition);
        }
        self.pending = None;
        self.committed = publication.sequence;
        Ok(CommittedAcquisition {
            capture,
            publication,
        })
    }
}
