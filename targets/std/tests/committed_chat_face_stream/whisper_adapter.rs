//! Installed Whisper adapter shared by recorded and live acoustic proofs.
pub(crate) fn whisper_adapter() -> super::host::hosted_speech_recognition::WhisperSpeechAdapter {
    whisper_adapter_with_threads(4)
}

pub(crate) fn whisper_adapter_with_threads(
    threads: u8,
) -> super::host::hosted_speech_recognition::WhisperSpeechAdapter {
    use super::host::hosted_speech_recognition::{
        read_language_coverage, WhisperDiscovery, WhisperLimits,
    };
    let root = std::path::PathBuf::from(std::env::var_os("CONDUIT_PROOF_WHISPER_DIR").unwrap());
    let model = match std::env::var("CONDUIT_PROOF_WHISPER_MODEL").as_deref() {
        Ok("model.bin") => "model.bin",
        Ok("ggml-tiny.en.bin") | Err(std::env::VarError::NotPresent) => "ggml-tiny.en.bin",
        _ => panic!("unknown proof model layout"),
    };
    WhisperDiscovery::inspect(root.join("whisper-cli"), root.join(model))
        .unwrap()
        .declare_language_coverage(read_language_coverage(&root.join("coverage.bin")).unwrap())
        .unwrap()
        .initialize(WhisperLimits::clip_recognition(
            threads,
            std::time::Duration::from_secs(10),
        ))
        .unwrap()
}
