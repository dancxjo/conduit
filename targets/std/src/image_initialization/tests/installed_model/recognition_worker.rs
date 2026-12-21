//! Real installed providers, no microphone or physical playback.
use super::*;
use sha2::{Digest, Sha256};

#[test]
#[ignore = "requires a selected Ollama model and checked Whisper files"]
fn checked_worker_retains_recognizer_and_turn_model_in_one_image() {
    let model = discover();
    let recognizer = whisper_adapter();
    let d = recognizer.discovery();
    let root = std::path::PathBuf::from(std::env::var_os("CONDUIT_PROOF_WHISPER_DIR").unwrap());
    let coverage = root.join("coverage.bin");
    let digest = format!("{:x}", Sha256::digest(std::fs::read(&coverage).unwrap()));
    let implementation = conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION;
    let equipment = format!(
        r#"
  base = {{kind: "speech/recognizer", implementation: "{implementation}", initialization: {{executable: {:?}, executable_sha256: {:?}, model: {:?}, model_sha256: {:?}, model_bytes: {}, language_coverage: {coverage:?}, language_coverage_sha256: "{digest}", threads: 4, timeout_milliseconds: 10000}}}}
  capability = {{kind: "speech/recognize-clip", pinned_implementation: "{implementation}"}}
  need = {{id: "speech/whisper", class: "{}", slots: 1, bytes: 1}}
"#,
        root.join("whisper-cli"),
        d.executable_sha256,
        root.join("ggml-tiny.en.bin"),
        d.model_sha256,
        d.model_bytes,
        conduit_std_offers::WHISPER_PROCESS_RESOURCE_CLASS
    );
    let offer = model.offer().clone();
    let source = model_source(&offer, &equipment);
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let image = image(&source);
    let config = StdHostConfig {
        host_id: "host/recognition-worker".into(),
        boot_id: "boot/recognition-worker".into(),
        offer_generation: OfferGeneration(7),
    };
    assert!(StdHost::from_selected_timer_and_recognizer_image(
        config.clone(),
        &image,
        &catalog,
        &checked,
        whisper_adapter()
    )
    .is_err());
    let host = StdHost::from_selected_recognition_worker_image(
        config,
        &image,
        &catalog,
        &checked,
        recognizer,
        Some(Box::new(model)),
    )
    .unwrap();
    assert!(host.speech_recognition.is_some() && host.local_model.is_some());
    let ad = host.advertisement();
    assert_eq!(ad.offer_generation, OfferGeneration(7));
    assert!(ad
        .capabilities
        .iter()
        .any(|cap| cap.implementation.implementation_id.as_str() == implementation));
    assert!(offer
        .capability_offers()
        .unwrap()
        .iter()
        .all(|cap| ad.capabilities.contains(cap)));
    assert!(resource_offers(&offer.limits)
        .iter()
        .all(|pool| ad.resources.contains(pool)));
    assert!(ad
        .resources
        .iter()
        .any(|pool| pool.pool_id.as_str() == "speech/whisper" && pool.capacity_units == 1));
}
