//! Bind a controlled ASR result to PCM and submit through the current Chat Show.
use super::*;
use conduit_std_host as host;
#[path = "controlled_action.rs"]
pub(super) mod controlled;

pub(super) fn submit_question(
    committed: &conduit_std_host::CommittedForeValue<'_>,
    face: &Face,
    ingress: &BodyLiveForeQueue,
    text: &str,
    sequence: u64,
    mut captured: Option<(
        &room::Capture,
        &mut room_encounter::Encounter,
        &mut room::Room,
    )>,
) -> Result<Option<String>, String> {
    use host::spoken_face_mask::{SpokenFaceSession, SpokenRecognitionInteraction};
    let show = face_fixture::available_mask_show(face);
    let play = &committed.scope().play.active_play_id;
    let now = Instant::now();
    let action = match captured.as_mut() {
        Some((capture, encounter, observer)) => {
            let ordinal = sequence + observer.readings as u64;
            let turn = capture.turn.qualified_turn();
            let mut mask =
                SpokenFaceSession::new(face.clone(), show.clone()).map_err(|e| format!("{e:?}"))?;
            let route = mask
                .route_encounter(face, &show, &turn, encounter.turn(play, now), sequence)
                .map_err(|e| format!("{e:?}"))?;
            match route {
                SpokenRecognitionInteraction::Chat(action) => {
                    if matches!(capture.source, room::Source::Readdress) {
                        let expected = match ordinal {
                            0 => "hey pete what is the capital of japan",
                            1 => "hey pete what is the capital of france",
                            2 => "what about italy",
                            _ => return Err("unexpected renewal turn".into()),
                        };
                        verify_cue(&action.message().text, expected)?;
                        eprintln!("Complete renewal cue confirmed at ordinal {ordinal}");
                    } else if !matches!(capture.source, room::Source::Participant) {
                        verify_room_address(&action.message().text, ordinal, &encounter.names)?;
                    }
                    if matches!(capture.source, room::Source::Regression) {
                        if ordinal == 0 {
                            return Err("expected deterministic first reading".into());
                        }
                        verify_ice_cue(&action.message().text)?;
                        eprintln!("Whisper recovered all six follow-up words in order");
                    } else if matches!(capture.source, room::Source::ContextTrial) && ordinal > 0 {
                        verify_context_cue(ordinal, &action.message().text)?;
                        eprintln!("Whisper recovered the complete context follow-up {ordinal}");
                    }
                    action
                }
                SpokenRecognitionInteraction::Reading(result) if ordinal == 0 && result.reading => {
                    let readout = mask
                        .take_text_readout()
                        .map_err(|e| format!("{e:?}"))?
                        .ok_or("missing readout")?;
                    let text = readout.clauses.join(" ");
                    if matches!(capture.source, room::Source::Regression) {
                        assert!(text.contains("Pete Oakesworth"));
                    }
                    observer.read_initial(&text)?;
                    encounter.accepted(play, now);
                    return Ok(None);
                }
                _ => return Err("no eligible Chat action or initial reading".into()),
            }
        }
        None => controlled::controlled_turn(text, sequence).action(face, &show, sequence)?,
    };
    let unstarted = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        committed.scope().fragment,
        "human",
        RunControl::default(),
        1,
        1,
    )
    .unwrap();
    assert!(action
        .submit_to_chat_input(committed, &show, &unstarted)
        .is_err());
    assert_eq!(unstarted.status().queue_accepted, 0);
    assert_eq!(
        action.submit_to_chat_input(committed, &show, ingress)?,
        BodyLiveForeAdmission::Accepted { sequence }
    );
    if let Some((_, encounter, _)) = captured {
        encounter.accepted(play, now);
    }
    Ok(Some(action.message().turn_identity.clone()))
}

fn connected_face() -> Face {
    use conduit_chat::{ChatConnectionState, ChatFaceConfiguration, ChatFaceState};
    let mut chat = ChatFaceState::new(ChatFaceConfiguration {
        title: "Chat".into(),
        history_label: "History".into(),
        input_label: "Message".into(),
        submit_label: "Send".into(),
        status_label: "Connection".into(),
        maximum_history_items: 16,
        maximum_message_bytes: 256,
    })
    .unwrap();
    chat.set_connection(ChatConnectionState::Connected).unwrap();
    chat.face().unwrap()
}

#[test]
fn physical_encounter_opens_only_on_admission_and_expires_at_the_plot_boundary() {
    let face = connected_face();
    let show = face_fixture::available_mask_show(&face);
    let mut encounter = room_encounter::Encounter::prepare("Pete Oakesworth");
    let play = conduit_core::ActivePlayId::from("play/room");
    let now = Instant::now();
    let text = "Hey, Pete, tell me about Mars.";
    let addressed = controlled::controlled_turn(text, 0);
    let question = controlled::controlled_turn("And Venus?", 1);
    let provisional = addressed
        .route(&face, &show, 0, Some(encounter.turn(&play, now)))
        .unwrap();
    assert_eq!(provisional.message().text, text);
    assert!(question
        .route(&face, &show, 1, Some(encounter.turn(&play, now)))
        .is_err());
    encounter.accepted(&play, now);
    for (seconds, eligible) in [(29, true), (30, false)] {
        let at = now + std::time::Duration::from_secs(seconds);
        let result = question.route(&face, &show, 1, Some(encounter.turn(&play, at)));
        assert_eq!(result.is_ok(), eligible);
    }
    let later = now + std::time::Duration::from_secs(32);
    let fresh = controlled::controlled_turn("Pete, what about Jupiter?", 2);
    assert!(fresh
        .route(&face, &show, 1, Some(encounter.turn(&play, later)))
        .is_ok());
    assert!(question
        .route(&face, &show, 1, Some(encounter.turn(&play, later)))
        .is_err());
    encounter.accepted(&play, later);
    let next = controlled::controlled_turn("And Saturn?", 3);
    assert!(next
        .route(&face, &show, 2, Some(encounter.turn(&play, later)))
        .is_ok());
}

#[test]
fn spoken_action_keeps_exact_capture_interval_without_publishing_audio() {
    let face = connected_face();
    let show = face_fixture::available_mask_show(&face);
    let first = controlled::controlled_turn("Hello", 1);
    let action = first.action(&face, &show, 1).unwrap();
    let interval = action.interval();
    assert_eq!(interval, first.qualified_turn().interval());
    assert_eq!(format!("{interval:?}"), "RecognitionInterval(..)");
    let later = controlled::controlled_turn("Hello", 2);
    assert_ne!(interval, later.qualified_turn().interval());
    let changed = controlled::controlled_samples("Hello", 1, &[1001; 160]);
    assert_ne!(interval, changed.qualified_turn().interval());
    let other_words = controlled::controlled_turn("Hallo", 1);
    assert_eq!(interval, other_words.qualified_turn().interval());
    assert_eq!(action.message().text, "Hello");
}

// Reject unrelated intervals before creating a Chat action. The ordinary
// submission path still validates the exact action against the current Show.
pub(super) fn verify_unaddressed_cue(capture: &controlled::PreparedTurn) {
    let turn = capture.qualified_turn();
    let event = conduit_tongues::decode_recognition_event(turn.user_event().unwrap()).unwrap();
    let message = conduit_tongues::committed_user_message(&event)
        .unwrap()
        .unwrap();
    verify_cue(&message.text, "what is the capital of spain").unwrap();
    eprintln!("Complete unaddressed cue confirmed after expiry");
}

pub(super) fn has_address(
    capture: &controlled::PreparedTurn,
    names: &conduit_text::AddressSet,
) -> bool {
    let turn = capture.qualified_turn();
    let Some(bytes) = turn.user_event() else {
        return false;
    };
    let event = conduit_tongues::decode_recognition_event(bytes).unwrap();
    let message = conduit_tongues::committed_user_message(&event)
        .unwrap()
        .unwrap();
    verify_room_address(&message.text, 0, names).is_ok()
}

#[test]
fn unrelated_intervals_do_not_authorize_the_next_question() {
    let names = conduit_text::AddressSet::for_person("Sam", "Sam Green", &["Buddy"]).unwrap();
    for (index, (text, accepted)) in [
        ("Is anyone there?", false),
        ("Hey, Pete!", false),
        ("What time is it?", false),
        ("Pete, are you there?", false),
        ("Sam Green", false),
        ("Sam, are you there?", true),
        ("Sam Green, are you there?", true),
        ("Buddy, are you there?", true),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            has_address(&controlled::controlled_turn(text, index as u64), &names),
            accepted
        );
    }
}

// This checks what the two lab cues demonstrated. It is not the resident
// encounter policy, which may also accept an addressed second turn.
fn verify_room_address(
    text: &str,
    sequence: u64,
    addresses: &conduit_text::AddressSet,
) -> Result<(), String> {
    let addressed = addresses
        .detect_spoken_borrowed(text)
        .map_err(|e| format!("{e:?}"))?;
    match (sequence, addressed) {
        (0, Some((_, request))) if !request.trim().is_empty() => Ok(()),
        (1.., None)
            if sequence < u64::from(conduit_ai::MAXIMUM_GENERATED_TURNS)
                && !text.trim().is_empty() =>
        {
            Ok(())
        }
        _ => Err("expected an addressed first turn and an unaddressed follow-up".into()),
    }
}

#[test]
fn room_requires_a_complete_first_address_and_independent_follow_up() {
    let names = room_encounter::Encounter::prepare("Pete Oakesworth").names;
    for text in [
        "Pete, can you hear me?",
        "Pete Oakesworth, can you hear me?",
        "Hey Pete, are you there?",
        "Hey, Pete, are you there?",
    ] {
        assert!(verify_room_address(text, 0, &names).is_ok());
        assert!(verify_room_address(text, 1, &names).is_err());
    }
    for text in ["Peter, listen", "I saw Pete", "Pete", "Where are you?"] {
        assert!(verify_room_address(text, 0, &names).is_err());
    }
    assert!(verify_room_address("Why?", 1, &names).is_ok());
    assert!(verify_room_address("", 1, &names).is_err());
    for sequence in 1..u64::from(conduit_ai::MAXIMUM_GENERATED_TURNS) {
        assert!(verify_room_address("Why?", sequence, &names).is_ok());
    }
    assert!(
        verify_room_address("Why?", conduit_ai::MAXIMUM_GENERATED_TURNS.into(), &names).is_err()
    );
}

// Verify the independently spoken test cue. Never supply its words to the model.
fn verify_ice_cue(text: &str) -> Result<(), String> {
    verify_cue(text, "why does ice float in water")
}

fn verify_context_cue(ordinal: u64, text: &str) -> Result<(), String> {
    let expected = match ordinal {
        1 => "and what about france",
        2 => "what about italy",
        3 => "and germany",
        _ => return Err("unexpected context follow-up".into()),
    };
    verify_cue(text, expected)
}

fn verify_cue(text: &str, expected: &str) -> Result<(), String> {
    let mut words = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty());
    for expected in expected.split_ascii_whitespace() {
        if !words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case(expected))
        {
            return Err(format!("follow-up cue missing or changed word {expected}"));
        }
    }
    if words.next().is_some() {
        return Err("extra speech after follow-up cue".into());
    }
    Ok(())
}

#[test]
fn follow_up_rejects_a_lost_opening_word() {
    assert!(verify_ice_cue("Why does ice float in water?").is_ok());
    assert!(verify_ice_cue("Does ice float in water?").is_err());
    assert!(verify_ice_cue("Why does ice float?").is_err());
    assert!(verify_ice_cue("Why does ice float in water? Again.").is_err());
}

#[test]
fn context_trial_requires_the_complete_follow_up_in_its_own_turn() {
    for (ordinal, full, clipped) in [
        (1, "And what about France?", "What about France?"),
        (2, "What about Italy?", "About Italy?"),
        (3, "And Germany?", "Germany?"),
    ] {
        assert!(verify_context_cue(ordinal, full).is_ok());
        assert!(verify_context_cue(ordinal, clipped).is_err());
        assert!(verify_context_cue(ordinal + 1, full).is_err());
    }
}

#[test]
fn delayed_observation_requires_the_original_producer_and_exact_clip() {
    use host::hosted_microphone::FiniteCaptureSource;
    let producer = |boot: &str| {
        let play = conduit_core::bind_active_play(
            &"proof/plan".into(),
            &"proof/microphone".into(),
            &boot.into(),
            1,
        );
        FiniteCaptureSource::bind(&play, &"proof/capture".into()).unwrap()
    };
    let active = producer("boot/first");
    let replaced = producer("boot/second");
    let clip = |source: FiniteCaptureSource, sequence, sample| {
        controlled::controlled_on_clock("Hello", sequence, &[sample; 160], source.clock())
    };
    let face = connected_face();
    let show = face_fixture::available_mask_show(&face);
    let first = clip(active, 1, 1000);
    let action = first.action(&face, &show, 1).unwrap();
    let identity = action.message().turn_identity.clone();
    assert!(action.clone().into_captured_turn(replaced).is_none());
    let captured = action.into_captured_turn(active).unwrap();
    for (source, sequence, sample, expected) in [
        (active, 2, 1000, None),
        (active, 1, 1001, None),
        (replaced, 1, 1000, None),
        (active, 1, 1000, Some(identity.as_str())),
    ] {
        let input = clip(source, sequence, sample);
        let interval = source.qualify(input.qualified_turn().interval()).unwrap();
        assert_eq!(captured.turn_for(interval), expected);
    }
}
