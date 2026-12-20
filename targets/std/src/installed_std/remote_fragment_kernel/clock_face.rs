//! Keep one committed resident clock contribution in its admitted member.
use super::*;
use crate::{
    body_execution::{
        face_contribution::FaceContributionContext, BodyFaceContributionObserver,
        CommittedFaceContribution, FaceContributionRefusal, ReturnedFaceContribution,
    },
    kernel_preparation::ImageMemoryLease,
};
use conduit_body::{BodyPlan, PreparedBodyFragment, Wake};
use conduit_core::PlannedGear;
use conduit_kernel::HostCallId;
use conduit_std_offers::{AMBIENT_CLOCK_FACE_IMPLEMENTATION, AMBIENT_HOME_FACE_IMPLEMENTATION};

pub(super) struct MemberClockFace {
    route: super::super::face_contribution_route::InstalledFaceRoute,
    observed: ClockContributionSlot,
}

#[derive(Default)]
struct ClockContributionSlot(Option<CommittedFaceContribution>);

impl BodyFaceContributionObserver for ClockContributionSlot {
    fn contribute(
        &mut self,
        contribution: CommittedFaceContribution,
    ) -> Result<(), ReturnedFaceContribution> {
        if self.0.is_some() {
            return Err(ReturnedFaceContribution {
                contribution,
                refusal: FaceContributionRefusal::Pressure,
            });
        }
        self.0 = Some(contribution);
        Ok(())
    }
}

fn selected_clock(fragment: &PlanFragment) -> Result<Option<&PlannedGear>, String> {
    let mut candidates = fragment.placements.iter().filter(|placement| {
        matches!(
            placement.implementation_id.as_str(),
            AMBIENT_CLOCK_FACE_IMPLEMENTATION | AMBIENT_HOME_FACE_IMPLEMENTATION
        )
    });
    let clock = candidates.next();
    if candidates.next().is_some() {
        return Err("member fragment requires one selected resident clock projector".into());
    }
    Ok(clock)
}

fn resident_plot<'a>(
    plan: &'a BodyPlan,
    fragment: &PlanFragment,
) -> Result<&'a conduit_body::BodyPlotPlan, String> {
    plan.plots
        .iter()
        .find(|plot| {
            plot.plan.plan_id == fragment.plan_id && plot.plan.fragments.contains(fragment)
        })
        .ok_or_else(|| "member clock projector is not in a selected resident Plot".into())
}

impl InstalledRemoteFragment {
    pub(crate) fn member_clock_face_backing_bytes(
        scope: PreparedBodyFragment<'_>,
    ) -> Result<usize, String> {
        let fragment = scope.fragment();
        let Some(placement) = selected_clock(fragment)? else {
            return Ok(0);
        };
        let plot = resident_plot(scope.plan(), fragment)?;
        super::super::face_contribution_route::InstalledFaceRoute::preparation_backing_bound(
            scope.plan(),
            plot,
            fragment,
            placement,
        )?
        .checked_add(core::mem::size_of::<ClockContributionSlot>())
        .ok_or_else(|| "member clock contribution backing overflow".into())
    }

    pub(crate) fn bind_member_clock_face(
        &mut self,
        wake: &Wake,
        scope: PreparedBodyFragment<'_>,
        host: &HostAdvertisement,
        memory: Option<&ImageMemoryLease>,
    ) -> Result<(), String> {
        let Some(placement) = selected_clock(scope.fragment())? else {
            return Ok(());
        };
        let memory = memory.ok_or("member clock projector requires funded preparation")?;
        if self.clock_face.is_some() {
            return Err("member clock projector is already bound".into());
        }
        let partition = &self.lowered.identity;
        let node = partition
            .node_for_placement(&placement.placement_id)
            .ok_or("member clock has no matching lowered node")?;
        let call = self
            .lowered
            .host_calls
            .iter()
            .find(|call| call.node == node && call.call == HostCallId(0))
            .ok_or("member clock has no lowered projection call")?;
        let back = self
            .scheduler
            .drivers()
            .get(usize::from(node.0))
            .ok_or("member clock has no selected Back")?;
        let mut route = super::super::face_contribution_route::InstalledFaceRoute::prepare(
            FaceContributionContext {
                wake,
                plan: scope.plan(),
                play: scope.play(),
                host,
                partition,
                node,
                call: call.call,
                contract: &call.contract_id,
            },
            placement,
            back,
        )?;
        route.attach_image_memory(memory);
        self.clock_face = Some(Box::new(MemberClockFace {
            route,
            observed: ClockContributionSlot::default(),
        }));
        Ok(())
    }

    pub(crate) fn dispatch_member_clock_face(
        &mut self,
        request: HostCallRequest,
    ) -> Result<bool, String> {
        let Some(clock) = self
            .clock_face
            .as_mut()
            .filter(|clock| clock.route.handles(request))
        else {
            return Ok(false);
        };
        clock.route.dispatch(&mut self.scheduler, request)?;
        Ok(true)
    }

    pub(crate) fn poll_member_clock_face(&mut self) -> Result<bool, String> {
        let Some(clock) = self.clock_face.as_mut() else {
            return Ok(false);
        };
        clock.route.poll(&mut self.scheduler, &mut clock.observed)
    }

    /// Transfer only the retained observation committed by the selected projector.
    pub fn take_member_clock_face(&mut self) -> Option<CommittedFaceContribution> {
        let contribution = self.clock_face.as_mut()?.observed.0.take()?;
        (!contribution.scope().is_retired()).then_some(contribution)
    }
}
