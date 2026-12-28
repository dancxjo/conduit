//! The original Host owns the Face slot and all visible effects. The pinned
//! client owns only a kernel request. Stage at most one request per expected
//! sink, then service in the installed StructuredFaceHost projection order,
//! irrespective of which transform produced its Value first.
use super::super::structured_face_host::StructuredFaceHost;
use super::*;
use crate::kernel_preparation::{
    PresentationClient, RegionPresentation, RegionWorkerError as Error,
};
use conduit_kernel::{scheduler::HostCallRequest, NodeId};
use conduit_plan_lowering::execution_regions::{ExecutionRegionLimits, PreparedExecutionRegions};
pub(super) const SLOTS: usize = 2;
struct Slot {
    node: NodeId,
    request: Option<HostCallRequest>,
    input: Box<[u8]>,
}
#[derive(Default)]
pub(super) struct Owner {
    pub(super) host: Option<StructuredFaceHost>,
    slots: Vec<Slot>,
    scratch: Box<[u8]>,
    committed: usize,
}
impl Owner {
    pub(super) fn received_request(&self) -> bool {
        self.slots.iter().any(|slot| slot.request.is_some())
    }
    pub(super) fn acknowledged(&self) -> usize {
        self.committed
    }
    pub(super) fn requests(&self) -> impl Iterator<Item = HostCallRequest> + '_ {
        self.slots[..self.committed]
            .iter()
            .filter_map(|s| s.request)
    }
    pub(super) fn complete(&self) -> bool {
        self.committed == self.slots.len()
    }
}
impl RegionPresentation for Owner {
    fn prepare(&mut self, plan: &Plan, service: RegionServiceConfig) -> Result<usize, String> {
        if self.host.is_some() || service.transfer_bytes < CORD_BYTES {
            return Err("requires an unused Face owner and a full Value mailbox".into());
        }
        let [part] = plan.fragments.as_slice() else {
            return Err("Face owner requires one local fragment".into());
        };
        // Lower only against the actual initialized service. Never infer
        // capacity from an incoming Plan or the number of Face slots.
        if !(1..=4).contains(&service.lanes)
            || part.execution_regions.len() != usize::from(service.lanes)
        {
            return Err("presentation requires the exact worker cohort".into());
        }
        let prepared = PreparedExecutionRegions::prepare(
            plan,
            &part.fragment_id,
            ExecutionRegionLimits {
                maximum_regions: usize::from(service.lanes),
                maximum_lanes: u32::from(service.lanes),
                maximum_nodes: 12,
                maximum_cords: 8,
            },
        )
        .map_err(|e| format!("presentation identity: {e:?}"))?;
        let identity = &prepared.lowered().identity;
        self.slots = Vec::with_capacity(SLOTS);
        for p in part.placements.iter().filter(|p| !p.host_calls.is_empty()) {
            if self.slots.len() >= SLOTS
                || !part.execution_regions[0]
                    .admitted_placements
                    .contains(&p.placement_id)
                || !p.is_local_presentation_sink()
                || p.implementation_id.as_str()
                    != conduit_std_offers::STRUCTURED_FACE_STD_IMPLEMENTATION
                || p.host_calls[0]
                    != present_host_call_requirement(
                        kind_id(conduit_semantic_catalog::STRUCTURED_FACE_TARGET),
                        MAXIMUM_STRUCTURED_CANONICAL_BYTES as u32,
                    )
            {
                return Err("unfunded or foreign structured presentation".into());
            }
            let node = identity
                .node_for_placement(&p.placement_id)
                .ok_or("missing Face client")?;
            self.slots.push(Slot {
                node,
                request: None,
                input: vec![0; CORD_BYTES as usize].into_boxed_slice(),
            });
        }
        if self.slots.is_empty() {
            return Err("missing Face sink".into());
        }
        let host = StructuredFaceHost::prepare(part, identity)?;
        self.scratch = vec![0; CORD_BYTES as usize].into_boxed_slice();
        let bytes = std::mem::size_of::<Self>()
            + host.backing_bytes()
            + self.scratch.len()
            + self.slots.capacity() * std::mem::size_of::<Slot>()
            + self.slots.iter().map(|s| s.input.len()).sum::<usize>();
        self.host = Some(host);
        Ok(bytes)
    }
    fn service(&mut self, receiver: &mut dyn PresentationClient) -> Result<(), Error> {
        if self.complete() {
            return Ok(());
        }
        #[cfg(test)]
        let pending = if SHORT.get() {
            match receiver.take(&mut []) {
                Ok(None) => None,
                Err(Error::BufferTooSmall) => receiver.take(&mut self.scratch)?,
                other => panic!("unexpected short presentation reply: {other:?}"),
            }
        } else {
            receiver.take(&mut self.scratch)?
        };
        #[cfg(not(test))]
        let pending = receiver.take(&mut self.scratch)?;
        if let Some(r) = pending {
            let slot = self
                .slots
                .iter_mut()
                .find(|s| s.node == r.node)
                .ok_or(Error::UnexpectedReply)?;
            let size = r.input.value.byte_len as usize;
            if slot.request.is_some()
                || r.call != conduit_kernel::HostCallId(0)
                || r.request != conduit_kernel::RequestId(0)
                || r.input.admitted_bytes as usize != MAXIMUM_STRUCTURED_CANONICAL_BYTES
                || size > slot.input.len()
            {
                return Err(Error::UnexpectedReply);
            }
            slot.input[..size].copy_from_slice(&self.scratch[..size]);
            slot.request = Some(r);
        }
        // One Host Call per controller sweep. Later calls retain their
        // original worker Value until their own acknowledgement.
        let slot = &self.slots[self.committed];
        if let Some(r) = slot.request {
            self.host
                .as_mut()
                .ok_or(Error::NotInstalled)?
                .capture(r, &slot.input[..r.input.value.byte_len as usize])
                .map_err(|_| Error::UnexpectedReply)?;
            #[cfg(test)]
            if FAIL_ACK_AT.get() == Some(self.committed) {
                FAIL_ACK_AT.set(None);
                return Err(Error::Stopped);
            }
            receiver.complete(r)?;
            self.committed += 1;
            #[cfg(test)]
            if let Some((control, id)) = STOP_AFTER_FIRST.take() {
                control.request_stop(id).unwrap();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
std::thread_local! {
    pub(super) static SHORT:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    pub(super) static STOP_AFTER_FIRST:std::cell::Cell<Option<(RunControl,crate::RunControlRequestId)>>=const{std::cell::Cell::new(None)};
    static FAIL_ACK_AT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[test]
fn interrupted_second_ack_keeps_only_the_first_presentation_and_fails_the_play() {
    let source = include_str!("../../../../../semantics/ai/examples/spectra.conduit");
    let mut owner = InstalledNumericValues::local(RegionServiceConfig::new(2)).unwrap();
    for policy in [
        NumericValuePolicy::MinimumBacking,
        NumericValuePolicy::BalanceIndependentTransforms,
    ] {
        FAIL_ACK_AT.set(Some(1));
        let Err(NumericRunError::AfterPresentation(partial)) =
            owner.run(source, "spectra", policy, &RunControl::default())
        else {
            panic!("lost acknowledged presentation or returned success")
        };
        assert_eq!(FAIL_ACK_AT.get(), None);
        assert_eq!(
            partial.report.outcome,
            RegionRunOutcome::WorkerFailure(Error::Stopped)
        );
        assert!(partial.results.is_empty());
        let [first, failed] = partial.observations.as_slice() else {
            panic!("unconfirmed Face or missing failure")
        };
        assert!(matches!(&first.kind,ObservationKind::ValuePresented{label,..} if label=="First"));
        assert!(matches!(
            failed.kind,
            ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Failed {
                    reason: FailureReason::RequiredBranchFailed
                }
            }
        ));
        let play = partial.report.retirement.active_play.as_ref().unwrap();
        assert_eq!(first.active_play_id.as_ref(), Some(&play.active_play_id));
        assert_eq!(failed.active_play_id, first.active_play_id);
        assert_eq!(partial.sign_identities.len(), 2);
        let fresh = owner
            .run(source, "spectra", policy, &RunControl::default())
            .unwrap();
        assert_eq!(fresh.report.outcome, RegionRunOutcome::Drained);
        assert_eq!(fresh.observations.len(), 5);
        assert_ne!(fresh.observations[0].active_play_id, first.active_play_id);
        assert_eq!(
            fresh.sign_identities[0].sequence,
            partial.sign_identities[1].sequence + 1
        );
    }
}
