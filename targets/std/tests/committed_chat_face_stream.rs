//! Installed streaming publication of committed Body replies on the shared Face.
use std::{collections::BTreeMap, time::Duration};

use conduit_chat::committed_chat_replies;
use conduit_core::{
    CancellationReason, ConnectionTrack, ObservationKind, OfferGeneration, PortDirection,
    TerminalDisposition,
};
use conduit_face::Face;
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, ConnectionQueueLimits,
    ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, ExternalForeInput,
    ExternalForeOutputAdapter, RunControl, RunControlRequestId, StdHost, StdHostComposition,
    StdHostConfig, TimerAdapter,
};

#[allow(dead_code)]
mod common_episode_loop;

const SOURCE: &str = r#"
plot publication (
    >> human: Text...| <= 256B
    >> generated: Text...| <= 1024B
    face: Face...| >>
) {
    context: body/conversation-context
    commit: speech/commit-generated-text
    chat: chat/committed-reply-face

    context.context >> chat.context
    human >> chat.human
    generated >> commit.generated
    commit.segments >> chat.reply
    chat.face >> face
}
"#;

#[test]
fn committed_chat_face_publishes_prefix_before_generation_closes() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
    conduit_face::install_mask_plot_value_aliases(&mut startup).unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_body_chat_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_committed_chat_face_catalog(
        &mut startup,
        &mut profile,
        conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND,
    )
    .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "publication", &profile).unwrap();
    let base = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "proof/live-chat-face".into(),
            boot_id: "proof/live-chat-face-boot".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    );
    let mut advertisement = base.advertisement().clone();
    advertisement.capabilities.extend([
        conduit_std_offers::generated_speech_commit_offer(),
        conduit_std_offers::committed_chat_face_offer(),
    ]);
    advertisement
        .capabilities
        .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
    let mut host = StdHost::from_advertisement(advertisement).unwrap();
    let context = common_episode_loop::context();
    host.install_body_conversation_context(&context).unwrap();

    let hosts = [host.advertisement().clone()];
    let placements = default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "human", 256),
        (PortDirection::Input, "generated", 1024),
        (
            PortDirection::Output,
            "face",
            conduit_chat::MAXIMUM_COMMITTED_CHAT_FACE_BYTES,
        ),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 4_096,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let fragment = plan.fragments[0].clone();
    let control = RunControl::default();
    let ingress = BodyLiveForeQueue::for_local_flow_fragment(
        &fragment,
        "generated",
        ExternalForeInput {
            front_port_id: "human".into(),
            track: ConnectionTrack::Payload,
            bytes: b"Introduce yourself.".to_vec(),
        },
        control.clone(),
        1,
        2,
    )
    .unwrap();
    let mut reader = GatedReply {
        ingress: &ingress,
        context,
        control: &control,
        segments: Vec::new(),
    };
    std::thread::scope(|scope| {
        let producer = &ingress;
        scope.spawn(move || {
            producer.wait_until_play_started().unwrap();
            assert_eq!(
                producer
                    .submit(b"My name is Pete Oakesworth. I am")
                    .unwrap(),
                BodyLiveForeAdmission::Accepted { sequence: 0 },
            );
        });
        let (complete, wait) = std::sync::mpsc::channel();
        let stop = &control;
        scope.spawn(move || {
            if wait.recv_timeout(Duration::from_secs(10)).is_err() {
                let _ = stop
                    .request_stop(RunControlRequestId::new("proof/missing-chat-prefix").unwrap());
            }
        });
        let result = host.run_external_plot_live_to(
            fragment,
            &ingress,
            &mut reader,
            &mut std::io::sink(),
            &mut NoTimer,
            &control,
        );
        let _ = complete.send(());
        let report = result.unwrap();
        assert!(
            matches!(
                report.observations.last().map(|event| &event.kind),
                Some(ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Cancelled {
                        reason: CancellationReason::OperatorRequested
                    }
                })
            ),
            "segments={:?}, queue={:?}, observations={:?}",
            reader.segments,
            ingress.status(),
            report
                .observations
                .iter()
                .rev()
                .take(12)
                .map(|event| &event.kind)
                .collect::<Vec<_>>()
        );
    });
    assert_eq!(
        reader.segments,
        [
            "My name is Pete Oakesworth. ",
            "I am listening. ",
            "Ask me another question.",
        ]
    );
    assert!(ingress.status().kernel_closed);
}

struct GatedReply<'a> {
    ingress: &'a BodyLiveForeQueue,
    context: conduit_body::BodyConversationContext,
    control: &'a RunControl,
    segments: Vec<String>,
}

impl ExternalForeOutputAdapter for GatedReply<'_> {
    fn deliver(&mut self, delivery: ExternalForeDelivery) -> Result<(), String> {
        if delivery.track != ConnectionTrack::Payload {
            return Ok(());
        }
        let face: Face = serde_json::from_slice(&delivery.bytes).map_err(|why| why.to_string())?;
        assert_eq!(face.basis.body_id.as_ref(), Some(&self.context.body_id));
        assert_eq!(face.basis.wake_id.as_ref(), Some(&self.context.wake_id));
        let reply = committed_chat_replies(&face).map_err(|why| format!("reply: {why:?}"))?;
        if let Some(latest) = reply.last() {
            assert_eq!(*latest.turn(), 1);
            assert_eq!(usize::from(*latest.index()), self.segments.len());
            if *latest.index() == 0 {
                assert!(!self.ingress.status().close_requested);
                assert_eq!(
                    self.ingress
                        .submit(b" listening. Ask me another question.")?,
                    BodyLiveForeAdmission::Accepted { sequence: 1 },
                );
                self.ingress.close()?;
            }
            self.segments.push(latest.text().clone());
            if self.segments.len() == 3 {
                // The installed Current context remains live until explicitly stopped.
                let _ = self
                    .control
                    .request_stop(RunControlRequestId::new("proof/chat-face-observed")?);
            }
        }
        Ok(())
    }
}

struct NoTimer;
impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: Duration) {
        panic!("unexpected timer in the streaming Chat Face proof");
    }
}
