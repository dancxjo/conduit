//! A temporary owner journal and a real explicitly selected model. No live installation writes.
use super::*;
use conduit_std_host as host;
#[path = "../../../../targets/std/tests/committed_chat_face_stream/controlled_action.rs"]
mod controlled;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use conduit_std_host::{
    hosted_local_model::{resource_offers, HostedLocalModelAdapter},
    StdHost, StdHostConfig,
};
use conduit_std_offers::installed_model as model;
use std::time::{Duration, Instant};

fn prepare(
    config: StdHostConfig,
    root: &std::path::Path,
    weather: &std::net::TcpListener,
) -> StdHost {
    use crate::{
        cli::{Cli, Command, HostCommand, HostServiceCommand},
        durable_host::{
            read_installation, selected_host_configuration, selected_model, write_json_atomic,
        },
    };
    use clap::Parser;
    let cli = Cli::try_parse_from([
        "conduit",
        "host",
        "service",
        "install",
        "release.json",
        "--state-dir",
        "fixture",
        "--selected-model",
        &std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap(),
        "--model-endpoint",
        &std::env::var("CONDUIT_PROOF_OLLAMA").unwrap(),
        "--model-memory-mib",
        "4096",
        "--model-profile",
        "stream-generate-turns",
    ])
    .unwrap();
    let Some(Command::Host {
        command:
            Some(HostCommand::Service {
                command: HostServiceCommand::Install { model, .. },
            }),
    }) = cli.command
    else {
        panic!("installed model options")
    };
    let selected_model::Change::Replace(selection) = selected_model::change(model).unwrap() else {
        panic!("explicit model selection")
    };
    let adapter = selection.initialize().unwrap();
    let offer = adapter.offer();
    let mut equipment = format!(
        "  base = {{kind: {:?}, implementation: {:?}, initialization: {{model_content_identity: {:?}}}}}\n  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
        model::BASE, model::LOCAL_MODEL_IMPLEMENTATION, offer.identity.model_content_identity,
        model::LLM_STREAM_GENERATE_TURNS_KIND, model::LOCAL_MODEL_IMPLEMENTATION,
    );
    for resource in resource_offers(&offer.limits) {
        let scale = match resource.class_id.as_str() {
            model::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
            model::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
            _ => 1,
        };
        equipment.push_str(&format!(
            "  need = {{id: {:?}, class: {:?}, slots: {}, bytes: {}}}\n",
            resource.pool_id.as_str(),
            resource.class_id.as_str(),
            resource.capacity_units,
            u64::from(resource.capacity_units) * scale
        ));
    }
    for capability in conduit_std_offers::resident_chat_processing_offers()
        .into_iter()
        .chain([
            conduit_std_offers::resident_chat_face_offer(),
            conduit_std_offers::body_conversation_context_std_offer(),
        ])
    {
        equipment.push_str(&format!(
            "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
            capability.kind_id.as_str(),
            capability.implementation.implementation_id.as_str()
        ));
    }
    let source = include_str!("../../../../targets/std/profiles/linux-ambient.host.conduit")
        .replace(
            "127.0.0.1:18309",
            &weather.local_addr().unwrap().to_string(),
        )
        .replace("slots: 1, bytes: 1}", "slots: 2, bytes: 2}")
        .replace("  limits =", &format!("{equipment}  limits ="));
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/resident-conversation".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    drop(adapter);
    let path = root.join("installation.json");
    let mut installation = read_installation(&path).unwrap();
    installation.selected_model = Some(*selection);
    write_json_atomic(&path, &installation).unwrap();
    let host_source = root.join("resident.host.conduit");
    let host_image = root.join("resident.image.json");
    fs::write(&host_source, source).unwrap();
    fs::write(&host_image, serde_json::to_vec(&image).unwrap()).unwrap();
    selected_host_configuration::configure_with_image(
        root,
        Some(&host_source),
        false,
        Some(&host_image),
    )
    .unwrap();
    let installed = read_installation(&path).unwrap();
    installed
        .selected_host_configuration
        .as_ref()
        .unwrap()
        .initialize_image(
            config,
            Some((root, &installed)),
            #[cfg(feature = "native-display")]
            None,
            #[cfg(feature = "native-display")]
            None,
        )
        .unwrap()
}

#[test]
#[ignore = "requires explicitly selected Ollama equipment"]
fn three_residents_share_one_owner_wake() {
    let (root, prior) = named_fixture("Pete Oakesworth");
    let retained = prior.session.evidence().clone();
    let config = StdHostConfig {
        host_id: prior.host.advertisement().host_id.clone(),
        boot_id: "boot/three-residents".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    drop(prior);
    let weather = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    weather.set_nonblocking(true).unwrap();
    let host = prepare(config, &root, &weather);
    let mut owner = Owner::resume(host, retained.clone()).unwrap();
    owner.restore_execution(&root).unwrap();
    let plots = [
        (
            include_str!("../../../../plots/ambient-home/main.conduit"),
            "ambient-resident",
        ),
        (
            include_str!("../../../../plots/patchbay/main.conduit"),
            "patchbay",
        ),
        (
            include_str!("../../../../plots/live-conversation/main.conduit"),
            "resident-chat-turns",
        ),
    ]
    .map(|(text, entry)| {
        let source = crate::plot_source::parse(text).unwrap();
        let expanded = source.expand_named_for_authoring(entry).unwrap();
        (source, expanded)
    });
    let sources = plots.each_ref().map(|(source, plot)| (source, plot));
    owner
        .commit_ready_workset_revision(&root, &retained, &sources)
        .unwrap();
    let current = state::load(&root).unwrap().unwrap();
    assert_eq!(current.body_id, retained.body_id);
    assert_eq!(current.body.workset.len(), 3);
    let mut worker = owner.start_service_run(&root, 30_000, false, 0).unwrap();
    let until = Instant::now() + Duration::from_secs(40);
    let mut started = false;
    let mut expected_turn = None;
    let mut answered = false;
    let mut spoken = false;
    while !worker.progress(&mut owner, &root).unwrap() {
        if let Ok((stream, _)) = weather.accept() {
            drop(stream);
        }
        if !started
            && owner.runtime_chat.is_some()
            && owner.runtime_patchbay.is_some()
            && owner.current_home_fragment().is_some()
            && owner.current_chat_contribution().unwrap().is_some()
        {
            let face = owner.local_face_snapshot().unwrap();
            assert!(face
                .actions
                .iter()
                .any(|action| action.identity == conduit_chat::CHAT_SEND_ACTION
                    && action.availability.is_available()));
            assert!(face
                .properties
                .iter()
                .any(|property| property.name == "local-time"));
            let active = owner.session.realization().unwrap();
            assert_eq!(active.plan.plots.len(), 3);
            assert!(active.play.is_some());
            started = true;
            expected_turn = Some(send(&mut owner, &face, "Hello, how are you?", 1));
        }
        if let Some(turn) = expected_turn.as_deref() {
            if let Some(reply) = completed_reply(&owner, turn) {
                assert!(!reply.trim().is_empty());
                eprintln!("Closed Chat reply in resident Play: {reply:?}");
                if spoken {
                    answered = true;
                    expected_turn = None;
                    worker.request_lull().unwrap();
                } else {
                    let face = owner.local_face_snapshot().unwrap();
                    expected_turn = Some(send_recognition(&mut owner, &face));
                    spoken = true;
                }
            }
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started && answered, "{:?}", owner.last_execution);
    assert!(owner.session.realization().is_none());
    assert!(owner.runtime_chat.is_none() && owner.runtime_patchbay.is_none());
    assert_eq!(
        state::load(&root).unwrap().unwrap().body.state,
        BodyState::Lulled
    );
    fs::remove_dir_all(root).unwrap();
}

fn send(owner: &mut Owner, face: &conduit_face::Face, text: &str, sequence: u64) -> String {
    use conduit_face::{FaceInteraction, FaceInteractionArgument};
    use conduit_std_host::terminal_face_mask::TerminalMaskExecution;
    let (mask, mut execution) = present(face);
    let show = mask.show().unwrap();
    read_property(face, show, "Pete, what time is it?", "local-time", 1);
    read_property(
        face,
        show,
        "Pete, what is your full name?",
        conduit_face::BODY_CANONICAL_NAME_PROPERTY,
        2,
    );
    let action = face
        .actions
        .iter()
        .find(|a| a.identity == conduit_chat::CHAT_SEND_ACTION)
        .unwrap();
    let interaction = FaceInteraction::new(
        face,
        show,
        &action.identity,
        &action.target,
        vec![FaceInteractionArgument {
            name: action.arguments[0].name.clone(),
            value_kind: action.arguments[0].contract.value_kind.as_str().into(),
            value: text.as_bytes().to_vec(),
        }],
        sequence,
    )
    .unwrap();
    let interaction = execution.interact(interaction).unwrap().interaction;
    owner.apply_runtime_chat_action(show, &interaction).unwrap();
    assert!(owner.apply_runtime_chat_action(show, &interaction).is_err());
    format!("face-interaction/{}/turn", interaction.identity.as_str())
}

fn completed_reply(owner: &Owner, turn: &str) -> Option<String> {
    let fragment = owner.current_chat_contribution().unwrap()?.fragment();
    let matches = |p: &conduit_face::FaceProperty| matches!(&p.value, conduit_face::FacePropertyValue::Identity(id) if id == turn);
    if !fragment
        .properties
        .iter()
        .any(|p| p.name == conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY && matches(p))
    {
        return None;
    }
    Some(
        fragment
            .text
            .iter()
            .filter(|text| {
                fragment.properties.iter().any(|p| {
                    p.name == "chat/reply-to-turn" && p.subject == text.subject && matches(p)
                })
            })
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

// A controlled committed input exercises the spoken Mask without claiming a
// microphone capture or acknowledging any speaker output.
fn read_property(
    face: &conduit_face::Face,
    show: &conduit_face::MaskShow,
    question: &str,
    property: &str,
    sequence: u64,
) {
    use conduit_std_host::spoken_face_mask::{
        SpokenDelivery, SpokenFaceSession, SpokenTurnOutcome,
    };
    use conduit_tongues::{
        committed_user_message, encode_committed_user_message, RecognitionEvent, SegmentId,
        TextRole,
    };
    let mut reader = SpokenFaceSession::new(face.clone(), show.clone()).unwrap();
    assert!(reader.next_segment().unwrap().is_none());
    let message = committed_user_message(&RecognitionEvent::CommittedSegment {
        role: TextRole::Recognition,
        segment_id: SegmentId(format!("fixture-reading-{sequence}")),
        text: question.into(),
        words: Vec::new(),
        language: None,
        speaker_id: None,
        confidence: None,
    })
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
    let names = conduit_text::AddressSet::new(&[name, "Pete"]).unwrap();
    let encoded = encode_committed_user_message(&message).unwrap();
    reader
        .command_committed_reading(face, show, &encoded, Some(&names), sequence)
        .unwrap()
        .unwrap();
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
}

// Submit the second Chat turn through the same live Fore, preserving its
// recognition identity all the way through the closed Body reply.
fn send_recognition(owner: &mut Owner, face: &conduit_face::Face) -> String {
    let (mask, _execution) = present(face);
    let show = mask.show().unwrap();
    let input = controlled::controlled_turn("What are you doing right now?", 2);
    let action = input.action(face, show, 2).unwrap();
    let receipt = owner.apply_runtime_chat_action(show, &action).unwrap();
    assert_eq!(receipt["queue_sequence"], 1);
    assert_eq!(
        receipt["interaction_id"],
        action.interaction().identity.as_str()
    );
    let advanced = owner.local_face_snapshot().unwrap().revision;
    assert_ne!(advanced, face.revision);
    assert!(owner.apply_runtime_chat_action(show, &action).is_err());
    assert_eq!(owner.local_face_snapshot().unwrap().revision, advanced);
    action.message().turn_identity.clone()
}

fn present(
    face: &conduit_face::Face,
) -> (
    conduit_std_host::terminal_face_mask::TerminalFaceMask,
    conduit_std_host::terminal_mask_execution::HostedTerminalMaskExecution,
) {
    use conduit_std_host::terminal_face_mask::TerminalFaceMask;
    use conduit_std_host::terminal_mask_execution::HostedTerminalMaskExecution;
    let viewer = StdHost::new();
    let mut execution = HostedTerminalMaskExecution::new(viewer.advertisement()).unwrap();
    let mut mask = TerminalFaceMask::prepare(face.clone(), 100, 40).unwrap();
    mask.present(&mut execution, &mut Vec::new()).unwrap();
    (mask, execution)
}
