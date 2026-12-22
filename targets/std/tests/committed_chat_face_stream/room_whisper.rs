//! One live microphone interval with overlapping equipment verification.
#[path = "whisper_adapter.rs"]
mod equipment;
use super::host;
pub(crate) use equipment::whisper_adapter;

pub(crate) fn whisper_turn(
    adapter: super::host::hosted_speech_recognition::IncomingClip<'_>,
    samples: &[i16],
    first_frame: u64,
) -> super::controlled::PreparedTurn {
    use conduit_language::{LanguageId, LanguageRequest, LanguageVarietyPolicy};
    let language = LanguageRequest::new(
        LanguageId::new("language/english".into()).unwrap(),
        None,
        LanguageVarietyPolicy::LanguageSufficient,
    )
    .unwrap();
    // The test measures recognition separately from generation and playback.
    super::controlled::prepare_at(samples, first_frame, |clip| {
        let start = std::time::Instant::now();
        let result = adapter.recognize_clip(clip, &language, || false).unwrap();
        eprintln!("Whisper clip recognized in {:?}", start.elapsed());
        result
    })
}
