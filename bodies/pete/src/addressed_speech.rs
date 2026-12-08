//! Project an explicitly addressed speech commit into Pete's sourced cognition input.

use crate::{PeteCognitionRefusal, PeteCognitionSign, PeteCognitionUtterance};
use conduit_text::AddressSet;
use conduit_time::NativeTemporalInstant;
use conduit_tongues::{project_committed_turn_text, CommittedUserMessage};
use sha2::{Digest, Sha256};

pub struct PeteAddressedSpeech {
    pub utterance: PeteCognitionUtterance,
    pub turn_identity: String,
}

/// Use timing supplied by the selected recognition path. A committed message
/// alone does not prove when its audio was observed.
pub fn pete_addressed_speech_utterance(
    message: &CommittedUserMessage,
    observed_at: NativeTemporalInstant,
    retain: bool,
) -> Result<Option<PeteAddressedSpeech>, PeteCognitionRefusal> {
    let text = project_committed_turn_text(message)
        .map_err(|_| PeteCognitionRefusal::InvalidObservation)?;
    let addresses = AddressSet::new(&["Pete"]).expect("fixed Pete address is valid");
    let Some(utterance) = addresses.explicit_utterance(text) else {
        return Ok(None);
    };
    let sign = PeteCognitionSign::new(format!(
        "{:x}",
        Sha256::digest(message.turn_identity.as_bytes())
    ))
    .map_err(|_| PeteCognitionRefusal::InvalidObservation)?;
    PeteCognitionUtterance::new(utterance.into(), observed_at, retain, sign)
        .map(|utterance| {
            Some(PeteAddressedSpeech {
                utterance,
                turn_identity: message.turn_identity.clone(),
            })
        })
        .map_err(|_| PeteCognitionRefusal::InvalidObservation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_time::NativeTemporalScale;

    #[test]
    fn addressed_turn_retains_exact_recognition_identity_and_observed_time() {
        let observed_at = NativeTemporalInstant::new(
            "clock/test-recognition".into(),
            1,
            NativeTemporalScale::Milliseconds,
            10,
            0,
        )
        .unwrap();
        let mut message = CommittedUserMessage {
            turn_identity: format!("tongues/recognition/single-shot/{}/turn", "a".repeat(64)),
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: "Pete, the label is COPPER KITE.".into(),
        };
        let admitted = pete_addressed_speech_utterance(&message, observed_at.clone(), true)
            .unwrap()
            .unwrap();
        assert_eq!(admitted.utterance.content(), "the label is COPPER KITE.");
        assert_eq!(admitted.turn_identity, message.turn_identity);
        assert_eq!(
            admitted.utterance.sign().get(),
            &format!("{:x}", Sha256::digest(message.turn_identity.as_bytes()))
        );
        assert_eq!(admitted.utterance.observed_at(), &observed_at);
        message.text = "The label is COPPER KITE.".into();
        assert!(
            pete_addressed_speech_utterance(&message, observed_at.clone(), true)
                .unwrap()
                .is_none()
        );
        message.text = "Pete, the label is COPPER KITE.".into();
        message.turn_identity = "x".repeat(257);
        assert!(matches!(
            pete_addressed_speech_utterance(&message, observed_at, true),
            Err(PeteCognitionRefusal::InvalidObservation)
        ));
    }
}
