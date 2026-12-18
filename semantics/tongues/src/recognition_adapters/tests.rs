use super::*;
use crate::encode_speech_recognition_result;

#[test]
fn explicit_adapters_preserve_temporal_direction() {
    let window = speech_window_to_clip_definition();
    assert_eq!(
        window.inputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(window.outputs[0].temporal, PortTemporal::Value);

    let stream = speech_result_to_event_stream_definition();
    assert_eq!(stream.inputs[0].temporal, PortTemporal::Value);
    assert_eq!(
        stream.outputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
}

#[test]
fn single_shot_result_becomes_one_tongues_recognition_commit() {
    let encoded = encode_speech_recognition_result(
        &crate::recognized_result(
            [7; 32],
            320,
            "fixture/provider@1".into(),
            "Hello Margret".into(),
        )
        .unwrap(),
    )
    .unwrap();
    let event =
        crate::decode_recognition_event(&recognition_result_to_terminal_event(&encoded).unwrap())
            .unwrap();
    match &event {
        speaking::StreamEvent::CommittedSegment {
            role,
            segment_id,
            text,
            ..
        } => {
            assert_eq!(role, &TextRole::Recognition);
            assert!(segment_id.0.starts_with("recognition/single-shot/"));
            assert_eq!(text, "Hello Margret");
        }
        other => panic!("expected committed recognition segment, got {other:?}"),
    }
    let message = crate::committed_user_message(&event)
        .unwrap()
        .expect("recognition commit crosses the body turn boundary");
    assert_eq!(message.text, "Hello Margret");
}

#[test]
fn single_shot_no_speech_completes_without_a_user_turn() {
    let encoded = encode_speech_recognition_result(
        &crate::no_speech_result([0; 32], 320, "fixture/provider@1".into()).unwrap(),
    )
    .unwrap();
    let event =
        crate::decode_recognition_event(&recognition_result_to_terminal_event(&encoded).unwrap())
            .unwrap();
    assert_eq!(event, speaking::StreamEvent::Completed);
    assert!(recognition_result_to_flow_event(&encoded)
        .unwrap()
        .is_none());
    assert!(crate::committed_user_message(&event).unwrap().is_none());
}

#[test]
fn acoustic_window_is_bounded_reusable_and_cancellable() {
    let mut window = AcousticWindow::new(4).unwrap();
    window.push(&[1, 2]).unwrap();
    assert_eq!(window.retained_bytes(), 2);
    assert_eq!(window.retained_items(), 1);
    assert_eq!(
        window.push(&[3, 4, 5]),
        Err(AcousticWindowRefusal::BoundExceeded)
    );
    window.release();
    assert_eq!(window.retained_bytes(), 0);
    assert_eq!(window.retained_items(), 0);
    window.push(&[3, 4]).unwrap();
    window.cancel();
    assert_eq!(window.retained_bytes(), 0);
    assert_eq!(window.push(&[5]), Err(AcousticWindowRefusal::Closed));
}

#[test]
fn streaming_back_preserves_the_exact_checked_front_including_shorthand() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    crate::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    let checked =
        check_syntax_document(&parse_syntax_document(STREAMING_RECOGNITION_BACK), &startup)
            .unwrap();
    let plot = checked
        .plots
        .iter()
        .find(|plot| plot.name == STREAMING_SPEECH_RECOGNIZE_KIND)
        .unwrap();
    let definition = profile
        .get(&kind_id(STREAMING_SPEECH_RECOGNIZE_KIND))
        .unwrap();
    let expected = conduit_core::CheckedFront::new(
        vec![conduit_language::language_request_parameter()],
        definition.inputs.clone(),
        definition.outputs.clone(),
        Some((
            definition.inputs[0].port_id.clone(),
            definition.outputs[0].port_id.clone(),
        )),
    );
    assert_eq!(plot.checked_front(), expected);
}

#[test]
fn successive_utterances_expand_as_an_ordinary_clip_flow() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    crate::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    let source = include_str!("../../../../plots/live-transcript/utterances.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let expanded = conduit_plot::expand_canonical_plot_for_authoring(
        &checked,
        "recognize-utterances",
        &profile,
    )
    .unwrap()
    .expanded;
    let kinds = expanded
        .gears
        .iter()
        .map(|gear| gear.kind_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&crate::SPEECH_RECOGNIZE_CLIPS_KIND));
    assert!(kinds.contains(&crate::SPEECH_ENDPOINT_TO_CLIPS_KIND));
    let recognition = profile
        .get(&kind_id(crate::SPEECH_RECOGNIZE_CLIPS_KIND))
        .unwrap();
    assert_eq!(
        recognition.inputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
    assert_eq!(
        recognition.outputs[0].temporal,
        PortTemporal::Flow { closes: true }
    );
}

#[test]
fn streaming_front_expands_to_visible_single_shot_adapters() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    crate::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    let checked = check_syntax_document(
        &parse_syntax_document(
            "plot main (\n    >> audio: audio/pcm-frames@1...|\n    events: speech/recognition-event@1...| >>\n) {\n    recognize: speech/recognize-stream(language-request = { language: \"language/french\", variety: none(empty), variety_policy: language_sufficient(empty) })\n    audio >> recognize.audio\n    recognize.events >> events\n}",
        ),
        &startup,
    )
    .unwrap();
    let mut backs = CanonicalBackCatalog::new();
    install_single_shot_streaming_recognition_back(&startup, &profile, &mut backs).unwrap();
    let expanded = conduit_plot::expand_canonical_plot_for_authoring_with_backs(
        &checked, "main", &profile, &backs,
    )
    .unwrap()
    .expanded;
    let recognition = expanded
        .gears
        .iter()
        .find(|gear| gear.kind_id.as_str() == crate::SPEECH_RECOGNIZE_CLIP_KIND)
        .unwrap();
    let request = conduit_language::LanguageRequest::new(
        conduit_language::LanguageId::new("language/french".into()).unwrap(),
        None,
        conduit_language::LanguageVarietyPolicy::LanguageSufficient,
    )
    .unwrap();
    assert_eq!(
        recognition
            .configuration
            .iter()
            .find(|entry| entry.key == "language-request")
            .unwrap()
            .value,
        conduit_language::language_request_configuration(request).unwrap()
    );
    let kinds = expanded
        .gears
        .iter()
        .map(|gear| gear.kind_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            crate::SPEECH_RECOGNIZE_CLIP_KIND,
            SPEECH_RESULT_TO_EVENT_STREAM_KIND,
            SPEECH_WINDOW_TO_CLIP_KIND,
        ]
    );
}
