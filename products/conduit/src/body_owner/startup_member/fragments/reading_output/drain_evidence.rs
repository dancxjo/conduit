//! Match returned microphone text to recent acknowledged speaker output.
use std::time::Instant;

pub(super) struct DrainedPacket {
    pub(super) at: Instant,
    pub(super) reply_ordinal: u64,
    pub(super) text: String,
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
