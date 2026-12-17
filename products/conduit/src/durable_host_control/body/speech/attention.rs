//! Conversational attention belongs to the selected listening Play.
use super::{BodyPlayIdentity, SpeechFailure};
use std::time::{Duration, Instant};

/// One Body owner's conversational attention for the selected listening Play.
#[allow(dead_code)] // Retained by the owner when it binds its committed speech Fore.
pub(crate) struct SpokenAttention {
    play: BodyPlayIdentity,
    addresses: conduit_text::AddressSet,
    followup_window: Duration,
    active_until: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SpokenAttendance {
    Unaddressed,
    AddressOnly,
    Conversation,
}

#[allow(dead_code)]
impl SpokenAttention {
    pub(crate) fn new(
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

    pub(crate) fn select_direct_property(
        &mut self,
        play: &BodyPlayIdentity,
        bytes: &[u8],
    ) -> Result<Option<Result<conduit_std_host::spoken_face_mask::ReaderCommand, ()>>, SpeechFailure>
    {
        use conduit_std_host::spoken_face_mask::ReaderCommand;
        let message = conduit_tongues::decode_committed_user_message(bytes).map_err(|error| {
            SpeechFailure::Refused(format!("committed speech refused: {error:?}"))
        })?;
        self.resolve(
            play,
            &message.text,
            Instant::now(),
            |attendance, addresses| {
                if attendance != SpokenAttendance::Conversation {
                    return Ok(Some(Err(())));
                }
                let addressed = addresses.detect(&message.text).map_err(|error| {
                    SpeechFailure::Refused(format!("spoken address refused: {error:?}"))
                })?;
                let text = match &addressed {
                    conduit_text::AddressDetection::Addressed(address) => address.utterance(),
                    conduit_text::AddressDetection::NotAddressed => message.text.as_str(),
                };
                Ok(ReaderCommand::requested_reading(text)
                    .filter(|command| {
                        matches!(
                            command,
                            ReaderCommand::ReadCurrentTime | ReaderCommand::ReadBodyName
                        )
                    })
                    .map(Ok))
            },
        )
    }

    /// A confirmed reply leaves the full follow-up interval for the listener.
    pub(crate) fn response_finished(
        &mut self,
        play: &BodyPlayIdentity,
        now: Instant,
    ) -> Result<(), SpeechFailure> {
        if play != &self.play || self.active_until.is_none() {
            return Err(SpeechFailure::Refused(
                "spoken response has no addressed turn on this Body Play".into(),
            ));
        }
        self.active_until = Some(now.checked_add(self.followup_window).ok_or_else(|| {
            SpeechFailure::Refused("spoken attention deadline overflow".into())
        })?);
        Ok(())
    }

    /// Advance attention only after the selected Mask resolves this turn.
    pub(super) fn resolve<T>(
        &mut self,
        play: &BodyPlayIdentity,
        text: &str,
        now: Instant,
        route: impl FnOnce(SpokenAttendance, &conduit_text::AddressSet) -> Result<T, SpeechFailure>,
    ) -> Result<T, SpeechFailure> {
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
                    SpokenAttendance::Unaddressed
                } else {
                    SpokenAttendance::Conversation
                }
            }
        };
        let next = if result == SpokenAttendance::Unaddressed {
            None
        } else {
            Some(now.checked_add(self.followup_window).ok_or_else(|| {
                SpeechFailure::Refused("spoken attention deadline overflow".into())
            })?)
        };
        let selected = route(result, &self.addresses)?;
        self.active_until = next;
        Ok(selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_attention_requires_an_address_and_keeps_followups_in_the_same_play() {
        let play = super::super::tests::fixture_play("source/pete", 2);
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
                .resolve(
                    &play,
                    text,
                    start + Duration::from_secs(seconds),
                    |attendance, _| Ok(attendance),
                )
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
            attention.resolve(
                &next,
                question,
                start + Duration::from_secs(23),
                |attendance, _| Ok(attendance)
            ),
            Err(SpeechFailure::Refused(_))
        ));
    }
    #[test]
    fn drained_response_renews_attention_only_on_its_addressed_play() {
        let play = super::super::tests::fixture_play("source/pete", 2);
        let mut attention = SpokenAttention::new(
            play.clone(),
            conduit_text::AddressSet::new(&["Pete"]).unwrap(),
            Duration::from_secs(10),
        );
        let now = Instant::now();
        let drain_time = now + Duration::from_secs(12);
        assert!(attention.response_finished(&play, now).is_err());
        attention
            .resolve(&play, "Pete, what time is it?", now, |attended, _| {
                assert_eq!(attended, SpokenAttendance::Conversation);
                Ok(())
            })
            .unwrap();
        let mut unrelated = play.clone();
        unrelated.play_sequence += 1;
        assert!(attention.response_finished(&unrelated, drain_time).is_err());
        attention.response_finished(&play, drain_time).unwrap();
        assert_eq!(
            attention
                .resolve(
                    &play,
                    "What is your name?",
                    drain_time + Duration::from_secs(9),
                    |attended, _| Ok(attended),
                )
                .unwrap(),
            SpokenAttendance::Conversation
        );
    }

    #[test]
    fn refused_mask_turn_does_not_open_attention() {
        let play = super::super::tests::fixture_play("source/pete", 2);
        let mut attention = SpokenAttention::new(
            play.clone(),
            conduit_text::AddressSet::new(&["Pete"]).unwrap(),
            Duration::from_secs(10),
        );
        let now = Instant::now();
        let refusal = attention.resolve(&play, "Pete, send a message.", now, |attendance, _| {
            assert_eq!(attendance, SpokenAttendance::Conversation);
            Err::<(), _>(SpeechFailure::Refused("No chat action on this Show".into()))
        });
        assert!(matches!(refusal, Err(SpeechFailure::Refused(_))));
        let followup = attention
            .resolve(&play, "What time is it?", now, |attendance, _| {
                Ok(attendance)
            })
            .map_err(SpeechFailure::detail)
            .unwrap();
        assert_eq!(followup, SpokenAttendance::Unaddressed);
    }
}
