//! Read-only evidence for a single installed numerical Each. One writer
//! transfers a prepared buffer only when the kernel commits its output.
use super::*;
use conduit_kernel::scheduler::prepared_session::ReusableStepBack;
use std::sync::{Arc, OnceLock};

#[derive(Clone)]
pub struct ProjectionFrames(Arc<Slots>);
struct Slots {
    plan: PlanId,
    claimed: OnceLock<()>,
    committed: Vec<OnceLock<Vec<u8>>>,
}
impl std::fmt::Debug for ProjectionFrames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionFrames")
            .field("capacity", &self.0.committed.len())
            .finish_non_exhaustive()
    }
}
impl ProjectionFrames {
    pub(crate) fn prepare(plan: &Plan) -> Result<Self, String> {
        let [PlannedActivationEntry::Unary(each)] = plan.activations.as_slice() else {
            return Err("projection capture requires one exact Each".into());
        };
        crate::flow_activation::validate_near_each(plan, each)?;
        Ok(Self(Arc::new(Slots {
            plan: plan.plan_id.clone(),
            claimed: OnceLock::new(),
            committed: (0..each.limits.maximum_items)
                .map(|_| OnceLock::new())
                .collect(),
        })))
    }
    pub(crate) fn matches(&self, id: &PlanId) -> bool {
        &self.0.plan == id
    }
    /// Child commit precedes downstream acceptance. Only publish a frame
    /// together with a matching accepted output and child Play receipt.
    pub fn committed(&self, invocation: u16) -> Option<&[u8]> {
        self.0
            .committed
            .get(usize::from(invocation))?
            .get()
            .map(Vec::as_slice)
    }
}

pub(crate) struct ObservedNear {
    inner: NearQuantityBack,
    frames: ProjectionFrames,
    buffers: Vec<Vec<u8>>,
    index: usize,
}
impl ObservedNear {
    pub(crate) fn prepare(
        inner: NearQuantityBack,
        frames: ProjectionFrames,
    ) -> Result<Self, String> {
        let mut buffers = Vec::with_capacity(frames.0.committed.len());
        for _ in 0..frames.0.committed.len() {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(NumericalProjectionReplay::MAX_BYTES)
                .map_err(|_| "projection frame reservation failed")?;
            bytes.resize(NumericalProjectionReplay::MAX_BYTES, 0);
            buffers.push(bytes);
        }
        frames
            .0
            .claimed
            .set(())
            .map_err(|_| "projection writer already bound")?;
        Ok(Self {
            inner,
            frames,
            buffers,
            index: 0,
        })
    }
}
impl<const P: usize> StepBack<P> for ObservedNear {
    fn step(&mut self, io: &mut StepIo<P>, bytes: &StepInputBytes<'_, P>) -> StepOutcome {
        if self.index == self.buffers.len() && !self.inner.complete {
            return fail(NearRefusal::Extent);
        }
        self.inner
            .step_inner(io, bytes, self.buffers.get_mut(self.index))
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        <NearQuantityBack as StepBack<P>>::prepared_output(&self.inner, port)
    }
    fn step_committed(&mut self) {
        if self.inner.staged {
            let bytes = std::mem::take(&mut self.buffers[self.index]);
            // Unique writer, monotone index and empty slots admitted before Play.
            assert!(self.frames.0.committed[self.index].set(bytes).is_ok());
            self.index += 1;
        }
        <NearQuantityBack as StepBack<P>>::step_committed(&mut self.inner);
    }
    fn cancel(&mut self) {
        <NearQuantityBack as StepBack<P>>::cancel(&mut self.inner);
    }
}
impl<const P: usize> ReusableStepBack<P> for ObservedNear {
    type Next = ();
    fn preflight_next(&self, next: &(), values: &dyn conduit_kernel::ValueStorage) -> bool {
        self.index < self.buffers.len()
            && <NearQuantityBack as ReusableStepBack<P>>::preflight_next(&self.inner, next, values)
    }
    fn begin_next(&mut self, next: ()) {
        <NearQuantityBack as ReusableStepBack<P>>::begin_next(&mut self.inner, next);
    }
}

#[cfg(test)]
impl ProjectionFrames {
    pub(super) fn fixture() -> Self {
        Self(Arc::new(Slots {
            plan: PlanId::from("test"),
            claimed: OnceLock::new(),
            committed: (0..2).map(|_| OnceLock::new()).collect(),
        }))
    }
}
