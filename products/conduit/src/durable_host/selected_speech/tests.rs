use super::*;

#[test]
fn artifact_selection_retains_provider_identity_and_no_device_authority() {
    for options in [
        InstalledSpeechOptions {
            selected_artifact_speech: true,
            selected_speech: true,
            ..Default::default()
        },
        InstalledSpeechOptions {
            selected_artifact_speech: true,
            without_selected_speech: true,
            ..Default::default()
        },
        InstalledSpeechOptions {
            selected_artifact_speech: true,
            speaker_device: Some(0),
            ..Default::default()
        },
    ] {
        assert!(
            matches!(change(options), Err(code) if code == "select one explicit speech output mode")
        );
    }
    let physical = fixture_retained_selection();
    let encoded = serde_json::to_value(&physical).unwrap();
    assert!(encoded.get("artifact_only").is_none());
    let legacy: Selection = serde_json::from_value(encoded).unwrap();
    assert!(!legacy.artifact_only);
    legacy.validate().unwrap();
    let mut artifact = physical;
    artifact.artifact_only = true;
    artifact.card_id.clear();
    artifact.device = 0;
    artifact.speaker_base_identity.clear();
    artifact.validate().unwrap();
    let roundtrip: Selection =
        serde_json::from_value(serde_json::to_value(&artifact).unwrap()).unwrap();
    assert!(roundtrip.artifact_only);
    roundtrip.validate().unwrap();
    artifact.card_id = "unadmitted-card".into();
    assert!(artifact.validate().is_err());
    artifact.card_id.clear();
    artifact.provider_sha256 = "b".repeat(64);
    assert!(artifact
        .validate()
        .unwrap_err()
        .contains("provider identity"));
}

#[test]
fn reviewed_selection_pins_bare_provider_digest_and_speaker_identity() {
    let unreviewed = Selection {
        ryan: false,
        artifact_only: false,
        artifact_retention: None,
        card_id: "card".into(),
        device: 0,
        speaker_base_identity: String::new(),
        speaker_executable_sha256: None,
        executable: "/bin/espeak-ng".into(),
        data_root: "/data/espeak-ng-data".into(),
        voice: "en-us".into(),
        engine_dependencies: vec!["/lib/libespeak-ng.so.1".into()],
        provider_sha256: String::new(),
        language_coverage: Some(fixture_language_coverage(&"a".repeat(64))),
    };
    let reviewed = unreviewed
        .clone()
        .reviewed_with("physical-card".into(), "a".repeat(64))
        .unwrap();
    assert_eq!(reviewed.speaker_base_identity, "physical-card");
    assert_eq!(reviewed.provider_sha256, "a".repeat(64));
    let mut legacy = serde_json::to_value(&reviewed).unwrap();
    legacy.as_object_mut().unwrap().remove("language_coverage");
    let legacy: Selection = serde_json::from_value(legacy).unwrap();
    assert!(legacy.validate().unwrap_err().contains("reselect"));
    let mut missing = reviewed.clone();
    missing.language_coverage = None;
    assert!(missing.validate().unwrap_err().contains("reselect"));
    let mut stale = reviewed.clone();
    stale.provider_sha256 = "b".repeat(64);
    assert!(stale.validate().unwrap_err().contains("provider identity"));
    assert!(unreviewed
        .reviewed_with("physical-card".into(), format!("sha256:{}", "a".repeat(64)))
        .is_err());
}
