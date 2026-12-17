//! Advance the selected cohort without inventing retries or terminal evidence.
use super::*;
use std::time::{Duration, Instant};

const MEMBER_ROUND_INTERVAL: Duration = Duration::from_millis(25);
const EXECUTION_SLICE: Duration = Duration::from_millis(5);
const MAXIMUM_EXECUTION_ROUNDS: usize = 8;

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
    /// Advance startup and terminal control one round at a time. Running
    /// owner-participating cohorts may service several ready rounds before
    /// yielding. The caller retains the original cohort across uncertain replies.
    pub(in crate::durable_host::owner::controller::startup_member) fn advance_fragment_cohort_run(
        &mut self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        control: &conduit_std_host::RunControl,
    ) -> Result<FragmentCohortRunTurn, String> {
        use FragmentCohortRunTurn as Turn;
        let phase = cohort.run.phase;
        let owner_participates = cohort.local.is_some() || cohort.resident.is_some();
        match phase {
            Phase::Released => return Ok(Turn::Released),
            Phase::Uncertain => {
                return Err("member cohort outcome is uncertain; original custody retained".into())
            }
            _ => {}
        }
        if control.stop_requested() && !matches!(phase, Phase::Terminal) {
            // Commit was acknowledged before either phase. Settle any
            // outstanding Drive before sending the original Play's Cancel.
            cohort.can_cancel_committed = matches!(phase, Phase::CordStartup | Phase::Execution);
            return Err("member cohort stop requested; original custody retained".into());
        }
        let now = Instant::now();
        if cohort.run.stop_window_open(now) {
            match phase {
                Phase::Prepared => {
                    return Err("member cohort reached the stop window before Commit; original preparation custody retained".into());
                }
                Phase::CordStartup | Phase::Execution => {
                    if now >= cohort.run.deadline() {
                        cohort.run.phase = Phase::Uncertain;
                        return Err(
                            "member cohort deadline expired before confirmed release".into()
                        );
                    }
                    if !self.settle_cohort_before_cancel(cohort)? {
                        return Ok(Turn::Waiting { until: now });
                    }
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
                if self.prepare_next_fragment_cohort_cord(root, cohort, cohort.run.next_cord)? {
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
                let progress = if owner_participates {
                    let slice_end = (now + EXECUTION_SLICE).min(cohort.run.stop_at);
                    drive_ready_rounds(
                        || Instant::now() < slice_end && !control.stop_requested(),
                        || self.drive_fragment_cohort(cohort, control),
                    )?
                } else {
                    self.drive_fragment_cohort(cohort, control)?
                };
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
        let now = Instant::now();
        cohort.run.next_round = if owner_participates && matches!(next, Phase::Execution) {
            now
        } else {
            now.checked_add(MEMBER_ROUND_INTERVAL)
                .ok_or("member cohort round deadline overflow")?
        };
        Ok(turn)
    }
}

fn drive_ready_rounds(
    within_slice: impl Fn() -> bool,
    mut drive: impl FnMut() -> Result<FragmentRunProgress, String>,
) -> Result<FragmentRunProgress, String> {
    let mut progress = drive()?;
    let mut made_progress = progress.progressed;
    for _ in 1..MAXIMUM_EXECUTION_ROUNDS {
        let terminal = progress.kernels_drained && progress.cords_terminal && !progress.pressured;
        if terminal || !progress.progressed || !within_slice() {
            break;
        }
        progress = drive()?;
        made_progress |= progress.progressed;
    }
    progress.progressed = made_progress;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_yields_on_idle_and_retains_work_done_in_the_slice() {
        let mut rounds = 0;
        let progress = drive_ready_rounds(
            || true,
            || {
                rounds += 1;
                Ok(FragmentRunProgress {
                    progressed: rounds == 1,
                    kernels_drained: false,
                    cords_terminal: false,
                    pressured: rounds == 2,
                })
            },
        )
        .unwrap();
        assert_eq!(rounds, 2);
        assert!(progress.progressed && progress.pressured);
    }

    #[test]
    fn ready_execution_is_bounded_by_round_count_and_slice() {
        let mut rounds = 0;
        let busy = FragmentRunProgress {
            progressed: true,
            kernels_drained: false,
            cords_terminal: false,
            pressured: false,
        };
        drive_ready_rounds(
            || true,
            || {
                rounds += 1;
                Ok(busy)
            },
        )
        .unwrap();
        assert_eq!(rounds, MAXIMUM_EXECUTION_ROUNDS);
        drive_ready_rounds(
            || false,
            || {
                rounds += 1;
                Ok(busy)
            },
        )
        .unwrap();
        assert_eq!(rounds, MAXIMUM_EXECUTION_ROUNDS + 1);
    }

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
