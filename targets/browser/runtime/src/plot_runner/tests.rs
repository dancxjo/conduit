use super::*;

const MAXIMUM_EFFECT_DRIVE_STEPS: usize = crate::installed_browser::BROWSER_ROUTE_SLOTS;

const HELLO_LIGHT: &str = r#"plot hello-light {
    message: text/literal("SOS")
    morse: text/morse(120)
    light: face/indicator("Light signal")

    message >> morse >> light
}.
"#;

fn manifestation(effect: TourHostEffect) -> TourEffect {
    match effect {
        TourHostEffect::StemPrepare(_) => {
            panic!("non-Stem fixture requested member Seed preparation")
        }
        TourHostEffect::ClockObservation(_)
        | TourHostEffect::CivilClockObservation(_)
        | TourHostEffect::AudioCue(_)
        | TourHostEffect::BodyDocument(_)
        | TourHostEffect::AudioIo(_)
        | TourHostEffect::PitchTone(_) => {
            panic!("unexpected clock or audio effect")
        }
        TourHostEffect::Manifestation(effect) => *effect,
        TourHostEffect::Snapshot(_) => panic!("manifestation fixture requested Resource storage"),
        TourHostEffect::Timer(_) => panic!("the fixture must manifest before requesting a timer"),
        TourHostEffect::KeyEvent(_) => panic!("the fixture must manifest before requesting input"),
        TourHostEffect::PointerEvent(_) => panic!("fixture unexpectedly requested pointer input"),
        TourHostEffect::ButtonTransition(_) => {
            panic!("the fixture must manifest before requesting button input")
        }
        TourHostEffect::ApplicationEvent(_) => {
            panic!("the fixture must manifest before requesting application input")
        }
        TourHostEffect::TutorialPresenterRequest(_) => {
            panic!("the fixture must manifest before requesting a tutorial Presenter")
        }
    }
}

#[test]
fn chapter_one_runs_inside_the_generic_browser_envelope() {
    let (session, effect) = TourSession::prepare(
        "browser/tour-test",
        "browser-boot/tour-test",
        HELLO_LIGHT,
        1,
    )
    .unwrap();
    let effect = manifestation(effect);
    assert_eq!(effect.unit_millis, 120);
    assert_eq!(effect.segments.len(), 17);
    assert_eq!(effect.host_id, "browser/tour-test");
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn canonical_button_plot_runs_press_and_release_without_device_identity() {
    let source = include_str!("../../../../../plots/button-across-room/main.conduit");
    let host_id = "browser/button-proof";
    let boot_id = "browser-boot/button-proof";
    let host = crate::installed_browser::advertisement(host_id.into(), boot_id.into());
    assert_eq!(
        conduit_core::validate_device_associations(&host, &[]),
        Ok(())
    );

    let (mut session, first) = TourSession::prepare(host_id, boot_id, source, 40).unwrap();
    assert!(matches!(first, TourHostEffect::ButtonTransition(_)));
    let play = session.active_play_id.as_str().to_owned();
    let mut observed = Vec::new();

    for sequence in 0..4_u64 {
        for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
            if session.pending.iter().any(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::ButtonTransition)
            }) {
                break;
            }
            let _ = session.poll_effect().unwrap();
        }
        let input_index = session
            .pending
            .iter()
            .position(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::ButtonTransition)
            })
            .expect("same play must remain armed for another button transition");
        let request = session.pending[input_index].request;
        assert_eq!(request.request.0, sequence as u32);
        let placement = session.fragments[0].placements[usize::from(request.node.0)]
            .placement_id
            .as_str()
            .to_owned();
        let pressed = sequence.is_multiple_of(2);
        let value =
            conduit_semantic_catalog::button_transition_value("button/primary", pressed, sequence)
                .unwrap()
                .canonical_bytes()
                .unwrap();
        let _ = session
            .complete_effect(&play, &placement, request.request.0, Some(&value))
            .unwrap();

        for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
            if session.pending.iter().any(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
            }) {
                break;
            }
            let _ = session.poll_effect().unwrap();
        }
        let output_index = session
            .pending
            .iter()
            .position(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
            })
            .expect("button transition must update the indicator");
        let TourHostEffect::Manifestation(output) =
            session.project_pending_effect(output_index).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(output.face_kind, "face/indicator-state");
        assert_eq!(
            output.text.as_deref(),
            Some(if pressed { "true" } else { "false" })
        );
        assert_eq!(output.host_id, host_id);
        assert_eq!(output.boot_id, boot_id);
        assert_eq!(output.active_play_id, play);
        observed.push(output.observation_sequence);
        let request = session.pending[output_index].request;
        let placement = session.fragments[0].placements[usize::from(request.node.0)]
            .placement_id
            .as_str()
            .to_owned();
        let _ = session
            .complete_effect(&play, &placement, request.request.0, None)
            .unwrap();
    }

    assert_eq!(observed, vec![0, 1, 2, 3]);
    assert_eq!(session.active_play_id.as_str(), play);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn morse_keyboard_reacts_to_three_separated_keys_in_one_play() {
    let source = include_str!("../../../../../plots/morse-network/main.conduit");
    let (mut session, first) = TourSession::prepare(
        "browser/morse-live-proof",
        "browser-boot/morse-live-proof",
        source,
        41,
    )
    .unwrap();
    assert!(matches!(first, TourHostEffect::KeyEvent(_)));
    let play = session.active_play_id.as_str().to_owned();
    let mut observations = Vec::new();

    for usage in [0x04, 0x05, 0x06] {
        for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
            if session
                .pending
                .iter()
                .any(|pending| matches!(pending.effect, engine::BrowserHostEffect::KeyEvent))
            {
                break;
            }
            let _ = session.poll_effect().unwrap();
        }
        let key_index = session
            .pending
            .iter()
            .position(|pending| matches!(pending.effect, engine::BrowserHostEffect::KeyEvent))
            .expect("same play must remain armed for the next keyboard transition");
        let request = session.pending[key_index].request;
        let placement = session.fragments[0].placements[usize::from(request.node.0)]
            .placement_id
            .as_str()
            .to_owned();
        let encoded = conduit_human::KeyEvent::new(
            usage,
            conduit_human::KeyTransition::Pressed,
            conduit_human::KeyModifiers::NONE,
        )
        .unwrap()
        .encode();
        let _ = session
            .complete_effect(&play, &placement, request.request.0, Some(&encoded))
            .unwrap();

        for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
            if session.pending.iter().any(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
            }) {
                break;
            }
            let _ = session.poll_effect().unwrap();
        }
        let manifestation_index = session
            .pending
            .iter()
            .position(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
            })
            .expect("typed character must reach the Morse indicator");
        let TourHostEffect::Manifestation(effect) =
            session.project_pending_effect(manifestation_index).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(effect.active_play_id, play);
        assert!(!effect.segments.is_empty());
        observations.push(effect.observation_sequence);
        let request = session.pending[manifestation_index].request;
        let placement = session.fragments[0].placements[usize::from(request.node.0)]
            .placement_id
            .as_str()
            .to_owned();
        let _ = session
            .complete_effect(&play, &placement, request.request.0, None)
            .unwrap();
    }

    assert_eq!(observations, vec![0, 1, 2]);
    assert_eq!(session.active_play_id.as_str(), play);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn memory_lantern_retains_edits_and_backspace_in_one_play() {
    let source = include_str!("../../../../../plots/memory-lantern/keyboard-only.conduit");
    let (mut session, first) = TourSession::prepare(
        "browser/memory-lantern-live-proof",
        "browser-boot/memory-lantern-live-proof",
        source,
        42,
    )
    .unwrap();
    assert!(matches!(first, TourHostEffect::KeyEvent(_)));
    let play = session.active_play_id.as_str().to_owned();
    let mut observed = Vec::new();

    // The editor publishes its initial empty Current before the first edit.
    for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
        if session
            .pending
            .iter()
            .any(|pending| matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_)))
        {
            break;
        }
        let _ = session.poll_effect().unwrap();
    }
    let initial_index = session
        .pending
        .iter()
        .position(|pending| matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_)))
        .expect("initial empty message must be shown before editing");
    let TourHostEffect::Manifestation(initial) =
        session.project_pending_effect(initial_index).unwrap()
    else {
        unreachable!()
    };
    assert_eq!(initial.text.as_deref(), Some(""));
    assert_eq!(initial.active_play_id, play);
    let request = session.pending[initial_index].request;
    let placement = session.fragments[0].placements[usize::from(request.node.0)]
        .placement_id
        .as_str()
        .to_owned();
    session
        .complete_effect(&play, &placement, request.request.0, None)
        .unwrap();

    for usage in [0x04, 0x05, 0x06, 0x2a] {
        for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
            if session
                .pending
                .iter()
                .any(|pending| matches!(pending.effect, engine::BrowserHostEffect::KeyEvent))
            {
                break;
            }
            let _ = session.poll_effect().unwrap();
        }
        let input_index = session
            .pending
            .iter()
            .position(|pending| matches!(pending.effect, engine::BrowserHostEffect::KeyEvent))
            .expect("Memory Lantern must remain armed for another edit");
        let request = session.pending[input_index].request;
        let placement = session.fragments[0].placements[usize::from(request.node.0)]
            .placement_id
            .as_str()
            .to_owned();
        let encoded = conduit_human::KeyEvent::new(
            usage,
            conduit_human::KeyTransition::Pressed,
            conduit_human::KeyModifiers::NONE,
        )
        .unwrap()
        .encode();
        let _ = session
            .complete_effect(&play, &placement, request.request.0, Some(&encoded))
            .unwrap();

        for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
            if session.pending.iter().any(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
            }) {
                break;
            }
            let _ = session.poll_effect().unwrap();
        }
        let output_index = session
            .pending
            .iter()
            .position(|pending| {
                matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
            })
            .expect("each edit must update the retained face");
        let TourHostEffect::Manifestation(output) =
            session.project_pending_effect(output_index).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(output.active_play_id, play);
        observed.push(output.text.unwrap());
        let request = session.pending[output_index].request;
        let placement = session.fragments[0].placements[usize::from(request.node.0)]
            .placement_id
            .as_str()
            .to_owned();
        let _ = session
            .complete_effect(&play, &placement, request.request.0, None)
            .unwrap();
    }

    assert_eq!(observed, ["a", "ab", "abc", "ab"]);
    assert_eq!(session.active_play_id.as_str(), play);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn desk_telegraph_and_night_radio_submit_two_messages_in_one_play() {
    for source in [
        include_str!("../../../../../plots/desk-telegraph/main.conduit"),
        include_str!("../../../../../plots/night-radio/main.conduit"),
    ] {
        let (mut session, first) = TourSession::prepare(
            "browser/living-messages",
            "browser-boot/living-messages",
            source,
            43,
        )
        .unwrap();
        assert!(matches!(first, TourHostEffect::KeyEvent(_)));
        let play = session.active_play_id.as_str().to_owned();
        let mut outputs = Vec::new();

        for (sequence, usage) in [0x04_u8, 0x28, 0x05, 0x28].into_iter().enumerate() {
            for _ in 0..24 {
                if session
                    .pending
                    .iter()
                    .any(|pending| matches!(pending.effect, engine::BrowserHostEffect::KeyEvent))
                {
                    break;
                }
                let _ = session.poll_effect().unwrap();
            }
            let input_index = session
                .pending
                .iter()
                .position(|pending| matches!(pending.effect, engine::BrowserHostEffect::KeyEvent))
                .expect("message station must remain armed for keyboard input");
            let request = session.pending[input_index].request;
            let placement = session.fragments[0].placements[usize::from(request.node.0)]
                .placement_id
                .as_str()
                .to_owned();
            let encoded = conduit_human::KeyEvent::new(
                usage,
                conduit_human::KeyTransition::Pressed,
                conduit_human::KeyModifiers::NONE,
            )
            .unwrap()
            .encode();
            let _ = session
                .complete_effect(&play, &placement, request.request.0, Some(&encoded))
                .unwrap();

            if usage != 0x28 {
                continue;
            }
            for _ in 0..MAXIMUM_EFFECT_DRIVE_STEPS {
                if session.pending.iter().any(|pending| {
                    matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
                }) {
                    break;
                }
                let _ = session.poll_effect().unwrap();
            }
            let output_index = session
                .pending
                .iter()
                .position(|pending| {
                    matches!(pending.effect, engine::BrowserHostEffect::Manifestation(_))
                })
                .expect("Enter must send the bounded message through the record path");
            let TourHostEffect::Manifestation(output) =
                session.project_pending_effect(output_index).unwrap()
            else {
                unreachable!()
            };
            assert_eq!(output.active_play_id, play);
            assert_eq!(output.observation_sequence, (sequence / 2) as u32);
            outputs.push(output.text.unwrap());
            let request = session.pending[output_index].request;
            let placement = session.fragments[0].placements[usize::from(request.node.0)]
                .placement_id
                .as_str()
                .to_owned();
            let _ = session
                .complete_effect(&play, &placement, request.request.0, None)
                .unwrap();
        }

        assert_eq!(outputs, ["a", "b"]);
        assert_eq!(session.active_play_id.as_str(), play);
        assert_eq!(session.cancel().unwrap().disposition, "cancelled");
    }
}

#[test]
fn four_gear_text_plot_runs_without_a_topology_special_case() {
    let source = r#"plot text-chain {
    source: text/literal("hello")
    prefix: text/join("say: ")
    upper: text/upper
    result: face/text("Message")

    source >> prefix >> upper >> result
}.
"#;
    let (session, effect) =
        TourSession::prepare("browser/tour-test", "browser-boot/tour-test", source, 2).unwrap();
    let effect = manifestation(effect);
    assert_eq!(effect.text.as_deref(), Some("SAY: HELLO"));
    assert_eq!(session.complete().unwrap().disposition, "completed");
}

#[test]
fn explicit_record_temporal_boundary_runs_the_bounded_queue() {
    let source = r#"plot queued-record {
    message: text/literal("CALLING")
    encode: record/text-to-typed
    frame: record/frame-typed
    queue: record/ordered-send-queue(4, 4096)
    deframe: record/deframe-typed
    decode: record/typed-to-text
    show: face/text("Message")

    message.text >> encode.text
    encode.record >> frame.record
    frame.frame >> queue.frame
    queue.queued >> deframe.frame
    deframe.record >> decode.record
    decode.text >> show.text
}."#;
    let (session, effect) =
        TourSession::prepare("browser/queue", "browser-boot/queue", source, 3).unwrap();
    let effect = manifestation(effect);
    assert_eq!(effect.text.as_deref(), Some("CALLING"));
    assert_eq!(session.complete().unwrap().disposition, "completed");
}

#[test]
fn linguistic_structured_info_runs_through_the_same_browser_envelope() {
    let source = r#"plot language-lab {
    tokens: language/tokenize-four(material = { identity: "text/linguistic-specimen", language: "language/english", revision: "source/1", text: "Bright stars shine." })
    annotate: language/annotate-four(language-request = { language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty) })
    result: face/structured-info("Observation")

    tokens >> annotate >> result
}.
"#;
    let (session, effect) =
        TourSession::prepare("browser/tour-test", "browser-boot/tour-test", source, 4).unwrap();
    let effect = manifestation(effect);
    assert!(effect
        .text
        .as_deref()
        .is_some_and(|text| text.starts_with("4 linguistic annotations")));
    assert_eq!(
        effect.face_kind,
        conduit_semantic_catalog::STRUCTURED_FACE_KIND
    );
    assert_eq!(session.complete().unwrap().disposition, "completed");
}

#[test]
fn math_and_logic_families_use_the_same_generic_host_path() {
    let math = r#"plot math-lab {
    source: scalar/literal(1.5)
    scale: math/scale(2.0)
    result: face/scalar("Result")
    source >> scale >> result
}.
"#;
    let (math_session, math_effect) =
        TourSession::prepare("browser/tour-test", "browser-boot/tour-test", math, 5).unwrap();
    let math_effect = manifestation(math_effect);
    assert_eq!(math_effect.text.as_deref(), Some("3.000000"));
    assert_eq!(math_session.complete().unwrap().disposition, "completed");

    let logic = r#"plot logic-lab {
    source: boolean/literal(true)
    invert: logic/not
    result: face/bool-value("Result")
    source >> invert >> result
}.
"#;
    let (logic_session, logic_effect) =
        TourSession::prepare("browser/tour-test", "browser-boot/tour-test", logic, 6).unwrap();
    let logic_effect = manifestation(logic_effect);
    assert_eq!(logic_effect.text.as_deref(), Some("false"));
    assert_eq!(logic_session.complete().unwrap().disposition, "completed");
}

#[test]
fn typed_fanout_reconverges_without_tour_topology_code() {
    let source = r#"plot fanout-lab {
    source: scalar/literal(0.5)
    scaled: math/scale(2.0)
    quiet: math/deadband(0.6)
    compare: logic/compare("gt")
    result: face/bool-value("Result")

    source >> scaled >> compare.left
    source >> quiet >> compare.right
    compare.out >> result
}.
"#;
    let (session, effect) =
        TourSession::prepare("browser/tour-test", "browser-boot/tour-test", source, 7).unwrap();
    let effect = manifestation(effect);
    assert_eq!(effect.text.as_deref(), Some("true"));
    assert_eq!(effect.expanded_gears.len(), 5);
    assert_eq!(session.complete().unwrap().disposition, "completed");
}

#[test]
fn standing_browser_timer_drives_current_count_until_stop_in_one_kernel_play() {
    let source = r#"plot count-over-time {
    count: state/count(start = 0)
    show: face/count("Current count")
    clock: time/every(freq = 100ms)

    clock.tick >> count.bump
    count.value >> show.value
}
"#;
    let first = state_time_trace(source);
    let second = state_time_trace(source);
    assert_eq!(first, second);
    assert_eq!(
        first
            .0
            .iter()
            .filter(|event| event.starts_with("manifestation:"))
            .collect::<Vec<_>>(),
        vec![
            "manifestation:0:0",
            "manifestation:1:1",
            "manifestation:2:2",
            "manifestation:3:3",
            "manifestation:4:4",
        ]
    );
    assert_eq!(
        first
            .0
            .iter()
            .filter(|event| event.starts_with("timer:"))
            .count(),
        5
    );
    assert!(first
        .0
        .iter()
        .filter(|event| event.starts_with("timer:"))
        .all(|event| event.split(':').nth(1) == Some("100")));
    assert_eq!(first.1, (5, 5));

    let too_long = source.replace("100ms", "10001ms");
    let refusal = TourSession::prepare(
        "browser/tour-state-time",
        "browser-boot/tour-state-time",
        &too_long,
        20,
    )
    .err()
    .map(|error| refusal(error).category)
    .expect("an unadmitted browser timer duration refuses before Play");
    assert_eq!(refusal, "browser-bound");
}

fn state_time_trace(source: &str) -> (Vec<String>, (u32, u32)) {
    let (mut session, mut effect) = TourSession::prepare(
        "browser/tour-state-time",
        "browser-boot/tour-state-time",
        source,
        19,
    )
    .unwrap();
    let mut trace = Vec::new();
    loop {
        match effect {
            TourHostEffect::StemPrepare(_) => {
                panic!("non-Stem fixture requested member Seed preparation")
            }
            TourHostEffect::Manifestation(ref manifestation) => trace.push(format!(
                "manifestation:{}:{}",
                manifestation.text.as_deref().unwrap_or("missing"),
                manifestation.observation_sequence
            )),
            TourHostEffect::Timer(ref timer) => trace.push(format!(
                "timer:{}:{}",
                timer.duration_millis, timer.request_sequence
            )),
            TourHostEffect::ClockObservation(_)
            | TourHostEffect::CivilClockObservation(_)
            | TourHostEffect::AudioCue(_)
            | TourHostEffect::BodyDocument(_)
            | TourHostEffect::AudioIo(_)
            | TourHostEffect::PitchTone(_) => {
                panic!("unexpected clock or audio effect")
            }
            TourHostEffect::Snapshot(_) => panic!("timer fixture requested Resource storage"),
            TourHostEffect::KeyEvent(_) => panic!("timer fixture requested keyboard input"),
            TourHostEffect::PointerEvent(_) => panic!("timer fixture requested pointer input"),
            TourHostEffect::ButtonTransition(_) => {
                panic!("timer fixture requested button input")
            }
            TourHostEffect::ApplicationEvent(_) => {
                panic!("timer fixture requested application input")
            }
            TourHostEffect::TutorialPresenterRequest(_) => {
                panic!("timer fixture requested a tutorial Presenter")
            }
        }
        let progress = session.advance().unwrap();
        if trace
            .iter()
            .filter(|event| event.starts_with("manifestation:"))
            .count()
            == 5
        {
            let receipt = session.cancel().unwrap();
            assert_eq!(receipt.disposition, "cancelled");
            return (
                trace,
                (receipt.timer_completions, receipt.manifestation_completions),
            );
        }
        match progress {
            TourProgress::Effect(next) => effect = *next,
            TourProgress::Waiting { .. } | TourProgress::Cancellation { .. } => {
                panic!("serial fixture unexpectedly waits")
            }
            TourProgress::Receipt(receipt) => {
                panic!("standing timer ended before Stop: {receipt:?}")
            }
        }
    }
}

#[test]
fn pending_browser_timer_cancels_without_becoming_a_completed_tick() {
    let source = r#"plot count-over-time {
    count: state/count(start = 0)
    show: face/count("Current count")
    clock: time/every(freq = 100ms)

    clock.tick >> count.bump
    count.value >> show.value
}
"#;
    let (session, initial) = TourSession::prepare(
        "browser/tour-state-time-cancel",
        "browser-boot/tour-state-time-cancel",
        source,
        21,
    )
    .unwrap();
    assert!(matches!(initial, TourHostEffect::Timer(_)));
    let receipt = session.cancel().unwrap();
    assert_eq!(receipt.disposition, "cancelled");
    assert_eq!(receipt.timer_completions, 0);
    assert_eq!(receipt.manifestation_completions, 0);
}

#[test]
fn unchanged_morse_caller_substitutes_direct_and_nested_recursive_realizations() {
    let (direct_session, direct) = TourSession::prepare(
        "browser/tour-test",
        "browser-boot/tour-test",
        HELLO_LIGHT,
        10,
    )
    .unwrap();
    let direct = manifestation(direct);
    let (recursive_session, recursive) = TourSession::prepare_recursive(
        "browser/tour-test",
        "browser-boot/tour-test",
        HELLO_LIGHT,
        11,
    )
    .unwrap();
    let recursive = manifestation(recursive);

    assert_eq!(direct.source_document_id, recursive.source_document_id);
    assert_eq!(direct.checked_plot_id, recursive.checked_plot_id);
    assert_ne!(direct.expanded_plot_id, recursive.expanded_plot_id);
    assert_ne!(direct.plan_id, recursive.plan_id);
    assert_eq!(direct.segments, recursive.segments);
    assert_eq!(direct.unit_millis, recursive.unit_millis);
    assert_eq!(direct.realization, "direct");
    assert_eq!(recursive.realization, "recursive");
    assert!(direct.realization_backs.is_empty());
    assert_eq!(recursive.realization_backs.len(), 2);
    assert!(direct
        .expanded_gears
        .iter()
        .any(|gear| { gear.implementation_id == "browser/kernel-text-morse-direct@1" }));
    for kind in [
        conduit_text::TEXT_CHARACTERS_KIND,
        conduit_text::MORSE_LOOKUP_KIND,
        conduit_text::MORSE_INTERSPERSE_KIND,
        conduit_text::MORSE_FLATTEN_KIND,
        conduit_text::MORSE_SYMBOLS_TO_PATTERN_KIND,
    ] {
        assert!(recursive
            .expanded_gears
            .iter()
            .any(|gear| gear.kind_id == kind));
    }
    assert_eq!(direct_session.complete().unwrap().disposition, "completed");
    assert_eq!(
        recursive_session.complete().unwrap().disposition,
        "completed"
    );
}

#[test]
fn semantic_kind_without_browser_installation_refuses_before_play() {
    let source = r#"plot missing-installation {
    source: text/literal("hello")
    result: face/text("Message")
    unavailable: layout/inset
    source >> result
}
"#;
    let message = TourSession::prepare("browser/tour-test", "browser-boot/tour-test", source, 3)
        .err()
        .expect("uninstalled semantic Kind refuses");
    let refusal = refusal(message);
    assert_eq!(refusal.disposition, "refused-before-play");
    assert_eq!(refusal.category, "missing-implementation-or-placement");
}

#[test]
fn newly_installed_logic_select_executes_through_the_generic_host() {
    let select = r#"plot browser-select {
    selector: boolean/literal(true)
    when_false: scalar/literal(1.0)
    when_true: scalar/literal(2.0)
    choose: logic/select
    show: face/scalar("Result")
    selector.value >> choose.selector
    when_false.value >> choose.when-false
    when_true.value >> choose.when-true
    choose.out >> show.value
}.
"#;
    let (session, effect) =
        TourSession::prepare("browser/select", "browser/select-boot", select, 31).unwrap();
    assert_eq!(manifestation(effect).text.as_deref(), Some("2.000000"));
    assert_eq!(session.complete().unwrap().disposition, "completed");
}

#[test]
fn exact_type_mismatch_refuses_before_play_as_source_contract_error() {
    let source = r#"plot wrong-type {
    source: scalar/literal(1.0)
    invert: logic/not
    result: face/bool-value("Result")
    source >> invert >> result
}
"#;
    let message = TourSession::prepare("browser/tour-test", "browser-boot/tour-test", source, 12)
        .err()
        .expect("mismatched exact ports refuse");
    assert_eq!(refusal(message).category, "type-or-source");
}

#[test]
fn browser_gear_bound_refuses_before_play() {
    let mut source = String::from("plot too-large {\n source: text/literal(\"x\")\n");
    for index in 0..15 {
        source.push_str(&format!(" step{index}: text/upper\n"));
    }
    source.push_str(" result: face/text(\"Uppercase result\")\n source");
    for index in 0..15 {
        source.push_str(&format!(" >> step{index}"));
    }
    source.push_str(" >> result\n}\n");
    let message = TourSession::prepare("browser/tour-test", "browser-boot/tour-test", &source, 13)
        .err()
        .expect("seventeen Gears exceed the exact sixteen-Gear profile");
    let refusal = refusal(message);
    assert_eq!(refusal.disposition, "refused-before-play");
    assert_eq!(refusal.category, "browser-bound");
}

#[test]
fn browser_cord_bound_refuses_before_play() {
    let mut source = String::from("plot too-connected {\n source: scalar/literal(1.0)\n");
    for index in 0..13 {
        source.push_str(&format!(" compare{index}: logic/compare(\"gt\")\n"));
    }
    for index in 0..13 {
        source.push_str(&format!(
            " source >> compare{index}.left\n source >> compare{index}.right\n"
        ));
    }
    source.push_str("}\n");
    let message = TourSession::prepare("browser/tour-test", "browser-boot/tour-test", &source, 14)
        .err()
        .expect("twenty-six Cords exceed the exact twenty-four-Cord profile");
    assert_eq!(refusal(message).category, "browser-bound");
}

#[test]
fn semantic_value_bound_refuses_before_play() {
    let oversized = "x".repeat(conduit_text::MAX_TEXT_BYTES as usize + 1);
    let source = format!(
        "plot too-much-text {{\n source: text/literal(\"{oversized}\")\n result: face/text(\"Message\")\n source >> result\n}}\n"
    );
    let message = TourSession::prepare("browser/tour-test", "browser-boot/tour-test", &source, 15)
        .err()
        .expect("text beyond its exact semantic value bound refuses");
    assert!(message.contains("CND-FRM-040"));
    assert_eq!(refusal(message).category, "type-or-source");
}

#[test]
fn missing_resource_and_authority_are_distinct_pre_play_refusals() {
    let (startup, catalog) = catalogs().unwrap();
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(HELLO_LIGHT),
        &startup,
    )
    .unwrap();
    let expanded = conduit_plot::expand_canonical_plot(&checked, "hello-light", &catalog).unwrap();

    let mut without_resource = advertisement(
        conduit_core::HostId::from("browser/tour-test"),
        conduit_core::BootId::from("browser-boot/tour-test"),
    );
    without_resource.resources.clear();
    let resource_error = planning_error(&expanded, &without_resource);
    assert_eq!(refusal(resource_error).category, "resource");

    let mut without_authority = advertisement(
        conduit_core::HostId::from("browser/tour-test"),
        conduit_core::BootId::from("browser-boot/tour-test"),
    );
    let indicator = without_authority
        .capabilities
        .iter_mut()
        .find(|offer| offer.kind_id.as_str() == conduit_semantic_catalog::INDICATOR_FACE_KIND)
        .unwrap();
    indicator.authority_requirements = vec![conduit_core::present_authority_requirement(
        indicator.kind_id.clone(),
    )];
    let authority_error = planning_error(&expanded, &without_authority);
    assert_eq!(refusal(authority_error).category, "authority");
}

fn planning_error(
    expanded: &conduit_plot::ExpandedCanonicalPlot,
    host: &conduit_core::HostAdvertisement,
) -> String {
    let hosts = core::slice::from_ref(host);
    let placements = match default_expanded_placements(expanded, hosts) {
        Ok(placements) => placements,
        Err(error) => return format!("place negative-proof Plot: {error:?}"),
    };
    plan_expanded_canonical_with_options(
        expanded,
        hosts,
        &placements,
        &local_bases(),
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: crate::installed_browser::MAXIMUM_BROWSER_VALUE_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
    )
    .err()
    .map(|error| format!("plan negative-proof Plot: {error:?}"))
    .expect("negative proof must refuse")
}
