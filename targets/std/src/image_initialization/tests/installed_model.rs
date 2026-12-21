//! Native Ollama evidence through a checked IMAGE and the funded Body kernel.
use super::*;
use crate::hosted_local_model::{
    resource_offers, HostedLocalModelAdapter, LocalModelKindProfile, OllamaDiscovery,
    OllamaLocalModelAdapter,
};
use conduit_std_offers::installed_model as model;

fn discover() -> OllamaLocalModelAdapter {
    let name = std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap();
    let endpoint = std::env::var("CONDUIT_PROOF_OLLAMA").unwrap();
    OllamaDiscovery::discover_at(&endpoint, &name)
        .unwrap()
        .initialize(4096, vec![LocalModelKindProfile::StreamGenerateTurns])
        .unwrap()
}

fn model_source(offer: &conduit_ai::LocalModelOffer, equipment: &str) -> String {
    let identity = &offer.identity.model_content_identity;
    let mut declarations = format!(
        "  base = {{kind: {:?}, implementation: {:?}, initialization: {{model_content_identity: {identity:?}}}}}\n  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
        model::BASE,
        model::LOCAL_MODEL_IMPLEMENTATION,
        model::LLM_STREAM_GENERATE_TURNS_KIND,
        model::LOCAL_MODEL_IMPLEMENTATION,
    );
    for resource in resource_offers(&offer.limits) {
        let scale = match resource.class_id.as_str() {
            model::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
            model::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
            _ => 1,
        };
        declarations.push_str(&format!(
            "  need = {{id: {:?}, class: {:?}, slots: {}, bytes: {}}}\n",
            resource.pool_id.as_str(),
            resource.class_id.as_str(),
            resource.capacity_units,
            u64::from(resource.capacity_units) * scale,
        ));
    }
    SOURCE
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("target =") {
                r#"  target = {architecture: "x86_64", machine: "computer", os: "linux"}"#
            } else if line.contains("raspberry-pi-os/serial@1") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace(
            "  limits =",
            &format!("{declarations}{equipment}  limits ="),
        )
}

#[test]
#[ignore = "requires the selected local Ollama model"]
fn checked_image_binds_only_the_exact_retained_streaming_model_and_pools() {
    let adapter = discover();
    let offer = adapter.offer().clone();
    let identity = &offer.identity.model_content_identity;
    let source = model_source(&offer, "");
    let resources = resource_offers(&offer.limits);
    let catalog = conduit_workspace_make::catalog();
    let check = |source| {
        check_host_configuration(
            parse_host_configuration_conduit(source).unwrap(),
            &catalog,
            &conduit_workspace_make::package_set(),
        )
        .unwrap()
    };
    let prepare = |source, adapter| {
        StdHost::from_selected_timer_and_local_model_image(
            StdHostConfig {
                host_id: "proof/model-image".into(),
                boot_id: "boot/model-image".into(),
                offer_generation: OfferGeneration(1),
            },
            &image(source),
            &catalog,
            &check(source),
            Box::new(adapter),
        )
    };
    let selected = prepare(&source, adapter).unwrap();
    assert!(selected.image_identity().is_some());
    assert!(selected.local_model.is_some());
    assert!(offer
        .capability_offers()
        .unwrap()
        .iter()
        .all(|offer| selected.advertisement().capabilities.contains(offer)));
    assert!(resources
        .iter()
        .all(|pool| selected.advertisement().resources.contains(pool)));
    assert!(prepare(&source.replace(identity, "wrong-model"), discover()).is_err());
}

#[test]
#[ignore = "requires the selected local Ollama model"]
fn two_generated_chat_turns_close_in_one_funded_wake() {
    use crate::body_execution::{BodyRunRequest, BodyStartedAcknowledgment};
    use conduit_body::{
        Body, BodyConversationContext, BodyPlan, BodyPlotPlan, HostPresenceClock,
        HostPresenceClockScale, HostPresenceTable, ResidentPlot,
    };

    let authoring = resident_chat();
    let resident = ResidentPlot::new(
        authoring.expanded.source_document_id.clone(),
        authoring.expanded.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/chat-born".into(),
    )
    .unwrap();
    let (body, wake) = body.wake(1, "sign/chat-wake".into()).unwrap();
    let table = HostPresenceTable::new(
        body.body_id.clone(),
        HostPresenceClock::new(
            "proof/chat-clock".into(),
            HostPresenceClockScale::Milliseconds,
            1,
            0,
        )
        .unwrap(),
        30_000,
    )
    .unwrap();
    let context = BodyConversationContext::from_current_truth(
        "Pete Oakesworth",
        &body,
        &wake,
        &table,
        None,
        &[],
    )
    .unwrap();
    let mut host = chat_host(&body.body_id);
    host.install_body_conversation_context(&context).unwrap();
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan: chat_plan(&host, &authoring),
        }],
    )
    .unwrap();
    assert!(plan.plots[0].plan.fragments[0]
        .placements
        .iter()
        .any(|gear| {
            gear.kind_id.as_str() == conduit_ai::LLM_STREAM_GENERATE_TURNS_KIND
                && gear
                    .resources
                    .iter()
                    .any(|binding| binding.compute.is_some())
        }));
    let control = crate::RunControl::default();
    let ingress =
        crate::BodyLiveForeQueue::for_resident_chat_plan(&plan.plots[0].plan, control.clone())
            .unwrap();
    let mut observer = Replies {
        ingress: &ingress,
        control: &control,
        play: None,
        submitted: 0,
        closed: 0,
        replies: Default::default(),
        sent_at: None,
        first_text: None,
    };
    let mailbox = host.body_conversation_context_source().unwrap();
    let current = || {
        let crate::hosted_body_conversation_context::BodyConversationContextPoll::Current {
            value,
            ..
        } = mailbox.poll_after(None, conduit_chat::decode_body_conversation_context)
        else {
            panic!("missing resident context");
        };
        value.unwrap()
    };
    let (finished, wait) = std::sync::mpsc::channel();
    let execution = std::thread::scope(|scope| {
        let alarm = control.clone();
        scope.spawn(move || {
            if wait
                .recv_timeout(std::time::Duration::from_secs(45))
                .is_err()
            {
                let _ = alarm
                    .request_stop(crate::RunControlRequestId::new("chat-proof-deadline").unwrap());
            }
        });
        let result = host.run_selected_image_body_plan_with_resident_chat_to(
            BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &control,
                keyboard: None,
            },
            &ingress,
            &mut Vec::new(),
            &mut crate::ThreadTimer,
            &mut observer,
            |play, started| {
                let mut stale = play.clone();
                stale.active_play_id = "play/stale".into();
                assert!(mailbox.acknowledge_started(&stale, started).is_err());
                assert_eq!(current(), context);
                Ok(BodyStartedAcknowledgment::LifecycleOnly)
            },
        );
        finished.send(()).unwrap();
        result
    })
    .unwrap();
    let acknowledged = current();
    assert_eq!(acknowledged.basis.revision, context.basis.revision + 1);
    assert_eq!(acknowledged.current_plan_id.as_ref(), Some(&plan.plan_id));
    assert_eq!(
        acknowledged.active_play_id.as_ref(),
        Some(&execution.report().play.active_play_id)
    );
    assert_eq!(observer.submitted, 2);
    assert_eq!(observer.closed, 2);
    assert!(
        observer.replies[0].contains("Pete Oakesworth"),
        "{:?}",
        observer.replies
    );
    let follow_up = observer.replies[1].to_lowercase();
    assert!(
        ["convers", "talk", "chat", "answer", "respond", "speaking", "replying"]
            .iter()
            .any(|word| follow_up.contains(word))
            && !["idle", "game", "playing", "scheduler"]
                .iter()
                .any(|word| follow_up.contains(word)),
        "expected the current conversation, got {follow_up:?}"
    );
    assert_eq!(observer.play.as_ref(), Some(&execution.report().play));
    assert!(matches!(
        execution.report().terminal,
        TerminalDisposition::Cancelled { .. }
    ));
}

fn resident_chat() -> conduit_plot::ExpandedAuthoringPlot {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_face::install_mask_plot_value_aliases(&mut startup).unwrap();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_recognition_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_committed_chat_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
        conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND,
    )
    .unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_body_chat_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_committed_chat_turns_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::CHAT_MESSAGE_VALUE_KIND,
        conduit_tongues::COMMITTED_TURN_SPEECH_VALUE_KIND,
    )
    .unwrap();
    let source = include_str!("../../../../../plots/live-conversation/main.conduit");
    let plot_source = |name: &str| {
        let (_, tail) = source.split_once(name).unwrap();
        let (body, _) = tail.split_once("\n}").unwrap();
        format!("{name}{body}\n}}")
    };
    let source = [
        plot_source("plot chat-turn-stream ("),
        plot_source("plot resident-chat-turns ("),
    ]
    .join("\n");
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    conduit_plot::expand_canonical_plot_for_authoring(&checked, "resident-chat-turns", &profile)
        .unwrap()
}

fn chat_host(body: &conduit_body::BodyId) -> StdHost {
    let adapter = discover();
    let offers = conduit_std_offers::resident_chat_processing_offers()
        .into_iter()
        .chain([
            conduit_std_offers::resident_chat_face_offer(),
            conduit_std_offers::body_conversation_context_std_offer(),
        ]);
    let ambient = conduit_std_offers::AMBIENT_HOME_FACE_BASE;
    let driver = conduit_std_offers::AMBIENT_HOME_FACE_DRIVER;
    let memory = conduit_std_offers::RESIDENT_CHAT_WORKSPACE_BYTES;
    let mut equipment = format!(
        r#"  base = {{kind: "{ambient}", implementation: "{driver}"}}
  need = {{id: "face/memory", class: "conduit.resource/runtime-memory@1", slots: {memory}, bytes: {memory}}}
  need = {{id: "face/current", class: "conduit.resource/face-slot@1", slots: 1, bytes: 1}}
"#
    );
    for offer in offers {
        equipment.push_str(&format!(
            "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
            offer.kind_id.as_str(),
            offer.implementation.implementation_id.as_str()
        ));
    }
    let source = model_source(adapter.offer(), &equipment);
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let image = image(&source);
    let config = StdHostConfig {
        host_id: "host/funded-chat".into(),
        boot_id: "boot/funded-chat".into(),
        offer_generation: OfferGeneration(1),
    };
    let memory =
        crate::kernel_preparation::StagedImageMemory::verified(&config, &image, &checked, &catalog)
            .unwrap();
    let context = crate::BodyConversationContextSource::prepare_for_image(body, &memory).unwrap();
    let local_model =
        InitialLocalModel::prepare(&config, &image, &checked, Box::new(adapter)).unwrap();
    StdHost::from_selected_initial_bases(
        config.clone(),
        &image,
        &catalog,
        InitialBases {
            local_model: Some(local_model),
            conversation_context: Some(context),
            memory: Some(memory),
            ..InitialBases::default()
        },
    )
    .unwrap()
}

fn chat_plan(host: &StdHost, authoring: &conduit_plot::ExpandedAuthoringPlot) -> Plan {
    use conduit_planner::PlanningOptions;
    let hosts = [host.advertisement().clone()];
    let placements =
        conduit_planner::default_expanded_placements(&authoring.expanded, &hosts).unwrap();
    let limits = crate::body_execution::resident_chat_queue_limits(authoring);
    conduit_planner::plan_expanded_authoring_with_connection_limits(
        authoring,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &Default::default(),
            line_candidates: &Default::default(),
            connection_item_capacity: DEFAULT_CONNECTION_ITEM_CAPACITY,
            connection_byte_capacity: DEFAULT_CONNECTION_BYTE_CAPACITY,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits.connections,
        &limits.boundaries,
    )
    .unwrap()
}

struct Replies<'a> {
    ingress: &'a crate::BodyLiveForeQueue,
    control: &'a crate::RunControl,
    play: Option<conduit_body::BodyPlayIdentity>,
    submitted: u16,
    closed: u16,
    replies: [String; 2],
    sent_at: Option<std::time::Instant>,
    first_text: Option<std::time::Duration>,
}

impl crate::body_execution::BodyFaceContributionObserver for Replies<'_> {
    fn contribute(
        &mut self,
        committed: crate::body_execution::CommittedFaceContribution,
    ) -> Result<(), crate::body_execution::ReturnedFaceContribution> {
        let play = self
            .play
            .get_or_insert_with(|| committed.scope().body_play().clone());
        assert_eq!(play, committed.scope().body_play());
        let fragment = committed.fragment();
        let closed = fragment
            .properties
            .iter()
            .find_map(|property| {
                if property.name != conduit_chat::CHAT_CLOSED_BODY_REPLY_TURN_PROPERTY {
                    return None;
                }
                let conduit_face::FacePropertyValue::Identity(identity) = &property.value else {
                    panic!("closed reply must retain its accepted human turn identity");
                };
                Some(match identity.as_str() {
                    "proof/chat/1" => 1,
                    "proof/chat/2" => 2,
                    other => panic!("unexpected committed turn {other}"),
                })
            })
            .unwrap_or(0);
        if let Some(sent) = self.sent_at {
            let turn = format!("proof/chat/{}", self.submitted);
            let mut text = fragment.text.iter().filter(|text| {
                !text.text.trim().is_empty() && fragment.properties.iter().any(|property| {
                    property.subject == text.subject
                        && property.name == "chat/reply-to-turn"
                        && matches!(&property.value, conduit_face::FacePropertyValue::Identity(value) if value == &turn)
                })
            }).map(|text| text.text.as_str()).peekable();
            if self.first_text.is_none() && text.peek().is_some() {
                self.first_text = Some(sent.elapsed());
            }
            if closed > self.closed {
                assert_eq!(closed, self.submitted);
                let elapsed = sent.elapsed();
                let reply = text.collect::<Vec<_>>().join(" ");
                eprintln!(
                    "Chat {closed} first committed text {:?}, closed {elapsed:?}, reply {reply:?}",
                    self.first_text
                        .take()
                        .expect("reply closed without committed text")
                );
                self.replies[usize::from(closed - 1)] = reply;
                self.closed = closed;
                self.sent_at = None;
            }
        } else if self.closed == 2 {
            return Ok(());
        }
        if self.closed == 2 {
            self.control
                .request_stop(crate::RunControlRequestId::new("chat-proof-two-replies").unwrap())
                .unwrap();
        } else if self.closed == self.submitted {
            let wording = ["What is your full name?", "What are you doing right now?"];
            let input = conduit_tongues::encode_committed_user_message(
                &conduit_tongues::CommittedUserMessage {
                    turn_identity: format!("proof/chat/{}", self.submitted + 1),
                    role: "user".into(),
                    source: conduit_tongues::FACE_ACTION_CHAT_SOURCE.into(),
                    text: wording[usize::from(self.submitted)].into(),
                },
            )
            .unwrap();
            self.sent_at = Some(std::time::Instant::now());
            assert!(matches!(
                self.ingress.submit(&input).unwrap(),
                crate::BodyLiveForeAdmission::Accepted { .. }
            ));
            self.submitted += 1;
        }
        Ok(())
    }
}
