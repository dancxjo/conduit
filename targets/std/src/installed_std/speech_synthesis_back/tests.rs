use super::*;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    HostCallOutcome,
};

fn value(slot: u16, byte_len: u32) -> ValueRef {
    ValueRef {
        slot,
        generation: 1,
        byte_len,
    }
}

fn input_step(operation: &mut SpeechSynthesisBack, value: ValueRef) -> (StepOutcome, StepIo<1>) {
    let mut io = StepIo::test_frame(
        [Some(value)],
        [false],
        [Some(conduit_std_offers::SPEECH_PCM_BLOCK_BYTES)],
        None,
        8,
    );
    let outcome = operation.step(&mut io, &StepInputBytes::test_frame([None], None));
    (outcome, io)
}

fn completion_step(
    operation: &mut SpeechSynthesisBack,
    request: u32,
    output: Option<BoundedValueRef>,
) -> (StepOutcome, StepIo<1>) {
    let mut io = StepIo::test_frame(
        [None],
        [false],
        [Some(conduit_std_offers::SPEECH_PCM_BLOCK_BYTES)],
        Some((
            RequestId(request),
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output,
                failure: None,
            },
        )),
        8,
    );
    let outcome = operation.step(&mut io, &StepInputBytes::test_frame([None], None));
    (outcome, io)
}

#[test]
fn operation_pulls_one_block_only_after_each_emit_commits() {
    let mut operation = SpeechSynthesisBack {
        continuation: value(9, 1),
        pending: None,
        next_request: 0,
        emitted_blocks: 0,
        maximum_blocks: 2,
        maximum_block_bytes: conduit_std_offers::SPEECH_PCM_BLOCK_BYTES,
        streaming: false,
        input_closed: false,
        started: false,
        finished: false,
    };
    let (outcome, io) = input_step(&mut operation, value(1, 7));
    assert_eq!(outcome, StepOutcome::Progress);
    assert_eq!(
        io.test_host_request().map(|request| request.0),
        Some(RequestId(0))
    );
    let output = BoundedValueRef::new(
        value(2, conduit_std_offers::SPEECH_PCM_BLOCK_BYTES),
        conduit_std_offers::SPEECH_PCM_BLOCK_BYTES,
    )
    .unwrap();
    let (outcome, io) = completion_step(&mut operation, 0, Some(output));
    assert_eq!(outcome, StepOutcome::Progress);
    assert_eq!(io.test_output(PortId(0)), Some(output.value));
    assert_eq!(
        io.test_host_request().map(|request| request.0),
        Some(RequestId(1))
    );
}

#[test]
fn operation_refuses_a_provider_block_beyond_the_admitted_count() {
    let mut operation = SpeechSynthesisBack {
        continuation: value(9, 1),
        pending: Some(RequestId(2)),
        next_request: 3,
        emitted_blocks: 2,
        maximum_blocks: 2,
        maximum_block_bytes: conduit_std_offers::SPEECH_PCM_BLOCK_BYTES,
        streaming: false,
        input_closed: false,
        started: true,
        finished: false,
    };
    let output =
        BoundedValueRef::new(value(3, 1), conduit_std_offers::SPEECH_PCM_BLOCK_BYTES).unwrap();
    assert!(matches!(
        completion_step(&mut operation, 2, Some(output)).0,
        StepOutcome::Fail(Failure {
            code: FailureCode::WorkBudgetExhausted,
            ..
        })
    ));
}

#[test]
fn streaming_operation_synthesizes_ordered_segments_until_input_closes() {
    let mut operation = SpeechSynthesisBack {
        continuation: value(9, 1),
        pending: None,
        next_request: 0,
        emitted_blocks: 0,
        maximum_blocks: 4,
        maximum_block_bytes: conduit_std_offers::SPEECH_PCM_BLOCK_BYTES,
        streaming: true,
        input_closed: false,
        started: false,
        finished: false,
    };
    let (outcome, io) = input_step(&mut operation, value(1, 128));
    assert_eq!(outcome, StepOutcome::Progress);
    assert_eq!(
        io.test_host_request().map(|request| request.0),
        Some(RequestId(0))
    );
    assert_eq!(
        completion_step(&mut operation, 0, None).0,
        StepOutcome::Progress
    );
    let (outcome, io) = input_step(&mut operation, value(2, 128));
    assert_eq!(outcome, StepOutcome::Progress);
    assert_eq!(
        io.test_host_request().map(|request| request.0),
        Some(RequestId(1))
    );
    assert_eq!(
        completion_step(&mut operation, 1, None).0,
        StepOutcome::Progress
    );
    let mut io = StepIo::test_frame([None], [true], [None], None, 8);
    assert_eq!(
        operation.step(&mut io, &StepInputBytes::test_frame([None], None)),
        StepOutcome::Complete
    );
    assert!(io.test_consumed_closed(PortId(0)));
    assert!(io.test_discards().contains(&Some(operation.continuation)));
}

#[test]
fn fake_provider_emits_three_canonical_contiguous_profile_blocks() {
    let blocks: [Vec<u8>; 3] = core::array::from_fn(|index| {
        let header = conduit_audio::PcmFrameHeader::new(
            conduit_audio::PcmSampleRepresentation::Signed16LittleEndian,
            22_050,
            conduit_audio::PcmChannelLayout::Mono,
            4,
            0x5350_4545_4348,
            index as u64 * 4,
            false,
        )
        .unwrap();
        header.encode_frame(&[0; 8]).unwrap()
    });
    let mut host = FakeSpeechHost {
        blocks,
        next: 0,
        active: false,
    };
    for (index, input) in [b"Rosehip".as_slice(), &[0], &[0]].into_iter().enumerate() {
        let block = host.execute(input).unwrap().unwrap();
        let (header, payload) = conduit_audio::PcmFrameHeader::decode_frame(block).unwrap();
        assert_eq!(header.sample_rate_hz, 22_050);
        assert_eq!(header.layout, conduit_audio::PcmChannelLayout::Mono);
        assert_eq!(header.start_frame, index as u64 * 4);
        assert_eq!(payload.len(), 8);
    }
    assert_eq!(host.execute(&[0]).unwrap(), None);
}

#[test]
fn ryan_plan_seals_voice_custody_and_limits_before_back_preparation() {
    use conduit_core::{
        authority_grant, kind_id, resource_offer, BaseImplementationId, ResourceAccessMode,
        ResourceContentOffer, ResourceContentRequirement, ResourceRetention,
        ResourceSemanticIdentity, ResourceSharing, ResourceVersionIdentity,
    };
    use conduit_planner::{
        default_expanded_placements, plan_expanded_authoring_with_options, PlanningOptions,
    };
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
        ProfileCatalog, StartupCatalog,
    };
    use conduit_std_offers::{ryan_streaming_offer, RYAN_CONTENT_PROFILE, RYAN_RESOURCE_CLASS};
    use std::collections::BTreeMap;

    let content = ResourceContentRequirement {
        identity: ResourceSemanticIdentity::from_digest([3; 32]),
        version: ResourceVersionIdentity::from_digest([7; 32]),
        content_profile: kind_id(RYAN_CONTENT_PROFILE),
        maximum_bytes: 80 * 1024 * 1024,
        maximum_items: 4,
        retention: ResourceRetention::Boot,
        sharing: ResourceSharing::ImmutableReadMany,
        access: ResourceAccessMode::ReadPublished,
        generation_slots: 1,
        reader_leases: 1,
        publication_slots: 0,
        sensitive: false,
    };
    let offer = ryan_streaming_offer(content.clone());
    let mut host = crate::StdHost::new().advertisement().clone();
    let mut resource = resource_offer("test/ryan-provider", RYAN_RESOURCE_CLASS, 1);
    resource.content = Some(ResourceContentOffer {
        contract: content,
        owner_host: host.host_id.clone(),
        owner_boot: host.boot_id.clone(),
        base_id: "test/ryan-base".into(),
        residence_profile: kind_id("std/test-ryan-local-files@1"),
    });
    let grant = authority_grant(
        "test/ryan-worker",
        &offer.authority_requirements[0],
        host.host_id.clone(),
        host.boot_id.clone(),
        offer.capability_id.clone(),
    );
    host.capabilities
        .retain(|existing| existing.kind_id != offer.kind_id);
    host.capabilities.push(offer);
    host.resources.push(resource);
    let source = r#"plot ryan (
        >> parts: SpeakableText...|
        pcm: PcmFrames...| >>
    ) {
        voice: speech/synthesize-stream(language-request = { language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty) }, maximum-output-bytes = 131072, maximum-audio-millis = 6000, maximum-segments = 2)
        parts >> voice.text
        voice.audio >> pcm
    }"#;
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
    startup
        .insert_value_kind_alias(
            "SpeakableText",
            kind_id(conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND),
        )
        .unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored = expand_canonical_plot_for_authoring(&checked, "ryan", &profiles).unwrap();
    let hosts = [host];
    let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (conduit_core::PortDirection::Input, "parts", 2048),
        (
            conduit_core::PortDirection::Output,
            "pcm",
            conduit_std_offers::RYAN_PCM_BLOCK_BYTES,
        ),
    ]
    .into_iter()
    .map(|(direction, name, byte_capacity)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: conduit_core::ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity,
            },
        )
    })
    .collect();
    let plan = plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 2048,
            authority_grants: &[grant],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    let exact = &plan.fragments[0].placements[0];
    let factory = crate::installed_std::catalog::factory(&exact.implementation_id).unwrap();
    let budget = (factory.budget)(exact).unwrap();
    assert!(budget.host_requests > 2);
    let mut wrong_boot = exact.clone();
    wrong_boot.resources[0].content.as_mut().unwrap().owner_boot = "boot/stale".into();
    assert!((factory.budget)(&wrong_boot).is_err());
    let mut excessive = exact.clone();
    excessive
        .configuration
        .iter_mut()
        .find(|entry| entry.key == "maximum-output-bytes")
        .unwrap()
        .value = ConfigurationValue::U64(u64::from(conduit_tongues::MAXIMUM_STREAM_PCM_BYTES) + 2);
    assert!((factory.budget)(&excessive).is_err());
}
