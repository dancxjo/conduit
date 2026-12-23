//! The owner supplies continuity from its retained Play and monotonic clock.
use super::{host, Owner};
use conduit_plot::PortableExpressionProgram;
use host::body_execution::spoken_encounter::OwnerEncounter;
use host::body_execution::spoken_follow_up::PreparedSpokenFollowUp;
use std::time::Instant;

#[path = "familiarity_introduction_tests.rs"]
mod familiarity_introduction;

const FOLLOW: &str = include_str!("../../../../plots/live-conversation/follow-up.conduit");
const ENCOUNTER: &str = include_str!("../../../../plots/live-conversation/encounter.conduit");

fn program(source: &str, entry: &str) -> PortableExpressionProgram {
    let expanded = crate::plot_source::parse(source)
        .unwrap()
        .expand_named_for_authoring(entry)
        .unwrap();
    let [gear] = expanded.expanded.gears.as_slice() else {
        panic!("expected one expression")
    };
    let conduit_core::ConfigurationValue::Text(hex) = &gear.configuration[0].value else {
        panic!("expected checked program")
    };
    PortableExpressionProgram::from_canonical_hex(hex).unwrap()
}

pub(super) fn prepare(
    owner: &Owner,
    given: &str,
    aliases: &[&str],
) -> OwnerEncounter<PreparedSpokenFollowUp> {
    OwnerEncounter::prepare(
        &owner.session,
        given,
        aliases,
        &program(ENCOUNTER, "spoken-encounter"),
        &program(FOLLOW, "spoken-follow-up"),
    )
    .unwrap()
}

#[test]
fn spoken_follow_up_is_source_timed_and_play_scoped() {
    use host::body_execution::spoken_follow_up::FollowUpRefusal;
    use std::time::Duration;
    let play: conduit_core::ActivePlayId = "play/current".into();
    let other = "play/other".into();
    let start = Instant::now();
    assert!(matches!(
        PreparedSpokenFollowUp::prepare(&program(ENCOUNTER, "spoken-encounter")),
        Err(FollowUpRefusal::Contract)
    ));
    let count = FOLLOW.replace("Duration", "Count").replace("30s", "30000");
    assert!(matches!(
        PreparedSpokenFollowUp::prepare(&program(&count, "spoken-follow-up")),
        Err(FollowUpRefusal::Contract)
    ));
    for (source, limit) in [
        (FOLLOW.to_string(), Duration::from_secs(30)),
        (FOLLOW.replace("30s", "30000ms"), Duration::from_secs(30)),
        (FOLLOW.replace("30s", "1250ms"), Duration::from_millis(1250)),
        (FOLLOW.replace("30s", "750us"), Duration::from_micros(750)),
    ] {
        let mut state = PreparedSpokenFollowUp::prepare(&program(&source, "spoken-follow-up"))
            .unwrap()
            .bind(play.clone());
        let end = start + limit;
        let before = end - Duration::from_nanos(1);
        assert!(!state.current(&play, start).unwrap());
        assert!(state.admitted(&other, start).is_err());
        state.admitted(&play, start).unwrap();
        assert!(!state.current(&other, before).unwrap());
        assert!(state.current(&play, before).unwrap());
        assert!(!state.current(&play, end).unwrap());
        assert_eq!(
            state.current(&play, before),
            Err(FollowUpRefusal::ClockRegression)
        );
        assert_eq!(
            state.admitted(&play, before),
            Err(FollowUpRefusal::ClockRegression)
        );
        assert!(!state.current(&play, end).unwrap());
        state.admitted(&play, end).unwrap();
        assert_eq!(
            state.current(&play, before),
            Err(FollowUpRefusal::ClockRegression)
        );
        assert!(state.current(&play, end).unwrap());
    }
}

#[test]
fn half_duplex_reply_preserves_one_source_timed_listening_window() {
    use host::body_execution::spoken_follow_up::FollowUpRefusal::*;
    use std::time::Duration;
    let play: conduit_core::ActivePlayId = "play/active".into();
    let other = "play/other".into();
    let mut state = PreparedSpokenFollowUp::prepare(&program(FOLLOW, "spoken-follow-up"))
        .unwrap()
        .bind(play.clone());
    let start = Instant::now();
    let drain = start + Duration::from_secs(45);
    let end = drain + Duration::from_secs(30);
    assert_eq!(state.wait_for_reply(&play), Err(UnexpectedReply));
    state.admitted(&play, start).unwrap();
    assert_eq!(state.wait_for_reply(&other), Err(WrongPlay));
    state.wait_for_reply(&play).unwrap();
    assert_eq!(state.current(&play, drain), Err(ReplyPending));
    assert_eq!(state.admitted(&play, drain), Err(ReplyPending));
    assert_eq!(state.resume_listening(&other, drain), Err(WrongPlay));
    assert_eq!(
        state.resume_listening(&play, start - Duration::from_nanos(1)),
        Err(ClockRegression)
    );
    state.resume_listening(&play, drain).unwrap();
    assert_eq!(state.resume_listening(&play, end), Err(UnexpectedReply));
    assert_eq!(state.wait_for_reply(&play), Err(UnexpectedReply));
    assert!(state.current(&play, end - Duration::from_nanos(1)).unwrap());
    assert!(!state.current(&play, end).unwrap());
    assert_eq!(state.resume_listening(&play, end), Err(UnexpectedReply));
    state.admitted(&play, end).unwrap();
    assert!(state.current(&play, end).unwrap());
    assert_eq!(state.wait_for_reply(&play), Err(UnexpectedReply));
}

#[test]
fn prepared_address_cannot_cross_a_signed_rename_or_bind_without_a_play() {
    use conduit_body::{BodyRenameRequest, BODY_RENAME_REQUEST_SCHEMA};
    use host::body_execution::spoken_encounter::EncounterRefusal;
    let (root, mut owner) = super::named_fixture("Pete Oakesworth");
    assert!(matches!(
        prepare(&owner, "Pete", &[]).bind(&owner.session),
        Err(EncounterRefusal::NoPlay)
    ));
    assert!(matches!(
        OwnerEncounter::prepare(
            &owner.session,
            "Pete",
            &["pete"],
            &program(ENCOUNTER, "spoken-encounter"),
            &program(FOLLOW, "spoken-follow-up")
        ),
        Err(EncounterRefusal::Names(
            conduit_text::AddressConfigurationError::DuplicateName
        ))
    ));
    let pending = prepare(&owner, "Pete", &["Buddy"]);
    let ad = owner.host.advertisement();
    let evidence = owner.session.evidence();
    let mut request = BodyRenameRequest {
        schema: BODY_RENAME_REQUEST_SCHEMA.into(),
        body_id: evidence.body_id.clone(),
        host_id: ad.host_id.clone(),
        boot_id: ad.boot_id.clone(),
        expected_sequence: evidence.last_sequence(),
        nonce: [3; 32],
        new_name: "Robin".into(),
        attribution: "isolated encounter test".into(),
        signature: vec![],
    };
    // Fixture-only Ed25519 key pair.
    request.sign(&[17; 32]);
    let authorized = request
        .authorize(&[
            208, 74, 178, 50, 116, 43, 180, 171, 58, 19, 104, 189, 70, 21, 228, 230, 208, 34, 74,
            183, 26, 1, 107, 175, 133, 32, 163, 50, 201, 119, 135, 55,
        ])
        .unwrap();
    owner
        .session
        .rename(&authorized, &ad.host_id, &ad.boot_id)
        .unwrap();
    assert!(matches!(
        pending.bind(&owner.session),
        Err(EncounterRefusal::NameChanged)
    ));
    std::fs::remove_dir_all(root).unwrap();
}

// A qualified clip exercises the spoken Mask without claiming a
// microphone capture or acknowledging any speaker output.
pub(super) fn read_property(
    face: &conduit_face::Face,
    show: &conduit_face::MaskShow,
    input: &super::PreparedTurn,
    (property, output): (&str, Option<&super::room::Output>),
    sequence: u64,
    current: &mut OwnerEncounter<host::body_execution::spoken_follow_up::ActiveSpokenFollowUp>,
    owner: &Owner,
) -> bool {
    use conduit_std_host::spoken_face_mask::{
        SpokenDelivery, SpokenFaceSession, SpokenTurnOutcome,
    };
    use host::body_execution::spoken_encounter::{OwnerSpokenRoute, SpokenObservation};
    if sequence == 1 {
        assert_unadmitted_stays_closed(current, owner, face, show);
    }
    let encounter = current.turn(&owner.session, Instant::now()).unwrap();
    if sequence == 1 {
        assert!(!encounter.current_follow_up);
        for (prefix, index) in [("Pete", 0), ("Pete Oakesworth", 1), ("Buddy", 2)] {
            assert_eq!(
                encounter
                    .addresses
                    .detect_borrowed(&format!("{prefix}, what time is it?"))
                    .unwrap(),
                Some((index, "what time is it?"))
            );
        }
        assert_eq!(
            encounter
                .addresses
                .detect_borrowed("Oakesworth, what time is it?")
                .unwrap(),
            None
        );
    }
    let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    assert!(reader.next_segment().unwrap().is_none());
    let turn = input.qualified_turn();
    let event = conduit_tongues::decode_recognition_event(turn.user_event().unwrap()).unwrap();
    let message = conduit_tongues::committed_user_message(&event)
        .unwrap()
        .unwrap();
    let subject = format!("body/{}", face.basis.body_id.as_ref().unwrap().as_str());
    let canonical = face
        .properties
        .iter()
        .find(|p| p.subject == subject && p.name == conduit_face::BODY_CANONICAL_NAME_PROPERTY)
        .unwrap();
    let conduit_face::FacePropertyValue::Text(name) = &canonical.value else {
        panic!("missing name")
    };
    assert_eq!(name, "Pete Oakesworth");
    let addressed = encounter
        .addresses
        .detect_spoken_borrowed(&message.text)
        .unwrap()
        .is_some_and(|(_, request)| !request.trim().is_empty());
    if sequence == 2 && output.is_some() {
        assert!(encounter.current_follow_up && !addressed);
    }
    let routed = current
        .route(
            &owner.session,
            &mut reader,
            SpokenObservation {
                face,
                show,
                turn: &turn,
                sequence,
                now: Instant::now(),
            },
        )
        .unwrap();
    if sequence == 1 && output.is_some() && !addressed {
        assert!(matches!(routed, OwnerSpokenRoute::PerceptionOnly));
        assert!(reader.take_text_readout().unwrap().is_none());
        assert!(
            !current
                .turn(&owner.session, Instant::now())
                .unwrap()
                .current_follow_up
        );
        eprintln!("Perception only before address: {:?}", message.text);
        return false;
    }
    assert!(addressed || (sequence == 2 && output.is_some()));
    assert!(
        matches!(routed, OwnerSpokenRoute::Reading(_)),
        "expected reading for {:?}",
        message.text
    );
    assert!(
        current
            .turn(&owner.session, Instant::now())
            .unwrap()
            .current_follow_up
    );
    // A new reader for the same Show cannot replay an admitted reading.
    // Its future timestamp must neither expire nor extend the encounter.
    for replay in [sequence, sequence - 1] {
        let mut refreshed = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
        assert!(matches!(
            current.route(
                &owner.session,
                &mut refreshed,
                SpokenObservation {
                    face,
                    show,
                    turn: &turn,
                    sequence: replay,
                    now: Instant::now() + std::time::Duration::from_secs(60),
                }
            ),
            Err(host::body_execution::spoken_encounter::EncounterRefusal::StaleObservation)
        ));
        assert!(refreshed.take_text_readout().unwrap().is_none());
    }
    assert!(
        current
            .turn(&owner.session, Instant::now())
            .unwrap()
            .current_follow_up
    );
    if let Some(lab) = output {
        let readout = reader.take_text_readout().unwrap().unwrap();
        assert_eq!(readout.show_id, show.show_id.as_str());
        assert_eq!(readout.face_revision, face.revision);
        let [text] = readout.clauses.as_slice() else {
            panic!("one property expected")
        };
        if property == conduit_face::BODY_CANONICAL_NAME_PROPERTY {
            assert_eq!(text, "My name is Pete Oakesworth.");
        } else {
            assert_eq!(property, "local-time");
            assert!(text.starts_with("It is "));
        }
        eprintln!("Resident {property} reading: {text:?}");
        lab.send(sequence, 0, text);
        return true;
    }
    let packet = reader.next_segment().unwrap().unwrap();
    assert_eq!(packet.show_id, show.show_id.as_str());
    assert_eq!(packet.face_revision, face.revision);
    let Some(conduit_face::FaceUtteranceProvenance::Property(reference)) = packet.clause_provenance
    else {
        panic!("reading lacks property provenance")
    };
    assert_eq!(face.properties[*reference.index() as usize].name, property);
    if property == conduit_face::BODY_CANONICAL_NAME_PROPERTY {
        assert_eq!(packet.segment.text, "My name is Pete Oakesworth.");
    }
    eprintln!("Resident {property} reading: {:?}", packet.segment.text);
    let receipt = reader
        .acknowledge(SpokenDelivery::Cancelled)
        .unwrap()
        .unwrap();
    assert_eq!(receipt.outcome, SpokenTurnOutcome::Cancelled);
    true
}

fn assert_unadmitted_stays_closed(
    current: &mut OwnerEncounter<host::body_execution::spoken_follow_up::ActiveSpokenFollowUp>,
    owner: &Owner,
    face: &conduit_face::Face,
    show: &conduit_face::MaskShow,
) {
    use host::body_execution::spoken_encounter::{
        EncounterRefusal, OwnerSpokenRoute, SpokenObservation,
    };
    let mut reader =
        host::spoken_face_mask::SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    for (sequence, text) in [
        (7, "An unrelated remark."),
        (8, "Pete, discuss this idea."),
        (9, "Pete, continue."),
    ] {
        let input = super::controlled::controlled_turn(text, sequence);
        let turn = input.qualified_turn();
        let observation = SpokenObservation {
            face,
            show,
            turn: &turn,
            sequence,
            now: Instant::now(),
        };
        let mut foreign = face.clone();
        foreign.basis.wake_id = None;
        assert!(matches!(
            current.route(
                &owner.session,
                &mut reader,
                SpokenObservation {
                    face: &foreign,
                    ..observation
                }
            ),
            Err(EncounterRefusal::WrongFace)
        ));
        match current
            .route(&owner.session, &mut reader, observation)
            .unwrap()
        {
            OwnerSpokenRoute::PerceptionOnly if sequence == 7 => {}
            OwnerSpokenRoute::Chat(_pending) if sequence == 8 => {}
            OwnerSpokenRoute::Chat(pending) if sequence == 9 => {
                let mut stale = show.clone();
                stale.face_revision += 1;
                assert!(pending
                    .submit(
                        &owner.session,
                        owner.current_chat_contribution().unwrap().unwrap(),
                        face,
                        &stale,
                        owner.runtime_chat.as_ref().unwrap(),
                    )
                    .is_err());
            }
            _ => panic!("unexpected admission for {text}"),
        }
        assert!(
            !current
                .turn(&owner.session, Instant::now())
                .unwrap()
                .current_follow_up
        );
        assert_eq!(owner.local_face_snapshot().unwrap().revision, face.revision);
    }
}

#[path = "familiarity_display_tests.rs"]
mod familiarity_display;

#[path = "familiarity_query_tests.rs"]
mod familiarity_query;
#[path = "familiarity_sample_tests.rs"]
mod familiarity_sample;
