//! At most one unanswered Drive per carrier while the owner participates.
use super::super::carrier::DriveReply;
use super::{FragmentMemberCohort, FragmentRunProgress};
use conduit_std_host::{RunControl, StdHost};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum DriveRound {
    Ready,
    Waiting(Instant),
    Answered(FragmentRunProgress),
    Refused,
}

impl DriveRound {
    pub(super) fn send(&mut self, send: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if matches!(self, Self::Ready) {
            // Fence retransmission even when an error follows a partial send.
            *self = Self::Waiting(Instant::now());
            send()?;
        }
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        poll: impl FnOnce() -> Result<Option<DriveReply>, String>,
    ) -> Result<Option<Duration>, String> {
        if let Self::Waiting(sent_at) = *self {
            match poll()? {
                Some(DriveReply::Progress(progress)) => {
                    *self = Self::Answered(progress);
                    return Ok(Some(sent_at.elapsed()));
                }
                Some(DriveReply::Refused(code)) => {
                    *self = Self::Refused;
                    return Err(format!("member refused to drive fragments: {code}"));
                }
                None => {}
            }
        }
        Ok(None)
    }
    pub(super) fn refused(&self) -> bool {
        matches!(self, Self::Refused)
    }

    pub(super) fn settle_for_stop(
        &mut self,
        poll: impl FnOnce() -> Result<Option<DriveReply>, String>,
    ) -> Result<bool, String> {
        match self.poll(poll) {
            Ok(_) => Ok(!matches!(self, Self::Waiting(_))),
            Err(_) if self.refused() => Ok(true),
            Err(error) => Err(error),
        }
    }

    fn recycle_nonterminal_answer(&mut self) {
        if matches!(self, Self::Answered(progress) if !progress.kernels_drained || !progress.cords_terminal)
        {
            *self = Self::Ready;
        }
    }
}

pub(super) fn empty_progress() -> FragmentRunProgress {
    FragmentRunProgress {
        progressed: false,
        kernels_drained: true,
        cords_terminal: true,
        pressured: false,
    }
}

pub(super) fn merge(round: &mut FragmentRunProgress, participant: FragmentRunProgress) {
    round.progressed |= participant.progressed;
    round.kernels_drained &= participant.kernels_drained;
    round.cords_terminal &= participant.cords_terminal;
    round.pressured |= participant.pressured;
}

pub(super) fn fold_round(
    mut progress: FragmentRunProgress,
    rounds: impl Iterator<Item = DriveRound>,
) -> (FragmentRunProgress, bool) {
    // Terminal evidence requires a drained receipt from every participant.
    let mut all_answered = true;
    for round in rounds {
        match round {
            DriveRound::Answered(member) => merge(&mut progress, member),
            _ => all_answered = false,
        }
    }
    if !all_answered {
        progress.kernels_drained = false;
        progress.cords_terminal = false;
    }
    (progress, all_answered)
}

impl FragmentMemberCohort {
    /// Advance the exact prepared fragments. An owner resident turn shares the
    /// same round and outcome, including when the owner has no fragment ticket.
    pub(super) fn drive_exact_round(
        &mut self,
        host: Option<&mut StdHost>,
        control: &RunControl,
    ) -> Result<FragmentRunProgress, String> {
        if self.local.is_none() && self.resident.is_none() {
            let mut progress = empty_progress();
            for member in &mut self.prepared {
                merge(
                    &mut progress,
                    member.carrier.drive_fragments(&member.receipt)?,
                );
            }
            return Ok(progress);
        }

        let host = host.ok_or("owner fragment round requires the original Host")?;
        for member in &mut self.prepared {
            member
                .drive
                .send(|| member.carrier.send_fragment_drive(&member.receipt))?;
        }
        let mut local_progress = empty_progress();
        if let Some(local) = &mut self.local {
            merge(&mut local_progress, local.drive(host, control)?);
        }
        if let Some(resident) = &mut self.resident {
            merge(&mut local_progress, resident.drive(host)?);
        }
        for member in &mut self.prepared {
            if let Some(elapsed) = member
                .drive
                .poll(|| member.carrier.poll_fragment_drive(&member.receipt))?
            {
                self.run.observe_drive_answer(
                    self.play.active_play_id.as_str(),
                    member.selection.member.credential.part_id.as_str(),
                    elapsed,
                );
            }
        }
        let (progress, _) = fold_round(
            local_progress,
            self.prepared.iter().map(|member| member.drive),
        );
        self.run.advance_drive_probe_turn();
        for member in &mut self.prepared {
            member.drive.recycle_nonterminal_answer();
        }
        Ok(progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;


    #[test]
    fn refusal_settles_the_drive_without_progress_or_resend() {
        let mut round = DriveRound::Ready;
        round.send(|| Ok(())).unwrap();
        assert_eq!(
            round.poll(|| Ok(Some(DriveReply::Refused("provider failed".into())))),
            Err("member refused to drive fragments: provider failed".into())
        );
        assert!(matches!(round, DriveRound::Refused));
        round.recycle_nonterminal_answer();
        round.send(|| panic!("a refused Drive cannot be resent")).unwrap();
        let (progress, answered) = fold_round(empty_progress(), [round].into_iter());
        assert!(!answered && !progress.kernels_drained && !progress.cords_terminal);
    }

    #[test]
    fn unknown_receive_outcome_keeps_the_original_drive_outstanding() {
        let mut round = DriveRound::Ready;
        round.send(|| Ok(())).unwrap();
        assert!(round.poll(|| Err("carrier receive outcome unknown".into())).is_err());
        assert!(matches!(round, DriveRound::Waiting(_)));
        round.send(|| panic!("an unanswered Drive cannot be resent")).unwrap();
    }

    #[test]
    fn explicit_stop_requires_settled_replies_from_every_original_drive() {
        let mut outstanding = DriveRound::Ready;
        outstanding.send(|| Ok(())).unwrap();
        assert_eq!(outstanding.settle_for_stop(|| Ok(None)), Ok(false));
        assert!(outstanding.settle_for_stop(|| Err("carrier outcome unknown".into())).is_err());
        assert!(matches!(outstanding, DriveRound::Waiting(_)));
        assert_eq!(
            outstanding.settle_for_stop(|| Ok(Some(DriveReply::Refused("refused".into())))),
            Ok(true)
        );
        assert_eq!(
            outstanding.settle_for_stop(|| panic!("settled Drive must not be read again")),
            Ok(true)
        );
    }

    #[test]
    fn delayed_member_allows_repeated_local_progress_without_duplicate_drive() {
        let mut remote = [DriveRound::Ready; 2];
        let sends = Cell::new(0);
        let delayed_polls = Cell::new(0);
        let fast_polls = Cell::new(0);
        let local_turns = Cell::new(0);
        for turn in 1..=4 {
            for round in &mut remote {
                round
                    .send(|| {
                        sends.set(sends.get() + 1);
                        Ok(())
                    })
                    .unwrap();
            }
            local_turns.set(local_turns.get() + 1);
            remote[0]
                .poll(|| {
                    fast_polls.set(fast_polls.get() + 1);
                    Ok(Some(DriveReply::Progress(empty_progress())))
                })
                .unwrap();
            remote[1]
                .poll(|| {
                    delayed_polls.set(delayed_polls.get() + 1);
                    Ok((turn == 4).then(|| DriveReply::Progress(empty_progress())))
                })
                .unwrap();
            let local = FragmentRunProgress {
                progressed: true,
                ..empty_progress()
            };
            let (progress, answered) = fold_round(local, remote.into_iter());
            assert!(progress.progressed);
            assert_eq!(
                (answered, progress.kernels_drained, progress.cords_terminal),
                (turn == 4, turn == 4, turn == 4)
            );
        }
        assert_eq!(
            (
                sends.get(),
                fast_polls.get(),
                delayed_polls.get(),
                local_turns.get()
            ),
            (2, 1, 4, 4)
        );
    }

    #[test]
    fn answered_member_advances_while_another_waits_without_resending_waiting_drive() {
        let mut fast = DriveRound::Ready;
        let mut slow = DriveRound::Ready;
        let mut slow_sends = 0;
        slow.send(|| {
            slow_sends += 1;
            Ok(())
        })
        .unwrap();
        let mut fast_sends = 0;
        for _ in 0..3 {
            fast.send(|| {
                fast_sends += 1;
                Ok(())
            })
            .unwrap();
            fast.poll(|| {
                Ok(Some(DriveReply::Progress(FragmentRunProgress {
                    kernels_drained: false,
                    ..empty_progress()
                })))
            })
            .unwrap();
            assert!(!fold_round(empty_progress(), [fast, slow].into_iter()).1);
            fast.recycle_nonterminal_answer();
            slow.recycle_nonterminal_answer();
            slow.send(|| panic!("an unanswered Drive must not be resent"))
                .unwrap();
        }
        assert_eq!((fast_sends, slow_sends), (3, 1));

        fast.send(|| Ok(())).unwrap();
        fast.poll(|| Ok(Some(DriveReply::Progress(empty_progress()))))
            .unwrap();
        fast.recycle_nonterminal_answer();
        fast.send(|| panic!("a terminal member must retain its final receipt"))
            .unwrap();
        slow.poll(|| Ok(Some(DriveReply::Progress(empty_progress()))))
            .unwrap();
        let (combined, all_answered) = fold_round(empty_progress(), [fast, slow].into_iter());
        assert!(all_answered && combined.kernels_drained && combined.cords_terminal);
    }

    #[test]
    fn a_pending_resident_keeps_the_combined_round_nonterminal() {
        let resident = FragmentRunProgress {
            kernels_drained: false,
            ..empty_progress()
        };
        let mut owner = empty_progress();
        merge(&mut owner, resident);
        let (combined, answered) =
            fold_round(owner, [DriveRound::Answered(empty_progress())].into_iter());
        assert!(answered);
        assert!(!combined.kernels_drained);
        assert!(combined.cords_terminal);
    }

    #[test]
    fn uncertain_send_cannot_be_retransmitted() {
        let mut round = DriveRound::Ready;
        assert!(round.send(|| Err("write outcome unknown".into())).is_err());
        round
            .send(|| panic!("unknown Drive must not be resent"))
            .unwrap();
        assert!(!fold_round(empty_progress(), [round].into_iter()).1);
    }
}
