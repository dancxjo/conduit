//! Recorded-clip proof through the local Whisper adapter.
#[path = "whisper_adapter.rs"]
pub(super) mod equipment;
use super::host;
pub(super) use equipment::whisper_adapter;

pub(super) fn recorded_samples(input: &str) -> Vec<i16> {
    let bytes = std::fs::read(std::env::var_os(input).unwrap()).unwrap();
    assert!(bytes.len().is_multiple_of(2));
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_le_bytes)
        .collect()
}

pub(super) fn whisper_turn(
    adapter: &mut super::host::hosted_speech_recognition::WhisperSpeechAdapter,
    samples: &[i16],
    sequence: u64,
) -> super::controlled::PreparedTurn {
    use conduit_language::{LanguageId, LanguageRequest, LanguageVarietyPolicy};
    let language = LanguageRequest::new(
        LanguageId::new("language/english".into()).unwrap(),
        None,
        LanguageVarietyPolicy::LanguageSufficient,
    )
    .unwrap();
    // Prepare the recorded turn outside the observer. This measures the adapter
    // separately and never waits for a child process in the Body scheduler.
    super::controlled::prepare_at(samples, sequence * samples.len() as u64, |clip| {
        let start = std::time::Instant::now();
        let result = adapter.recognize_clip(clip, &language, || false).unwrap();
        eprintln!("Whisper clip recognized in {:?}", start.elapsed());
        result
    })
}
