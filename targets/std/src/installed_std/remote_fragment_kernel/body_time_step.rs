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
        let mut attempted_node = None;
        self.scheduler
            .step_with_checkpoint(|node| {
                attempted_node = Some(node);
                true
            })
            .map_err(|error| {
                let placement =
                    attempted_node.and_then(|node| self.placements.get(usize::from(node.0)));
                match placement {
                    Some(gear) => format!(
                        "step remote std fragment at Gear {} ({}): {error:?}",
                        gear.gear_id.as_str(),
                        gear.kind_id.as_str()
                    ),
                    None => format!("step remote std fragment: {error:?}"),
                }
            })
    }
}
