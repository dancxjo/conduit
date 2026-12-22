use super::*;

fn decode(encoded: &[u8]) -> conduit_tongues::SpeakableSegment {
    serde_json::from_slice(encoded).expect("decode segment")
}

#[test]
fn closing_completion_retains_input_until_its_explicit_discard_commits() {
    let value = ValueRef {
        slot: 1,
        generation: 1,
        byte_len: 5,
    };
    let mut back = GeneratedSpeechCommitBack {
        maximum_input: 1024,
        push_call: HostCallId(2),
        drain_call: HostCallId(1),
        close_call: HostCallId(0),
        pending: Some(RequestId(3)),
        next_request: 4,
        trigger: Some(value),
        closing: true,
        drain_after_emit: false,
    };
    let mut io = StepIo::<1>::test_frame(
        [None],
        [false],
        [None],
        Some((
            RequestId(3),
            conduit_kernel::HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
        )),
        8,
    );
    assert_eq!(
        back.step(&mut io, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Complete
    );
    assert!(StepBack::<1>::retains_host_call_input(
        &back,
        RequestId(3),
        value
    ));
}

#[test]
fn complete_replies_flush_their_tails_without_closing_playback() {
    let mut host =
        GeneratedSpeechCommitHost::new("answer/replies", conduit_tongues::SPEECH_REPLY_COMMIT_KIND)
            .unwrap();
    for (index, text) in [b"First reply".as_slice(), b"Second reply"]
        .into_iter()
        .enumerate()
    {
        let bytes = host
            .execute(conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION, text)
            .unwrap()
            .expect("each reply should be speakable before the next reply");
        let segment = conduit_tongues::decode_speakable_segment(bytes).unwrap();
        assert_eq!(segment.text.as_bytes(), text);
        assert_eq!(segment.sequence, index as u32);
        assert_eq!(segment.stream_identity, "answer/replies");
        assert!(host
            .execute(conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION, text)
            .unwrap()
            .is_none());
    }
    assert!(host
        .execute(conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION, b"")
        .unwrap()
        .is_none());
}

#[test]
fn stable_boundaries_flow_in_order_and_close_flushes_the_tail() {
    let mut host =
        GeneratedSpeechCommitHost::new("answer/test", conduit_tongues::SPEECH_COMMIT_KIND)
            .expect("host");
    let first = host
        .execute(
            conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION,
            b"Hello there. More",
        )
        .expect("push")
        .expect("first segment");
    assert_eq!(decode(first).text, "Hello there. ");
    assert!(host
        .execute(conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION, b"")
        .expect("drain")
        .is_none());
    let final_segment = host
        .execute(conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION, b"")
        .expect("close")
        .expect("final segment");
    assert_eq!(decode(final_segment).text, "More");
    assert!(host
        .execute(conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION, b"")
        .expect("final drain")
        .is_none());
}

#[test]
fn cancellation_discards_pending_unsaid_text() {
    let mut host =
        GeneratedSpeechCommitHost::new("answer/cancel", conduit_tongues::SPEECH_COMMIT_KIND)
            .expect("host");
    assert!(host
        .execute(
            conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION,
            b"not stable yet"
        )
        .expect("push")
        .is_none());
    host.cancel();
    assert!(host.queued.is_empty());
    assert!(host.output.is_empty());
    assert!(host
        .execute(conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION, b"")
        .is_err());
}

#[test]
fn reply_events_commit_two_tails_and_reject_out_of_order_or_unfinished_replies() {
    use conduit_ai::{GeneratedReplyEvent as Event, GeneratedTextChunk};

    let chunk = |reply, sequence, text: &str| {
        Event::Delta {
            reply,
            chunk: GeneratedTextChunk::new(sequence, text.into()).unwrap(),
        }
        .encode()
        .unwrap()
    };
    let completed = |reply| Event::Completed { reply }.encode().unwrap();
    let push = conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION;
    let close = conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION;
    let mut host = GeneratedSpeechCommitHost::new(
        "answer/events",
        conduit_tongues::SPEECH_REPLY_STREAM_COMMIT_KIND,
    )
    .unwrap();
    let mut malformed = completed(0);
    malformed.push(0);
    assert!(host.execute(push, &malformed).is_err());
    assert!(host.execute(push, &chunk(0, 1, "out of order")).is_err());
    for (reply, text) in ["First reply", "Second reply"].into_iter().enumerate() {
        let index = reply as u64;
        assert!(host
            .execute(push, &chunk(index, 0, text))
            .unwrap()
            .is_none());
        assert!(host.execute(close, b"").is_err());
        let bytes = host.execute(push, &completed(index)).unwrap().unwrap();
        let segment = conduit_tongues::decode_speakable_segment(bytes).unwrap();
        assert_eq!(segment.text, text);
        assert_eq!(segment.sequence, reply as u32);
        assert_eq!(segment.stream_identity, "answer/events");
        assert!(host.execute(push, &completed(index)).is_err());
    }
    assert!(host.execute(close, b"").unwrap().is_none());
}

#[test]
fn checked_reply_flow_preserves_two_reply_boundaries_under_capacity_one() {
    use conduit_ai::{
        GeneratedReplyEvent, GeneratedTextChunk, MAXIMUM_GENERATED_REPLY_EVENT_BYTES,
    };
    use conduit_core::{BaseImplementationId, ConnectionTrack, PortDirection};
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
        ProfileCatalog, StartupCatalog,
    };
    use std::collections::BTreeMap;

    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles).unwrap();
    for (alias, kind) in [
        ("ReplyEvent", conduit_ai::GENERATED_REPLY_EVENT_VALUE_KIND),
        ("SpeakableText", conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND),
    ] {
        startup
            .insert_value_kind_alias(alias, conduit_core::kind_id(kind))
            .unwrap();
    }
    let source = format!(
        "plot streamed_replies (
            >> events: ReplyEvent...| <= {}B
            parts: SpeakableText...| >>
        ) {{
            commit: speech/commit-generated-reply-stream
            events >> commit.generated
            commit.segments >> parts
        }}",
        MAXIMUM_GENERATED_REPLY_EVENT_BYTES,
    );
    let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
    let plot =
        expand_canonical_plot_for_authoring(&checked, "streamed_replies", &profiles).unwrap();
    let mut advertisement = crate::StdHost::new().advertisement().clone();
    advertisement
        .capabilities
        .push(conduit_std_offers::generated_reply_stream_commit_offer());
    let hosts = [advertisement.clone()];
    let placements = conduit_planner::default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let limit = ConnectionQueueLimits {
        item_capacity: 1,
        byte_capacity: MAXIMUM_GENERATED_REPLY_EVENT_BYTES as u32,
    };
    let boundaries = BTreeMap::from([
        (
            ForeBoundaryKey {
                direction: PortDirection::Input,
                front_port_id: "events".into(),
                track: ConnectionTrack::Payload,
            },
            limit,
        ),
        (
            ForeBoundaryKey {
                direction: PortDirection::Output,
                front_port_id: "parts".into(),
                track: ConnectionTrack::Payload,
            },
            limit,
        ),
    ]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: limit.item_capacity,
            connection_byte_capacity: limit.byte_capacity,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let inputs = ["First reply", "Second reply"]
        .into_iter()
        .enumerate()
        .flat_map(|(reply, text)| {
            [
                GeneratedReplyEvent::Delta {
                    reply: reply as u64,
                    chunk: GeneratedTextChunk::new(0, text.into()).unwrap(),
                },
                GeneratedReplyEvent::Completed {
                    reply: reply as u64,
                },
            ]
        })
        .map(|event| crate::ExternalForeInput {
            front_port_id: "events".into(),
            track: ConnectionTrack::Payload,
            bytes: event.encode().unwrap(),
        })
        .collect::<Vec<_>>();
    let mut host = crate::StdHost::from_advertisement(advertisement).unwrap();
    struct Sink;
    impl crate::ExternalForeOutputAdapter for Sink {
        fn deliver(&mut self, _: crate::ExternalForeDelivery) -> Result<(), String> {
            Ok(())
        }
    }
    let mut output = Sink;
    let report = host
        .run_external_plot_sequence_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut output,
            &mut std::io::sink(),
            &mut crate::ThreadTimer,
        )
        .unwrap();
    let segments = report
        .external_fore_deliveries
        .iter()
        .map(|delivery| {
            conduit_tongues::decode_speakable_segment(&delivery.bytes)
                .unwrap()
                .text
        })
        .collect::<Vec<_>>();
    assert_eq!(segments, ["First reply", "Second reply"]);
}
