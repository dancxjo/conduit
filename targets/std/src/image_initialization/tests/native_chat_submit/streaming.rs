//! Keep interaction ingress live while an independently admitted reply advances.
use super::*;
use conduit_chat::{CHAT_REPLY_COMPLETE, CHAT_REPLY_SEQUENCE, CHAT_REPLY_STREAM};
use conduit_face::FacePropertyValue;
use conduit_tongues::{CommittedReplySpeech, SpeakableSegment, SpeechCommitReason};
use std::cell::Cell;

const STREAM: &str = "fixture/committed-reply";
const FOLLOW_UP_STREAM: &str = "fixture/committed-follow-up";
const SEGMENTS: [&str; 3] = ["First sentence. ", "Here is the second. ", "And the third."];
const REPLY_EVENTS: u16 = SEGMENTS.len() as u16 + 3;
const FOLLOW_UP: &str = "You asked about the cabinet label.";

struct StreamingOwner<'a> {
    interactions: Owner<'a>,
    replies: &'a BodyLiveForeQueue,
    outputs: usize,
    reply_credit_withheld: Cell<bool>,
}

impl StreamingOwner<'_> {
    fn offer_one_segment(&self, ordinal: usize) -> Result<(), String> {
        let (stream, sequence, text, reason) = match SEGMENTS.get(ordinal) {
            Some(text) if ordinal + 1 == SEGMENTS.len() => (
                STREAM,
                ordinal as u32,
                *text,
                SpeechCommitReason::FinalFlush,
            ),
            Some(text) => (
                STREAM,
                ordinal as u32,
                *text,
                SpeechCommitReason::TonguesBoundary,
            ),
            None if ordinal == SEGMENTS.len() => (
                FOLLOW_UP_STREAM,
                0,
                FOLLOW_UP,
                SpeechCommitReason::FinalFlush,
            ),
            None => return Err("unexpected committed reply fixture sequence".into()),
        };
        let segment = SpeakableSegment::new(stream.into(), sequence, text.into(), reason).unwrap();
        let reply = u64::from(ordinal == SEGMENTS.len());
        self.offer_reply_event(
            CommittedReplySpeech::Segment { reply, segment },
            ordinal as u64 + reply,
        )
    }

    fn offer_reply_event(&self, event: CommittedReplySpeech, sequence: u64) -> Result<(), String> {
        let bytes = event.encode().unwrap();
        assert_eq!(
            self.replies.submit(&bytes)?,
            BodyLiveForeAdmission::Accepted { sequence }
        );
        Ok(())
    }
}

impl BodyForeOutputAdapter for StreamingOwner<'_> {
    fn output_has_credit(&self, port: &conduit_core::PortId, track: ConnectionTrack) -> bool {
        port.as_str() != "chat-face"
            || track != ConnectionTrack::Payload
            || self.outputs != 2
            || self.reply_credit_withheld.replace(true)
    }

    fn accepts_patchbay_fore_output(&self) -> bool {
        true
    }

    fn chat_interaction_host(&mut self) -> Option<&mut dyn ChatInteractionHost> {
        Some(&mut self.interactions.receipts)
    }

    fn deliver(&mut self, delivery: &ExternalForeDelivery) -> Result<(), String> {
        if delivery.track == ConnectionTrack::Payload
            && delivery.front_port_id.as_str() != "chat-face"
        {
            return Err("Chat adapter received an unselected output".into());
        }
        Ok(())
    }

    fn observe_delivered(&mut self, delivery: &ExternalForeDelivery) -> Result<(), String> {
        if delivery.track != ConnectionTrack::Payload {
            return Ok(());
        }
        if self.outputs == 2 {
            assert!(self.reply_credit_withheld.get());
        }
        assert_eq!(delivery.sequence, self.outputs as u64);
        let face: Face = serde_json::from_slice(&delivery.bytes).unwrap();
        face.validate().unwrap();
        let index = self.outputs;
        self.outputs += 1;
        if index == 0 {
            return self.interactions.observe_delivered(delivery);
        }
        if index == 5 {
            assert_reply_complete(&face, SEGMENTS[2]);
            return self.interactions.observe_delivered(delivery);
        }
        if index == 6 {
            assert!(face.text.iter().any(|row| row.text == SPOKEN));
            self.interactions.observe_delivered(delivery)?;
            return self.offer_one_segment(SEGMENTS.len());
        }
        if index == 8 {
            assert_reply_complete(&face, FOLLOW_UP);
            return self.replies.close();
        }
        if index == 7 {
            assert!(face.text.iter().any(|row| row.text == FOLLOW_UP));
            assert!(face.properties.iter().any(|property| {
                property.name == CHAT_REPLY_STREAM
                    && property.value == FacePropertyValue::Text(FOLLOW_UP_STREAM.into())
                    && face
                        .text
                        .iter()
                        .any(|row| row.subject == property.subject && row.text == FOLLOW_UP)
            }));
            return self.offer_reply_event(
                CommittedReplySpeech::Completed { reply: 1 },
                u64::from(REPLY_EVENTS - 1),
            );
        }
        if index == 1 {
            assert!(face.text.iter().any(|row| row.text == TYPED));
            return self.offer_one_segment(0);
        }

        let ordinal = index
            .checked_sub(2)
            .filter(|index| *index < SEGMENTS.len())
            .ok_or("unexpected Chat Face after reply completion")?;
        let row = face
            .text
            .iter()
            .find(|item| item.text == SEGMENTS[ordinal])
            .unwrap();
        assert!(face.properties.iter().any(|property| {
            property.subject == row.subject
                && property.name == CHAT_REPLY_STREAM
                && property.value == FacePropertyValue::Text(STREAM.into())
        }));
        assert!(face.properties.iter().any(|property| {
            property.subject == row.subject
                && property.name == CHAT_REPLY_SEQUENCE
                && property.value == FacePropertyValue::Count(ordinal as u64)
        }));
        assert!(!self.interactions.queue.status().close_requested);
        if ordinal + 1 < SEGMENTS.len() {
            self.offer_one_segment(ordinal + 1)
        } else {
            self.offer_reply_event(
                CommittedReplySpeech::Completed { reply: 0 },
                SEGMENTS.len() as u64,
            )
        }
    }
}

fn assert_reply_complete(face: &Face, text: &str) {
    let row = face.text.iter().find(|row| row.text == text).unwrap();
    assert!(face.properties.iter().any(|property| {
        property.subject == row.subject
            && property.name == CHAT_REPLY_COMPLETE
            && property.value == FacePropertyValue::Count(1)
    }));
}

#[test]
fn authored_reply_and_spoken_follow_up_share_one_selected_body_play() {
    let (mut host, checked) = selected_chat(true);
    let resident = ResidentPlot::new(
        checked.source_document_id.clone(),
        checked.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/streaming-chat-born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(1, "sign/streaming-chat-woke".into()).unwrap();
    let control = RunControl::default();
    let fore = |name: &str| {
        checked.fragments[0]
            .fore_ports
            .iter()
            .find(|port| port.front_port_id.as_str() == name)
            .unwrap()
    };
    let interaction = fore("chat-interaction");
    let actions = BodyLiveForeQueue::for_resident_face_interaction_plan(
        &checked,
        &interaction.placement_id,
        interaction,
        control.clone(),
        2,
    )
    .unwrap();
    let replies = BodyLiveForeQueue::for_resident_flow_plan(
        &checked,
        fore("reply"),
        control.clone(),
        REPLY_EVENTS,
    )
    .unwrap();
    let whole_message = BodyLiveForeQueue::for_resident_flow_plan(
        &checked,
        fore("whole-message"),
        control.clone(),
        1,
    )
    .unwrap();
    whole_message.close().unwrap();
    let plan = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan: checked,
        }],
    )
    .unwrap();
    let mut owner = StreamingOwner {
        interactions: fixture_owner(&actions, TYPED),
        replies: &replies,
        outputs: 0,
        reply_credit_withheld: Cell::new(false),
    };

    let report = std::thread::scope(|scope| {
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let run = &control;
        scope.spawn(move || {
            if wait
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_err()
            {
                let _ = run.request_stop(
                    crate::RunControlRequestId::new("proof/authored-chat-stalled").unwrap(),
                );
            }
        });
        let result = host.run_selected_image_body_plan_with_resident_interactions_to(
            BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &control,
                keyboard: None,
            },
            &[&actions, &replies, &whole_message],
            &mut owner,
            &mut Vec::new(),
            &mut ThreadTimer,
            &mut NoOtherContributions,
            |_, _| Ok(BodyStartedAcknowledgment::LifecycleOnly),
        );
        let _ = done.send(());
        result.unwrap()
    });
    assert_eq!(report.report().play.wake_id, wake.wake_id);
    assert_eq!(
        report.report().terminal,
        conduit_core::TerminalDisposition::Completed,
        "after {} Face deliveries with interaction {:?}, reply {:?}, whole message {:?}, kernel failure {:?}",
        owner.outputs,
        actions.status(),
        replies.status(),
        whole_message.status(),
        report.report().kernel_failure
    );
    assert_eq!(owner.outputs, 9);

    assert!(owner
        .interactions
        .faces
        .last()
        .unwrap()
        .text
        .iter()
        .any(|row| row.text == SPOKEN));
    assert_eq!(replies.status().kernel_admitted, REPLY_EVENTS);
    assert!(actions.status().play_terminal);
    assert_eq!(
        owner.interactions.receipts.into_ledger().evidence().len(),
        2
    );
}
