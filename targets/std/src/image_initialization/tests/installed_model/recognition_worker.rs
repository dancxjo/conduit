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
    let context = conduit_std_offers::body_conversation_context_std_offer();
    let equipment = format!(
        r#"
  base = {{kind: "speech/recognizer", implementation: "{implementation}", initialization: {{executable: {:?}, executable_sha256: {:?}, model: {:?}, model_sha256: {:?}, model_bytes: {}, language_coverage: {coverage:?}, language_coverage_sha256: "{digest}", threads: 4, timeout_milliseconds: 10000}}}}
  capability = {{kind: "speech/recognize-clip", pinned_implementation: "{implementation}"}}
  capability = {{kind: {:?}, pinned_implementation: {:?}}}
  need = {{id: "speech/whisper", class: "{}", slots: 1, bytes: 1}}
"#,
        root.join("whisper-cli"),
        d.executable_sha256,
        root.join("ggml-tiny.en.bin"),
        d.model_sha256,
        d.model_bytes,
        context.kind_id.as_str(),
        context.implementation.implementation_id.as_str(),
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
    let body = |sequence| {
        conduit_body::Body::born(
            "source/worker".into(),
            "checked/worker".into(),
            sequence,
            "sign/born".into(),
        )
        .unwrap()
        .body_id
    };
    let mut host = StdHost::from_selected_recognition_worker_image(
        config,
        &image,
        &catalog,
        &checked,
        recognizer,
        crate::ambient_home_observation::AmbientConversationEquipment {
            local_model: Some(Box::new(model)),
            body: Some(body(1)),
        },
    )
    .unwrap();
    assert!(host.speech_recognition.is_some() && host.local_model.is_some());
    let published = host.advertisement().clone();
    assert!(published.capabilities.contains(&context));
    host.prepare_body_conversation_context(&body(1)).unwrap();
    assert!(host.prepare_body_conversation_context(&body(2)).is_err());
    let ad = host.advertisement();
    assert_eq!(ad, &published);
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
