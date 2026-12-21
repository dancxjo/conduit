//! Shared recorded-clip proof through the local Whisper adapter.
pub(super) fn whisper_adapter() -> super::host::hosted_speech_recognition::WhisperSpeechAdapter {
    use super::host::hosted_speech_recognition::{
        read_language_coverage, WhisperDiscovery, WhisperLimits,
    };
    let root = std::path::PathBuf::from(std::env::var_os("CONDUIT_PROOF_WHISPER_DIR").unwrap());
    WhisperDiscovery::inspect(root.join("whisper-cli"), root.join("ggml-tiny.en.bin"))
        .unwrap()
        .declare_language_coverage(read_language_coverage(&root.join("coverage.bin")).unwrap())
        .unwrap()
        .initialize(WhisperLimits::clip_recognition(
            4,
            std::time::Duration::from_secs(10),
        ))
        .unwrap()
}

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
    super::controlled::prepare(samples, sequence, |clip| {
        let start = std::time::Instant::now();
        let result = adapter.recognize_clip(clip, &language, || false).unwrap();
        eprintln!("Whisper clip recognized in {:?}", start.elapsed());
        result
    })
}
