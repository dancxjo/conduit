use super::InstalledRemoteFragment;
use conduit_kernel::scheduler::SchedulerStatus;

impl InstalledRemoteFragment {
    pub fn step(&mut self) -> Result<SchedulerStatus, String> {
        if self.body_time_required {
            return Err(
                "BodyTime-qualified remote fragment requires clock-checked stepping".into(),
            );
        }
        self.step_kernel()
    }

    pub(crate) fn drained_for_member_terminal(&self) -> Result<bool, String> {
        self.scheduler
            .observed_drain()
            .map(|status| status == Some(SchedulerStatus::Drained))
            .map_err(|error| format!("observe member kernel drain: {error:?}"))
    }

    pub(crate) fn require_body_time(&mut self) {
        self.body_time_required = true;
    }

    pub(crate) fn step_body_time_admitted(&mut self) -> Result<SchedulerStatus, String> {
        if !self.body_time_required {
            return Err("remote fragment has no BodyTime admission".into());
        }
        self.step_kernel()
    }

    fn step_kernel(&mut self) -> Result<SchedulerStatus, String> {
        self.scheduler.step().map_err(|error| {
            let placement = super::super::fusion::step_failure_node(&error, &self.scheduler)
                .and_then(|node| self.lowered.identity.placement_for_node(node));
            let gear = placement.and_then(|id| {
                self.provider_placements()
                    .iter()
                    .find(|gear| &gear.placement_id == id)
            });
            match (placement, gear) {
                (Some(placement), Some(gear)) => format!(
                    "step remote std fragment: {error:?}; placement={}; logical-gear={}; kind={}",
                    placement.as_str(),
                    gear.gear_id.as_str(),
                    gear.kind_id.as_str(),
                ),
                (Some(placement), None) => {
                    format!(
                        "step remote std fragment: {error:?}; placement={}",
                        placement.as_str()
                    )
                }
                (None, _) => format!("step remote std fragment: {error:?}"),
            }
        })
    }
}
