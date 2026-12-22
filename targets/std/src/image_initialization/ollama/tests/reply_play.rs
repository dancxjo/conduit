//! Exercise an IMAGE-selected worker and speech commit in one funded Body Play.
use super::*;
use conduit_ai::{GeneratedReplyEvent, MAXIMUM_GENERATED_REPLY_EVENT_BYTES};
use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, PreparedBodyFragment, ResidentPlot,
};
use conduit_chat::{
    CHAT_MESSAGE_AUTHOR_ROLE, CHAT_REPLY_COMPLETE, CHAT_REPLY_SEQUENCE, CHAT_REPLY_STREAM,
};
use conduit_face::{Face, FacePropertyValue, MAX_FACE_TOTAL_BYTES};
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use conduit_plot::{ProfileCatalog, StartupCatalog};
use conduit_tongues::{CommittedReplySpeech, MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES};
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

mod reading;

const FIRST: &[u8] =
    b"Repeat exactly these three sentences with no introduction: One bell rang. Two birds flew. Three leaves fell.";
const SECOND: &[u8] =
    b"Repeat exactly this sentence with no introduction: The clock is still running.";

pub(super) fn verify(host: &mut StdHost) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_ai::install_llm_semantic_catalog(&mut startup, &mut profile).unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profile).unwrap();
    conduit_chat::install_browser_chat_catalogs(&mut startup, &mut profile).unwrap();
    conduit_semantic_catalog::install_value_primitive_catalogs(&mut startup, &mut profile).unwrap();
    for (name, kind) in [
        ("Request", conduit_ai::GENERATION_REQUEST_VALUE_KIND),
        ("Generated", conduit_ai::GENERATED_REPLY_EVENT_VALUE_KIND),
        (
            "Committed",
            conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND,
        ),
    ] {
        startup
            .insert_value_kind_alias(name, kind_id(kind))
            .unwrap();
    }
    let document = conduit_plot::parse_syntax_document(
        r#"plot checked-live-replies (
            >> request: Request...|
            generated: Generated...| >>
            committed: Committed...| <= 2065B >>
            face: Face...| >>
        ) {
            model: llm/generate-reply-events(maximum-input-bytes = 4096, maximum-context-items = 1, maximum-output-bytes = 256, maximum-work-units = 4096, maximum-history-items = 0)
            speech: speech/commit-streaming-replies
            available: boolean/literal(value = true)
            connection: chat/current-connection
            chat: chat/authored-state(maximum-history-items = 16, maximum-message-bytes = 256)
            available.value >> connection.source
            connection.value >> chat.live
            request >> model.request
            model.result >> generated
            model.result >> speech.generated
            speech.segments >> committed
            speech.segments >> chat.body-reply
            chat.face >> face
        }"#,
    );
    let checked = conduit_plot::check_syntax_document(&document, &startup).unwrap();
    let authored = conduit_plot::expand_canonical_plot_for_authoring(
        &checked,
        "checked-live-replies",
        &profile,
    )
    .unwrap();
    let hosts = [host.advertisement().clone()];
    let choices = conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        ("request", PortDirection::Input, 4096),
        (
            "generated",
            PortDirection::Output,
            MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
        ),
        (
            "committed",
            PortDirection::Output,
            MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
        ),
        ("face", PortDirection::Output, MAX_FACE_TOTAL_BYTES as u32),
    ]
    .into_iter()
    .map(|(name, direction, byte_capacity)| {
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
    let cord_limits = authored
        .expanded
        .connections
        .iter()
        .map(|cord| {
            let byte_capacity = match cord.source_port_id.as_str() {
                "value" => BOOL_ENCODED_LEN as u32,
                "segments" => MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
                "result" => MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
                other => panic!("unexpected fixture Cord: {other}"),
            };
            (
                (
                    cord.source_gear_id.clone(),
                    cord.source_port_id.clone(),
                    cord.sink_gear_id.clone(),
                    cord.sink_port_id.clone(),
                ),
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity,
                },
            )
        })
        .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &authored,
        &hosts,
        &choices,
        &["conduit.base/local@1".into()],
        PlanningOptions {
            connection_bases: &Default::default(),
            line_candidates: &Default::default(),
            connection_item_capacity: 1,
            connection_byte_capacity: MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &cord_limits,
        &boundaries,
    )
    .unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/checked-live-replies-born".into(),
    )
    .unwrap();
    let (_, wake) = body
        .wake(1, "sign/checked-live-replies-wake".into())
        .unwrap();
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan,
        }],
    )
    .unwrap();
    let play = BodyPlayIdentity::bind(&plan, 1);
    let scope =
        PreparedBodyFragment::prepare_for_host(&wake, &plan, &play, host.advertisement()).unwrap();
    let lowering_bytes =
        conduit_plan_lowering::lowering::prepared_body_fragment_lowering_bytes(scope).unwrap();
    let probe = crate::allocation_probe::begin();
    let lowered =
        conduit_plan_lowering::lowering::lower_prepared_body_fragment(scope, lowering_bytes)
            .unwrap();
    let allocated = probe.finish_bytes();
    assert!(
        allocated <= lowering_bytes,
        "{allocated} exceeds {lowering_bytes} admitted lowering bytes"
    );
    drop(lowered);
    let memory = host.kernel_resources.image_memory_observer();
    let baseline = memory.load(Ordering::Acquire);
    let mut fragment = host.prepare_funded_remote_fragment(scope).unwrap();
    assert!(fragment.identity().has_canonical_id());
    let mut receiver = Replies::default();
    let started = Instant::now();

    for (reply, text) in [FIRST, SECOND].into_iter().enumerate() {
        let reply = reply as u64;
        assert_eq!(
            fragment
                .runtime_mut()
                .admit_local_fore_input(&port_id("request"), reply, text)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence: reply },
        );
        while receiver.committed.0 == reply
            || receiver.face_completed <= reply
            || receiver.reading.completed.len() <= reply as usize
        {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "Ollama reply proof timed out"
            );
            turn(host, &mut fragment, &mut receiver);
        }
    }
    fragment
        .runtime_mut()
        .close_local_fore_input(&port_id("request"))
        .unwrap();
    while turn(host, &mut fragment, &mut receiver) != SchedulerStatus::Drained {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "Ollama reply proof did not drain"
        );
    }
    assert_eq!((receiver.generated.0, receiver.committed.0), (2, 2));
    assert!(
        receiver.overlap,
        "speech must commit a segment before a model reply completes"
    );
    assert!(
        receiver.face_overlap,
        "a committed reply row must reach the Face before the model finishes"
    );
    assert!(
        receiver.first_mask_packet_before_completion,
        "the spoken Mask must pull an actual packet before the first model reply completes"
    );
    assert_eq!(receiver.face_completed, 2);
    receiver.verify_face();
    assert_eq!(receiver.reading.completed, receiver.replies);
    assert!(
        receiver.reading.refresh_withheld,
        "a newer Face must wait for in-flight speech"
    );

    host.release_remote_fragment(fragment).unwrap();
    assert_eq!(memory.load(Ordering::Acquire), baseline);
}

fn turn(
    host: &mut StdHost,
    fragment: &mut crate::AdmittedRemoteFragment,
    receiver: &mut Replies,
) -> SchedulerStatus {
    let runtime = fragment.runtime_mut();
    runtime
        .poll_member_model_stream(host.local_model.as_deref_mut(), || false)
        .unwrap();
    if let Some(request) = runtime.next_host_request() {
        assert!(
            runtime.complete_portable_host_call(request).unwrap()
                || runtime
                    .begin_member_model_stream(request, host.local_model.as_deref_mut(), || false)
                    .unwrap()
        );
    }
    for name in ["generated", "committed", "face"] {
        runtime
            .deliver_local_fore(&port_id(name), ConnectionTrack::Payload, |_, _, bytes| {
                receiver.deliver(name, bytes);
                true
            })
            .unwrap();
    }
    let status = fragment.step().unwrap();
    if status == SchedulerStatus::Idle {
        std::thread::sleep(Duration::from_millis(2));
    }
    status
}

#[derive(Default)]
struct Replies {
    generated: (u64, String),
    committed: (u64, String),
    completed_text: Option<String>,
    overlap: bool,
    face_overlap: bool,
    first_mask_packet_before_completion: bool,
    face_completed: u64,
    last_face: Option<Face>,
    replies: Vec<String>,
    reading: reading::Reading,
}

impl Replies {
    fn accept_face(&mut self, bytes: &[u8]) {
        let face: Face = serde_json::from_slice(bytes).unwrap();
        face.validate().unwrap();
        if let Some(previous) = &self.last_face {
            assert_eq!(face.revision, previous.revision + 1);
        }
        self.face_completed = face
            .properties
            .iter()
            .filter(|property| {
                property.name == CHAT_REPLY_COMPLETE
                    && property.value == FacePropertyValue::Count(1)
            })
            .count() as u64;
        if self.generated.0 == 0
            && face
                .properties
                .iter()
                .any(|property| property.name == CHAT_REPLY_STREAM)
        {
            self.face_overlap = true;
        }
        self.reading.observe(&face);
        self.first_mask_packet_before_completion |=
            self.generated.0 == 0 && self.reading.first_packet_pending();
        self.last_face = Some(face);
    }

    fn verify_face(&self) {
        let face = self.last_face.as_ref().unwrap();
        let mut replies: Vec<(&str, String, u64, bool)> = Vec::new();
        for row in &face.text {
            let property = |key| {
                face.properties
                    .iter()
                    .find(|p| p.subject == row.subject && p.name == key)
                    .map(|p| &p.value)
            };
            let Some(FacePropertyValue::Text(stream)) = property(CHAT_REPLY_STREAM) else {
                continue;
            };
            assert_eq!(
                property(CHAT_MESSAGE_AUTHOR_ROLE),
                Some(&FacePropertyValue::Count(u64::from(
                    conduit_chat::BodyChatRoleForm::encode(conduit_chat::BodyChatRole::Body)[0]
                )))
            );
            let Some(FacePropertyValue::Count(sequence)) = property(CHAT_REPLY_SEQUENCE) else {
                panic!("reply row has no sequence");
            };
            let complete = property(CHAT_REPLY_COMPLETE) == Some(&FacePropertyValue::Count(1));
            if *sequence == 0 {
                assert!(replies.iter().all(|(prior, ..)| *prior != stream));
                replies.push((stream, String::new(), 0, false));
            }
            let (current, text, next, closed) = replies.last_mut().unwrap();
            assert_eq!(
                (*current, *next, *closed),
                (stream.as_str(), *sequence, false)
            );
            text.push_str(&row.text);
            *next += 1;
            *closed = complete;
        }
        assert_eq!(replies.len(), 2);
        for ((_, text, _, closed), expected) in replies.iter().zip(&self.replies) {
            assert!(*closed);
            assert_eq!(text, expected);
        }
    }

    fn deliver(&mut self, port: &str, bytes: &[u8]) {
        match port {
            "generated" => match GeneratedReplyEvent::decode(bytes).unwrap() {
                GeneratedReplyEvent::Delta { reply, chunk } => {
                    assert_eq!(reply, self.generated.0);
                    self.generated.1.push_str(chunk.text());
                }
                GeneratedReplyEvent::Completed { reply } => {
                    assert_eq!(reply, self.generated.0);
                    assert!(self.completed_text.is_none());
                    self.completed_text = Some(std::mem::take(&mut self.generated.1));
                    self.generated.0 += 1;
                }
            },
            "committed" => match CommittedReplySpeech::decode(bytes).unwrap() {
                CommittedReplySpeech::Segment { reply, segment } => {
                    assert_eq!(reply, self.committed.0);
                    self.overlap |= self.generated.0 == reply;
                    self.committed.1.push_str(&segment.text);
                }
                CommittedReplySpeech::Completed { reply } => {
                    assert_eq!(reply, self.committed.0);
                    let generated = self
                        .completed_text
                        .take()
                        .expect("completion follows model output");
                    assert!(!generated.is_empty());
                    assert_eq!(self.committed.1, generated);
                    self.replies.push(std::mem::take(&mut self.committed.1));
                    self.committed.0 += 1;
                }
            },
            "face" => self.accept_face(bytes),
            other => panic!("unexpected reply Fore: {other}"),
        }
    }
}
