//! Bounded, source-correlated evidence from acknowledged speaker drains.
use conduit_std_host::spoken_face_mask::SpokenAudioReceipt;
use std::time::Instant;

pub(super) struct DrainedPacket {
    pub(super) at: Instant,
    pub(super) reply_ordinal: u64,
    pub(super) text: String,
    pub(super) audio: SpokenAudioReceipt,
}

impl DrainedPacket {
    pub(super) fn evidence(&self) -> serde_json::Value {
        serde_json::json!({
            "ordinal": self.reply_ordinal,
            "stream": self.audio.stream_identity,
            "sequence": self.audio.sequence,
            "source_show": self.audio.source_show_id,
            "speech_plan": self.audio.speech_plan_id,
            "speech_play": self.audio.speech_play_id,
            "provider_sha256": self.audio.provider_sha256,
            "text_sha256": self.audio.text_sha256,
            "pcm_sha256": self.audio.pcm_sha256,
            "pcm_bytes": self.audio.pcm_bytes,
        })
    }
}

pub(super) fn same_spoken_words(spoken: &str, recognized: &str) -> bool {
    fn words(text: &str) -> impl Iterator<Item = &str> {
        text.split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
    }
    let mut expected = words(spoken);
    let mut actual = words(recognized);
    let (Some(left), Some(right)) = (expected.next(), actual.next()) else {
        return false;
    };
    if !left.eq_ignore_ascii_case(right) {
        return false;
    }
    loop {
        match (expected.next(), actual.next()) {
            (None, None) => return true,
            (Some(left), Some(right)) if left.eq_ignore_ascii_case(right) => {}
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::same_spoken_words;

    #[test]
    fn playback_text_matching_is_whole_utterance_and_ignores_punctuation() {
        assert!(same_spoken_words("It is 12:00 PM.", "it is 12 00 pm"));
        assert!(!same_spoken_words("It is 12:00 PM.", "It is 12"));
        assert!(!same_spoken_words(
            "It is 12:00 PM.",
            "It is 12:00 PM and sunny"
        ));
        assert!(!same_spoken_words("An aim", "A naim"));
        assert!(!same_spoken_words(".", "!"));
    }
}
