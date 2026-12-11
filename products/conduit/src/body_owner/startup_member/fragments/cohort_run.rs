//! Advance the selected cohort without inventing retries or terminal evidence.
use super::*;
use std::time::{Duration, Instant};

pub(super) const MEMBER_ROUND_INTERVAL: Duration =
    Duration::from_millis(conduit_std_host::body_execution::STARTUP_COHORT_ROUND_MILLIS);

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
    slow_drive_observations: u16,
    drive_probe_turn: u64,
}

impl FragmentRun {
    pub(super) fn new(maximum_millis: u64) -> Result<Self, String> {
        Self::starting_at(Instant::now(), Duration::from_millis(maximum_millis))
    }

    fn starting_at(now: Instant, budget: Duration) -> Result<Self, String> {
        let deadline = now
            .checked_add(budget)
            .ok_or("member cohort deadline overflow")?;
        // Leave time inside the original grant to drain an outstanding Drive
        // and settle custody before authentication and execution expire.
        let stop_budget = (budget / 10).min(Duration::from_secs(1));
        Ok(Self {
            phase: Phase::Prepared,
            deadline,
            stop_at: deadline - stop_budget,
            next_round: now,
            next_cord: 0,
            slow_drive_observations: 0,
            drive_probe_turn: 0,
        })
    }

    pub(super) fn deadline(&self) -> Instant {
        self.deadline
    }

    pub(super) fn observe_drive_answer(&mut self, play: &str, part: &str, elapsed: Duration) {
        const MINIMUM_SLOW_ANSWER: Duration = Duration::from_millis(120);
        const MAXIMUM_OBSERVATIONS: u16 = 256;
        const SAMPLE_EVERY_TURNS: u64 = 4;
        if !self.drive_probe_turn.is_multiple_of(SAMPLE_EVERY_TURNS)
            || elapsed < MINIMUM_SLOW_ANSWER
            || self.slow_drive_observations >= MAXIMUM_OBSERVATIONS
        {
            return;
        }
        if let Ok(stamp) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            self.slow_drive_observations += 1;
            eprintln!(
                "conduit-proof member-drive stage=slow-answer play={play} part={part} owner_turn={} elapsed_us={} answer_epoch_us={}",
                self.drive_probe_turn,
                elapsed.as_micros(),
                stamp.as_micros()
            );
        }
    }

    pub(super) fn advance_drive_probe_turn(&mut self) {
        self.drive_probe_turn = self.drive_probe_turn.saturating_add(1);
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
        let now = Instant::now();
        let stop_reason = if control.stop_requested() {
            Some("operator")
        } else if now >= cohort.run.stop_at {
            Some("service-deadline")
        } else {
            None
        };
        if let Some(stop_reason) = stop_reason {
            if now < cohort.run.deadline
                && now < cohort.run.next_round
                && (cohort.resident.is_some()
                    || cohort
                        .prepared
                        .iter()
                        .any(|member| matches!(member.drive, DriveRound::Waiting(_))))
            {
                return Ok(Turn::Waiting {
                    until: cohort.run.next_round.min(cohort.run.deadline),
                });
            }
            cohort.run.phase = Phase::Uncertain;
            if matches!(phase, Phase::Prepared) {
                self.ensure_execution_retained(root)?;
                self.abort_fragment_member_cohort(cohort)?;
                let host = self.host.advertisement();
                let mut next = self.session.clone();
                next.lull(&host.host_id, &host.boot_id, None)
                    .map_err(super::super::debug)?;
                let receipt = serde_json::json!({
                    "schema": "conduit.body/member-cohort-execution@1",
                    "disposition": "aborted-before-commit",
                    "stop_reason": stop_reason,
                    "global_play": cohort.play(),
                    "members": cohort.release_receipts(),
                    "resident": cohort.resident.as_ref().map(ResidentParticipant::receipt),
                });
                self.retain_execution(root, next, receipt)?;
                cohort.run.phase = Phase::Released;
                return Ok(Turn::Released);
            }
            // Drain already-sent Drive replies before sending a Cancel on the
            // same carrier. Stop never sends another Drive.
            self.require_committed_fragment_cohort(cohort)?;
            for member in &mut cohort.prepared {
                member
                    .drive
                    .poll(|| member.carrier.poll_fragment_drive(&member.receipt))?;
            }
            if cohort
                .prepared
                .iter()
                .any(|member| matches!(member.drive, DriveRound::Waiting(_)))
            {
                let now = Instant::now();
                if now >= cohort.run.deadline {
                    return Err("member cohort stop still awaits Drive replies at deadline".into());
                }
                let until = (now + MEMBER_ROUND_INTERVAL).min(cohort.run.deadline);
                cohort.run.next_round = until;
                cohort.run.phase = phase;
                return Ok(Turn::Waiting { until });
            }
            if let Some(resident) = &mut cohort.resident {
                if !resident.drive_stop(&self.host)? {
                    let now = Instant::now();
                    if now >= cohort.run.deadline {
                        return Err(
                            "resident Stop still has pending work at the cohort deadline".into(),
                        );
                    }
                    let until = (now + MEMBER_ROUND_INTERVAL).min(cohort.run.deadline);
                    cohort.run.next_round = until;
                    cohort.run.phase = phase;
                    return Ok(Turn::Waiting { until });
                }
            }
            self.cancel_committed_fragment_cohort(root, cohort, stop_reason)?;
            cohort.run.phase = Phase::Released;
            return Ok(Turn::Released);
        }
        if let Some(until) = cohort.run.ready_at(now)? {
            return Ok(Turn::Waiting { until });
        }

        // A refused or lost reply does not authorize repeating an effect.
        cohort.run.phase = Phase::Uncertain;
        let (next, turn) = match phase {
            Phase::Prepared => {
                let started = Instant::now();
                if self.prepare_next_fragment_cohort_cord(root, cohort, cohort.run.next_cord)? {
                    eprintln!(
                        "conduit-proof cohort-startup phase=prepare-cord ordinal={} elapsed_us={}",
                        cohort.run.next_cord,
                        started.elapsed().as_micros()
                    );
                    cohort.run.next_cord += 1;
                    (Phase::Prepared, Turn::PreparedCord)
                } else {
                    self.commit_fragment_member_cohort(root, cohort)?;
                    super::super::carrier::startup_timing("cohort-commit", started);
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
                let progress = self.drive_fragment_cohort(cohort, control)?;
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
            .ok_or("member cohort round deadline overflow")?
            .min(cohort.run.stop_at);
        Ok(turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_leaves_bounded_time_to_settle_the_original_grant() {
        let now = Instant::now();
        let long = FragmentRun::starting_at(now, Duration::from_secs(60)).unwrap();
        assert_eq!(long.stop_at, now + Duration::from_secs(59));
        assert_eq!(long.deadline(), now + Duration::from_secs(60));

        let short = FragmentRun::starting_at(now, Duration::from_millis(200)).unwrap();
        assert_eq!(short.stop_at, now + Duration::from_millis(180));
        assert_eq!(short.deadline(), now + Duration::from_millis(200));
    }

    #[test]
    fn proposed_member_run_has_one_absolute_deadline_and_never_replenishes_it() {
        let mut run = FragmentRun::new(100).unwrap();
        let start = run.next_round;
        let later = start + MEMBER_ROUND_INTERVAL / 2;
        run.next_round = start + MEMBER_ROUND_INTERVAL;
        assert_eq!(run.ready_at(later).unwrap(), Some(run.next_round));
        assert_eq!(run.ready_at(run.next_round).unwrap(), None);
        assert!(run.ready_at(run.deadline).is_err());
    }
}
