//! Advance the selected cohort without inventing retries or terminal evidence.
use super::*;
use std::time::{Duration, Instant};

const MEMBER_ROUND_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Clone, Copy)]
enum Phase {
    Prepared,
    CordStartup,
    Execution,
    Terminal,
    Released,
    Uncertain,
}

pub(super) struct FragmentRun {
    phase: Phase,
    deadline: Instant,
    stop_at: Instant,
    next_round: Instant,
    next_cord: usize,
}

impl FragmentRun {
    pub(super) fn new(maximum_millis: u64) -> Result<Self, String> {
        let now = Instant::now();
        let budget = Duration::from_millis(maximum_millis);
        let deadline = now
            .checked_add(budget)
            .ok_or("member cohort deadline overflow")?;
        Ok(Self {
            phase: Phase::Prepared,
            deadline,
            stop_at: deadline - (budget / 10).min(Duration::from_secs(1)),
            next_round: now,
            next_cord: 0,
        })
    }

    pub(super) fn deadline(&self) -> Instant {
        self.deadline
    }

    fn stop_window_open(&self, now: Instant) -> bool {
        self.stop_at <= now && now < self.deadline
    }

    fn ready_at(&self, now: Instant) -> Result<Option<Instant>, String> {
        if now >= self.deadline {
            return Err("member cohort deadline expired with original custody retained".into());
        }
        Ok((now < self.next_round).then_some(self.next_round.min(self.deadline)))
    }
}

pub(in crate::durable_host::owner::controller::startup_member) enum FragmentCohortRunTurn {
    PreparedCord,
    Started,
    StartingCords,
    Running(FragmentRunProgress),
    Waiting { until: Instant },
    Released,
}

impl Owner {
    /// Send one authenticated Drive on each established carrier before waiting
    /// for replies. Once sent, settle each successful write even if another
    /// member refused or its reply became uncertain.
    fn drive_fragment_cohort(
        &self,
        cohort: &mut FragmentMemberCohort,
    ) -> Result<FragmentRunProgress, String> {
        use super::super::carrier::DriveReply;

        cohort.terminal_round = None;
        cohort.drive_refused = false;
        self.require_committed_fragment_cohort(cohort)?;
        let deadline = cohort.run.deadline();
        let mut sent = 0;
        let mut unknown = None;
        let mut refusal = None;
        for member in &mut cohort.prepared {
            match member
                .carrier
                .send_drive_fragments(&member.receipt, deadline)
            {
                Ok(()) => sent += 1,
                Err(failure) => {
                    unknown = Some(failure);
                    break;
                }
            }
        }
        let mut result = FragmentRunProgress {
            progressed: false,
            kernels_drained: true,
            cords_terminal: true,
            pressured: false,
        };
        for member in &mut cohort.prepared[..sent] {
            match member.carrier.receive_fragment_progress(&member.receipt) {
                Ok(DriveReply::Progress(progress)) => {
                    result.progressed |= progress.progressed;
                    result.kernels_drained &= progress.kernels_drained;
                    result.cords_terminal &= progress.cords_terminal;
                    result.pressured |= progress.pressured;
                }
                Ok(DriveReply::Refused(code)) => {
                    refusal.get_or_insert(code);
                }
                Err(failure) => {
                    unknown.get_or_insert(failure);
                }
            }
        }
        // A typed refusal permits operator cleanup only after every sent
        // request has a known reply. Unknown custody takes precedence.
        if let Some(failure) = unknown {
            return Err(failure);
        }
        if let Some(code) = refusal {
            cohort.drive_refused = true;
            return Err(format!("member refused to drive fragments: {code}"));
        }
        if result.kernels_drained && result.cords_terminal && !result.pressured {
            cohort.terminal_round = Some(result);
        }
        Ok(result)
    }

    /// Complete at most one authenticated round. The caller owns the original
    /// cohort across refusal, stop, timeout and every uncertain response.
    pub(in crate::durable_host::owner::controller::startup_member) fn advance_fragment_cohort_run(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        control: &conduit_std_host::RunControl,
    ) -> Result<FragmentCohortRunTurn, String> {
        use FragmentCohortRunTurn as Turn;
        let phase = cohort.run.phase;
        match phase {
            Phase::Released => return Ok(Turn::Released),
            Phase::Uncertain => {
                return Err("member cohort outcome is uncertain; original custody retained".into())
            }
            _ => {}
        }
        if control.stop_requested() {
            return Err("member cohort stop requested; original custody retained".into());
        }
        let now = Instant::now();
        if cohort.run.stop_window_open(now) {
            match phase {
                Phase::Prepared => {
                    return Err("member cohort reached the stop window before Commit; original preparation custody retained".into());
                }
                Phase::CordStartup | Phase::Execution => {
                    cohort.run.phase = Phase::Uncertain;
                    if self.cancel_at_fragment_deadline(root, cohort)? {
                        cohort.run.phase = Phase::Released;
                        return Ok(Turn::Released);
                    }
                    return Err("member deadline release is unconfirmed".into());
                }
                _ => {}
            }
        }
        if let Some(until) = cohort.run.ready_at(now)? {
            return Ok(Turn::Waiting { until });
        }

        // A refused or lost reply does not authorize repeating an effect.
        cohort.run.phase = Phase::Uncertain;
        let (next, turn) = match phase {
            Phase::Prepared => {
                if self.prepare_next_fragment_cohort_cord(cohort, cohort.run.next_cord)? {
                    cohort.run.next_cord += 1;
                    (Phase::Prepared, Turn::PreparedCord)
                } else {
                    self.commit_fragment_member_cohort(root, cohort)?;
                    (Phase::CordStartup, Turn::Started)
                }
            }
            Phase::CordStartup => {
                let ready = self.advance_fragment_cohort_cords(cohort)?;
                (
                    if ready {
                        Phase::Execution
                    } else {
                        Phase::CordStartup
                    },
                    Turn::StartingCords,
                )
            }
            Phase::Execution => {
                let progress = self.drive_fragment_cohort(cohort)?;
                let next = if cohort.terminal_round.is_some() {
                    Phase::Terminal
                } else {
                    Phase::Execution
                };
                (next, Turn::Running(progress))
            }
            Phase::Terminal => {
                if !self.finish_fragment_cohort(root, cohort)? {
                    return Err("member cohort release is unconfirmed".into());
                }
                (Phase::Released, Turn::Released)
            }
            Phase::Released | Phase::Uncertain => unreachable!("phase handled before dispatch"),
        };
        cohort.run.phase = next;
        cohort.run.next_round = Instant::now()
            .checked_add(MEMBER_ROUND_INTERVAL)
            .ok_or("member cohort round deadline overflow")?;
        Ok(turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposed_member_run_has_one_absolute_deadline_and_never_replenishes_it() {
        let mut run = FragmentRun::new(100).unwrap();
        let start = run.next_round;
        let later = start + Duration::from_millis(5);
        run.next_round = start + MEMBER_ROUND_INTERVAL;
        assert_eq!(run.ready_at(later).unwrap(), Some(run.next_round));
        assert_eq!(run.ready_at(run.next_round).unwrap(), None);
        assert_eq!(run.deadline - run.stop_at, Duration::from_millis(10));
        assert!(!run.stop_window_open(run.stop_at - Duration::from_nanos(1)));
        assert!(run.stop_window_open(run.stop_at));
        assert!(!run.stop_window_open(run.deadline));
        assert!(run.ready_at(run.deadline).is_err());
    }
}
