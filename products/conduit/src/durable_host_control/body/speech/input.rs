//! A finite handoff from the selected microphone Fore to the Body owner.
use super::execution::{selected_commit_fore, validate_turn_delivery};
use super::SpeechFailure;
use conduit_body::{BodyPlayIdentity, PreparedBodyFragment};
use conduit_core::{ConnectionTrack, PlannedForePort, PortId};
use conduit_std_host::{body_execution::BodyForeOutputAdapter, ExternalForeDelivery};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TryRecvError},
    Arc,
};

#[derive(Default)]
struct SlotState {
    occupied: AtomicBool,
    closed: AtomicBool,
}

#[allow(dead_code)] // Bound when the listening workset selects the local commit Fore.
pub(super) struct SpokenInputOutput {
    fore: PlannedForePort,
    state: Arc<SlotState>,
    sender: Option<SyncSender<ExternalForeDelivery>>,
}

#[allow(dead_code)]
pub(super) struct SpokenInputInbox {
    play: BodyPlayIdentity,
    state: Arc<SlotState>,
    receiver: Receiver<ExternalForeDelivery>,
    pending: Option<ExternalForeDelivery>,
}

#[allow(dead_code)]
pub(super) enum SpokenInput<'a> {
    Waiting,
    Turn(&'a ExternalForeDelivery),
    Closed,
    Interrupted,
}

impl SpokenInputOutput {
    #[allow(dead_code)]
    pub(super) fn prepare(
        origin: PreparedBodyFragment<'_>,
    ) -> Result<(Self, SpokenInputInbox), SpeechFailure> {
        let fore = selected_commit_fore(origin.fragment())?;
        if fore.selected_line.is_some() {
            return Err(SpeechFailure::Refused(
                "the spoken input adapter requires the owner's local output Fore".into(),
            ));
        }
        Ok(Self::channel(origin.play().clone(), fore.clone()))
    }

    fn channel(play: BodyPlayIdentity, fore: PlannedForePort) -> (Self, SpokenInputInbox) {
        let (sender, receiver) = mpsc::sync_channel(1);
        let state = Arc::new(SlotState::default());
        (
            Self {
                fore,
                state: Arc::clone(&state),
                sender: Some(sender),
            },
            SpokenInputInbox {
                play,
                state,
                receiver,
                pending: None,
            },
        )
    }
}

impl BodyForeOutputAdapter for SpokenInputOutput {
    fn ready(&self, port: &PortId, track: ConnectionTrack, _: usize) -> bool {
        if port != &self.fore.front_port_id || track != ConnectionTrack::Payload {
            return true;
        }
        !self.state.occupied.load(Ordering::Acquire)
    }

    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        if output.front_port_id != self.fore.front_port_id {
            return Err("spoken input arrived on an unselected Fore".into());
        }
        let sender = self
            .sender
            .as_ref()
            .ok_or("spoken input Fore already closed")?;
        validate_turn_delivery(&self.fore, output).map_err(SpeechFailure::detail)?;
        if self.state.occupied.swap(true, Ordering::AcqRel) {
            return Err("spoken input slot is occupied".into());
        }
        if let Err(error) = sender.try_send(output.clone()) {
            self.state.occupied.store(false, Ordering::Release);
            return Err(format!(
                "spoken input could not enter its admitted slot: {error}"
            ));
        }
        Ok(())
    }

    fn normal_close(&mut self, port: &PortId, kind: &conduit_core::KindId) -> Result<(), String> {
        if port != &self.fore.front_port_id || kind != &self.fore.value_kind {
            return Err("spoken input close differs from its planned turn Fore".into());
        }
        if self.sender.is_none() {
            return Err("spoken input Fore already closed".into());
        }
        self.state.closed.store(true, Ordering::Release);
        self.sender = None;
        Ok(())
    }
}

impl SpokenInputInbox {
    /// Hold the exact turn while its selected reading or chat action is pressured.
    #[allow(dead_code)]
    pub(super) fn poll(
        &mut self,
        current: &BodyPlayIdentity,
    ) -> Result<SpokenInput<'_>, SpeechFailure> {
        if current != &self.play {
            return Err(SpeechFailure::Refused(
                "spoken input inbox belongs to another Body Play".into(),
            ));
        }
        if self.pending.is_none() {
            self.pending = match self.receiver.try_recv() {
                Ok(delivery) => Some(delivery),
                Err(TryRecvError::Empty) => return Ok(SpokenInput::Waiting),
                Err(TryRecvError::Disconnected) if self.state.closed.load(Ordering::Acquire) => {
                    return Ok(SpokenInput::Closed);
                }
                Err(TryRecvError::Disconnected) => return Ok(SpokenInput::Interrupted),
            };
        }
        Ok(SpokenInput::Turn(
            self.pending.as_ref().expect("polled turn is pending"),
        ))
    }

    /// Release the admitted slot only after the owner settles the offered turn.
    #[allow(dead_code)]
    pub(super) fn acknowledge(
        &mut self,
        current: &BodyPlayIdentity,
        sequence: u64,
    ) -> Result<(), SpeechFailure> {
        if current != &self.play
            || self.pending.as_ref().map(|turn| turn.sequence) != Some(sequence)
        {
            return Err(SpeechFailure::Refused(
                "spoken acknowledgement differs from the pending turn or Body Play".into(),
            ));
        }
        self.pending = None;
        self.state.occupied.store(false, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{port_id, PortDirection, PortTemporal};

    #[test]
    fn one_spoken_turn_survives_pressure_a_stale_poll_and_close() {
        let play = super::super::execution::tests::fixture_play("source/pete", 2);
        let kind = conduit_core::kind_id(conduit_tongues::CHAT_MESSAGE_VALUE_KIND);
        let fore = PlannedForePort {
            front_port_id: port_id("turn"),
            direction: PortDirection::Output,
            placement_id: "commit".into(),
            gear_port_id: port_id("message"),
            value_kind: kind.clone(),
            value_contract: None,
            abnormal_kind: None,
            track: ConnectionTrack::Payload,
            temporal: PortTemporal::Flow { closes: true },
            pressure_policy: Default::default(),
            item_capacity: 1,
            byte_capacity: 4,
            selected_line: None,
        };
        let (mut output, mut inbox) = SpokenInputOutput::channel(play.clone(), fore);
        let value = ExternalForeDelivery::new(
            port_id("turn"),
            ConnectionTrack::Payload,
            kind.clone(),
            0,
            vec![1, 2, 3, 4],
        );
        assert!(matches!(inbox.poll(&play), Ok(SpokenInput::Waiting)));
        assert!(output.ready(&value.front_port_id, value.track, value.bytes.len()));
        output.deliver(&value).unwrap();
        assert!(!output.ready(&value.front_port_id, value.track, value.bytes.len()));
        let mut successor = play.clone();
        successor.play_sequence += 1;
        assert!(matches!(
            inbox.poll(&successor),
            Err(SpeechFailure::Refused(_))
        ));
        assert!(output
            .normal_close(&value.front_port_id, &conduit_core::kind_id("other"))
            .is_err());
        output.normal_close(&value.front_port_id, &kind).unwrap();
        assert!(matches!(inbox.poll(&play), Ok(SpokenInput::Turn(received)) if received == &value));
        assert!(inbox.acknowledge(&successor, value.sequence).is_err());
        assert!(inbox.acknowledge(&play, value.sequence + 1).is_err());
        assert!(!output.ready(&value.front_port_id, value.track, value.bytes.len()));
        assert!(matches!(inbox.poll(&play), Ok(SpokenInput::Turn(received)) if received == &value));
        inbox
            .acknowledge(&play, value.sequence)
            .map_err(SpeechFailure::detail)
            .unwrap();
        assert!(inbox.acknowledge(&play, value.sequence).is_err());
        assert!(matches!(inbox.poll(&play), Ok(SpokenInput::Closed)));
    }
}
