//! One exact input delivered by the same admitted Mask execution that rendered it.
use super::*;
use conduit_face::{FaceInteraction, MaskInteractionCorrelation, MaskShow};
use conduit_kernel::scheduler::{HostCallRequest, RemoteTerminalDisposition, SchedulerStatus};
use conduit_kernel::{BoundedValueRef, HostCallDisposition, HostCallOutcome, SignSink};

/// A finite session owns its pending Host Call and exact available Show. Consuming
/// operations prevent duplicate delivery; dropping a live session cancels its Play.
pub struct NativeMaskInteractionSession {
    pub(super) play: PreparedNativeMaskPlay,
    pub(super) request: HostCallRequest,
}

impl NativeMaskInteractionSession {
    pub fn show(&self) -> &MaskShow {
        &self.play.renderer.prepared_show
    }

    pub fn render_receipt(&self) -> &NativeMaskPlayReceipt {
        self.play
            .receipt
            .as_ref()
            .expect("rendered session retains its receipt")
    }

    /// Borrowed preflight preserves this fresh pending session when a delayed
    /// occurrence names an older Face or Show. Validation uses renderer custody.
    pub fn validate_interaction(
        &self,
        interaction: &FaceInteraction,
    ) -> Result<(), NativeMaskPlayError> {
        interaction
            .validate_against(&self.play.renderer.face, self.show())
            .map_err(NativeMaskPlayError::Interaction)
    }

    pub fn interact(
        mut self,
        interaction: FaceInteraction,
    ) -> Result<MaskInteractionCorrelation, NativeMaskPlayError> {
        self.deliver_interaction(interaction)
    }

    /// Finish the exact input without allocating the next invocation. The
    /// drained owner can only be rearmed at explicit admitted preparation.
    pub fn interact_retaining(
        mut self,
        interaction: FaceInteraction,
    ) -> Result<(MaskInteractionCorrelation, CompletedNativeMaskPlay), NativeMaskPlayError> {
        let correlation = self.deliver_interaction(interaction)?;
        Ok((correlation, CompletedNativeMaskPlay { play: self.play }))
    }

    fn deliver_interaction(
        &mut self,
        interaction: FaceInteraction,
    ) -> Result<MaskInteractionCorrelation, NativeMaskPlayError> {
        if self.play.read_only {
            return Err(NativeMaskPlayError::Shape);
        }
        self.validate_interaction(&interaction)?;
        let bytes = interaction.encode();
        if bytes.len() > self.play.interaction_fore.byte_capacity as usize
            || bytes.len() > INTERACTION_VALUE_BYTES
        {
            return Err(NativeMaskPlayError::Pressure);
        }
        let correlation = self
            .show()
            .correlate_interaction(interaction)
            .map_err(|_| NativeMaskPlayError::Face)?;
        let value = self
            .play
            .scheduler
            .store_host_value(&bytes)
            .map_err(|error| match error {
                conduit_kernel::scheduler::SchedulerError::Cancelled => {
                    NativeMaskPlayError::Cancelled
                }
                _ => NativeMaskPlayError::Pressure,
            })?;
        self.complete_input(Some(
            BoundedValueRef::new(value, bytes.len() as u32)
                .map_err(|_| NativeMaskPlayError::Value)?,
        ))?;
        self.finish(Some(&bytes))?;
        Ok(correlation)
    }

    /// Normal input exhaustion is distinct from cancelling the admitted Play.
    pub fn close_without_input(mut self) -> Result<NativeMaskPlayReceipt, NativeMaskPlayError> {
        self.complete_input(None)?;
        self.finish(None)?;
        let mut receipt = self
            .play
            .receipt
            .take()
            .ok_or(NativeMaskPlayError::Kernel)?;
        receipt.kernel_signs = self.play.scheduler.signs().len();
        Ok(receipt)
    }

    /// Explicit preparation only: transfer the complete drained Sign log and
    /// allocate its admitted successor before admitting another Show. Never call
    /// from a local input/animation batch. This is local custody transfer, not a
    /// durable-recording acknowledgement.
    #[cfg(test)]
    pub fn retire_retained(
        mut self,
    ) -> Result<(RetainedNativeMaskStorage, RetiredNativeMaskEvidence), NativeMaskPlayError> {
        self.complete_input(None)?;
        self.finish(None)?;
        CompletedNativeMaskPlay { play: self.play }.rearm_for_preparation()
    }

    /// Observe only after the old kernel invocation has drained. Borrow its
    /// exact renderer Face/Show so compositor retirement needs no Plan clone.
    pub(crate) fn retire_retained_with<R>(
        mut self,
        observe: impl FnOnce(&Face, &MaskShow) -> R,
    ) -> Result<(RetainedNativeMaskStorage, RetiredNativeMaskEvidence, R), NativeMaskPlayError>
    {
        self.complete_input(None)?;
        self.finish(None)?;
        CompletedNativeMaskPlay { play: self.play }.rearm_for_preparation_with(observe)
    }

    #[cfg(test)]
    pub fn cancel(self) -> Result<(), NativeMaskPlayError> {
        self.play.cancel()
    }

    fn complete_input(
        &mut self,
        output: Option<BoundedValueRef>,
    ) -> Result<(), NativeMaskPlayError> {
        self.play
            .scheduler
            .complete_host_call(
                self.request.node,
                self.request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output,
                    failure: None,
                },
            )
            .map_err(|_| NativeMaskPlayError::HostComplete)
    }

    fn finish(&mut self, expected: Option<&[u8]>) -> Result<(), NativeMaskPlayError> {
        let port = &self.play.interaction_fore;
        let mut observed = false;
        for _ in 0..64 {
            if self.play.scheduler.next_host_request().is_some() {
                return Err(NativeMaskPlayError::HostComplete);
            }
            if let Some(offer) = self
                .play
                .scheduler
                .remote_egress_offer(port.endpoint, port.cord)
                .map_err(|_| NativeMaskPlayError::ForeOutput)?
            {
                if observed
                    || Some(
                        self.play
                            .scheduler
                            .host_value(offer.value)
                            .map_err(|_| NativeMaskPlayError::Value)?,
                    ) != expected
                {
                    return Err(NativeMaskPlayError::ForeOutput);
                }
                self.play
                    .scheduler
                    .accept_output(port.endpoint, port.cord, offer.sequence)
                    .map_err(|_| NativeMaskPlayError::ForeOutput)?;
                observed = true;
            }
            let status = self
                .play
                .scheduler
                .step()
                .map_err(|_| NativeMaskPlayError::Kernel)?;
            if matches!(status, SchedulerStatus::Drained) {
                if observed != expected.is_some() {
                    return Err(NativeMaskPlayError::ForeOutput);
                }
                for boundary in [&self.play.show_fore, &self.play.interaction_fore] {
                    if self
                        .play
                        .scheduler
                        .remote_egress_terminal_disposition(boundary.endpoint, boundary.cord)
                        .map_err(|_| NativeMaskPlayError::ForeOutput)?
                        != Some(RemoteTerminalDisposition::NormalClose)
                    {
                        return Err(NativeMaskPlayError::ForeOutput);
                    }
                }
                self.play.retired = true;
                return Ok(());
            }
            if !matches!(status, SchedulerStatus::Progress { .. }) {
                return Err(NativeMaskPlayError::Kernel);
            }
        }
        Err(NativeMaskPlayError::Kernel)
    }
}

/// A drained invocation retains its funded kernel and evidence without preparing
/// a successor. Creating the next Sign log is an explicit preparation operation.
pub struct CompletedNativeMaskPlay {
    play: PreparedNativeMaskPlay,
}
impl CompletedNativeMaskPlay {
    #[cfg(test)]
    pub fn rearm_for_preparation(
        self,
    ) -> Result<(RetainedNativeMaskStorage, RetiredNativeMaskEvidence), NativeMaskPlayError> {
        self.rearm_for_preparation_with(|_, _| ())
            .map(|(storage, evidence, ())| (storage, evidence))
    }
    pub(crate) fn rearm_for_preparation_with<R>(
        mut self,
        observe: impl FnOnce(&Face, &MaskShow) -> R,
    ) -> Result<(RetainedNativeMaskStorage, RetiredNativeMaskEvidence, R), NativeMaskPlayError>
    {
        let mut receipt = self
            .play
            .receipt
            .take()
            .ok_or(NativeMaskPlayError::Kernel)?;
        receipt.kernel_signs = self.play.scheduler.signs().len();
        let mut storage = self.play.scheduler.take_storage()?;
        let retired = storage.rearm()?;
        let observation = observe(&self.play.renderer.face, &self.play.renderer.prepared_show);
        Ok((
            storage,
            RetiredNativeMaskEvidence {
                receipt,
                signs: retired.signs,
                decisions: retired.decisions,
                logical_invocations: retired.logical_invocations,
            },
            observation,
        ))
    }
}
