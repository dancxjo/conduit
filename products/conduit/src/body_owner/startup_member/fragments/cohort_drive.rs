//! At most one unanswered Drive per carrier during an owner-participating round.
use super::FragmentRunProgress;

#[derive(Clone, Copy)]
pub(super) enum DriveRound {
    Ready,
    Waiting,
    Answered(FragmentRunProgress),
}

impl DriveRound {
    pub(super) fn send(&mut self, send: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if matches!(self, Self::Ready) {
            // Fence retransmission even when an error follows a partial send.
            *self = Self::Waiting;
            send()?;
        }
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        poll: impl FnOnce() -> Result<Option<FragmentRunProgress>, String>,
    ) -> Result<(), String> {
        if matches!(self, Self::Waiting) {
            if let Some(progress) = poll()? {
                *self = Self::Answered(progress);
            }
        }
        Ok(())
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
    // See every receipt before recycling any carrier for a new Drive.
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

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
                    Ok(Some(empty_progress()))
                })
                .unwrap();
            remote[1]
                .poll(|| {
                    delayed_polls.set(delayed_polls.get() + 1);
                    Ok((turn == 4).then(empty_progress))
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
    fn uncertain_send_cannot_be_retransmitted() {
        let mut round = DriveRound::Ready;
        assert!(round.send(|| Err("write outcome unknown".into())).is_err());
        round
            .send(|| panic!("unknown Drive must not be resent"))
            .unwrap();
        assert!(!fold_round(empty_progress(), [round].into_iter()).1);
    }
}
