//! Finite test harness. No terminal exchange or recognition wait on the Body scheduler.
use super::{CommittedFaceContribution, PreparedTurn};
use crate::body_execution::{
    BodyFaceContributionObserver, FaceContributionRefusal, ReturnedFaceContribution,
};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};

#[allow(clippy::large_enum_variant)] // Return the original charged frame without boxing on pressure.
pub(super) enum Event {
    Frame(CommittedFaceContribution),
    Recognized(PreparedTurn, std::time::Instant),
    Stop,
}

pub(super) struct Frames(pub(super) SyncSender<Event>);

pub(super) fn channel() -> (Frames, Receiver<Event>) {
    let (sender, receiver) = sync_channel(conduit_face::MAX_FACE_CONTRIBUTIONS + 1);
    (Frames(sender), receiver)
}

impl BodyFaceContributionObserver for Frames {
    fn contribute(
        &mut self,
        frame: CommittedFaceContribution,
    ) -> Result<(), ReturnedFaceContribution> {
        self.0.try_send(Event::Frame(frame)).map_err(|error| {
            let (event, refusal) = match error {
                TrySendError::Full(event) => (event, FaceContributionRefusal::Pressure),
                TrySendError::Disconnected(event) => (event, FaceContributionRefusal::Revoked),
            };
            let Event::Frame(contribution) = event else {
                unreachable!()
            };
            ReturnedFaceContribution {
                contribution,
                refusal,
            }
        })
    }
}
