//! Check the staged workset against the installed owner's IMAGE.
use super::{CohortSelection, Owner};
use crate::durable_host::owner::controller::continuing::patchbay_receiver;
use crate::durable_host::owner::retained_source::RetainedPlotSource;
use conduit_body::{BodyLifecycleSession, BodyWorkset};
use conduit_std_host::{body_execution::BodyRunRequest, RunControl};

impl Owner {
    pub(in crate::durable_host::owner) fn preflight_cohort_workset(
        &self,
        workset: &BodyWorkset,
        sources: &[RetainedPlotSource],
        cohort: &CohortSelection,
        staged: &BodyLifecycleSession,
    ) -> Result<(), String> {
        let partitions = self.prepare_cohort_workset(workset, sources, cohort)?;
        let mut staged = staged.clone();
        let host = self.host.advertisement();
        match &cohort.body_time {
            Some(requirement) => staged.propose_with_body_time(
                partitions,
                requirement.clone(),
                &host.host_id,
                &host.boot_id,
            ),
            None => staged.propose(partitions, &host.host_id, &host.boot_id),
        }
        .map_err(super::debug)?;
        let realization = staged
            .realization()
            .ok_or("cohort preflight has no sealed Plan")?;
        let control = RunControl::default();
        let play = self
            .host
            .prospective_body_play(&realization.wake, &realization.plan)?;
        let patchbay = if self.host.image_identity().is_some()
            && realization.plan.body_time_requirement.is_none()
            && realization.plan.plots.iter().any(|plot| {
                matches!(
                    plot.plan.fragments.as_slice(), [fragment] if fragment.host_id == host.host_id
                )
            }) {
            patchbay_receiver::prepare(
                &self.host,
                &realization.plan,
                &play,
                sources,
                control.clone(),
            )?
        } else {
            None
        };
        self.host.preflight_cohort_owner_plan(
            &BodyRunRequest {
                wake: &realization.wake,
                plan: &realization.plan,
                control: &control,
                keyboard: None,
            },
            patchbay
                .as_ref()
                .map(patchbay_receiver::PreparedPatchbay::queue),
        )
    }
}
