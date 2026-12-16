//! Conversational attention belongs to the selected listening Play.
use super::{BodyPlayIdentity, SpeechFailure};
use std::time::{Duration, Instant};

/// One Body owner's conversational attention for the selected listening Play.
#[allow(dead_code)] // Retained by the owner when it binds its committed speech Fore.
pub(in super::super) struct SpokenAttention {
    play: BodyPlayIdentity,
    addresses: conduit_text::AddressSet,
    followup_window: Duration,
    active_until: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) enum SpokenAttendance {
    Unaddressed,
    AddressOnly,
    Conversation,
}

#[allow(dead_code)]
impl SpokenAttention {
    pub(in super::super) fn new(
        play: BodyPlayIdentity,
        addresses: conduit_text::AddressSet,
        followup_window: Duration,
    ) -> Self {
        Self {
            play,
            addresses,
            followup_window,
            active_until: None,
        }
    }

    pub(super) fn addresses(&self) -> &conduit_text::AddressSet {
        &self.addresses
    }

    pub(super) fn attend(
        &mut self,
        play: &BodyPlayIdentity,
        text: &str,
        now: Instant,
    ) -> Result<SpokenAttendance, SpeechFailure> {
        if play != &self.play {
            return Err(SpeechFailure::Refused(
                "spoken attention belongs to another Body Play".into(),
            ));
        }
        let addressed = self.addresses.detect(text).map_err(|error| {
            SpeechFailure::Refused(format!("spoken address refused: {error:?}"))
        })?;
        let result = match addressed {
            conduit_text::AddressDetection::Addressed(address) => {
                if address.utterance().trim().is_empty() {
                    SpokenAttendance::AddressOnly
                } else {
                    SpokenAttendance::Conversation
                }
            }
            conduit_text::AddressDetection::NotAddressed => {
                if !self.active_until.is_some_and(|deadline| now < deadline) {
                    self.active_until = None;
                    return Ok(SpokenAttendance::Unaddressed);
                }
                SpokenAttendance::Conversation
            }
        };
        self.active_until =
            Some(now.checked_add(self.followup_window).ok_or_else(|| {
                SpeechFailure::Refused("spoken attention deadline overflow".into())
            })?);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_attention_requires_an_address_and_keeps_followups_in_the_same_play() {
        let play = BodyPlayIdentity {
            active_play_id: "body-play/current".into(),
            body_id: "body/pete".into(),
            wake_id: "wake/1".into(),
            plan_id: "body-plan/1".into(),
            play_sequence: 2,
        };
        let window = Duration::from_secs(10);
        let mut attention = SpokenAttention::new(
            play.clone(),
            conduit_text::AddressSet::new(&["Pete Oakesworth", "Pete"]).unwrap(),
            window,
        );
        let start = Instant::now();
        let question = "What time is it?";
        let mut attend = |text, seconds| {
            attention
                .attend(&play, text, start + Duration::from_secs(seconds))
                .map_err(SpeechFailure::detail)
                .unwrap()
        };
        assert_eq!(attend(question, 0), SpokenAttendance::Unaddressed);
        assert_eq!(attend("Pete", 1), SpokenAttendance::AddressOnly);
        assert_eq!(attend(question, 2), SpokenAttendance::Conversation);
        assert_eq!(
            attend("What are you doing?", 11),
            SpokenAttendance::Conversation
        );
        assert_eq!(attend(question, 21), SpokenAttendance::Unaddressed);
        assert_eq!(
            attend("Pete Oakesworth, what time is it?", 22),
            SpokenAttendance::Conversation
        );

        let mut next = play.clone();
        next.active_play_id = "body-play/successor".into();
        next.play_sequence += 1;
        assert!(matches!(
            attention.attend(&next, question, start + Duration::from_secs(23)),
            Err(SpeechFailure::Refused(_))
        ));
    }
}
