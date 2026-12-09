//! Exact fixture placement and recorded speech execution across two local Hosts.
use super::*;
use conduit_core::{process_owned_line_offer_with_limits, AuthorityGrant, LinkLimits};

#[path = "split_speech_body_scope.rs"]
mod body_scope;
#[path = "split_speech_execution.rs"]
mod execution;

pub(super) fn verify(
    plot: &conduit_plot::ExpandedAuthoringPlot,
    compute: &mut StdHost,
    voice: AuthorityGrant,
) {
    let mut robot = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "host/pete-robot-speaker-fixture".into(),
            boot_id: "boot/pete-robot-speaker-fixture".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    );
    robot.install_fixture_speech_endpoint().unwrap();
    let microphone = std::env::var_os("PETE_STANDING_CAPTURE_DISCOVERY").map(|path| {
        use conduit_std_host::hosted_microphone::{
            AlsaMicrophoneDiscovery, AlsaMicrophoneFormat, MicrophoneLimits,
        };
        let discovery = AlsaMicrophoneDiscovery::inspect(PathBuf::from(path)).unwrap();
        assert_eq!(discovery.observations.len(), 1);
        let observation = discovery.observations[0].clone();
        let adapter = discovery
            .initialize_with_format(
                &observation,
                MicrophoneLimits {
                    capture_milliseconds: 1,
                    timeout: std::time::Duration::from_secs(2),
                },
                AlsaMicrophoneFormat::AlsaPlug,
            )
            .unwrap();
        robot.attach_microphone(adapter).unwrap();
        robot
            .standing_microphone_authority_grant("grant/pete-fixture/standing-capture")
            .unwrap()
    });
    let endpoint_offer = conduit_std_offers::speech_endpoint_offer();
    if microphone.is_some()
        && !compute
            .advertisement()
            .capabilities
            .iter()
            .any(|offer| offer.capability_id == endpoint_offer.capability_id)
    {
        compute.install_fixture_speech_endpoint().unwrap();
    }
    let member = compute.advertisement();
    let ad = robot.advertisement();
    let selected = conduit_std_host::hosted_audio::HostedPlaybackSelection::deterministic_fixture(
        ad.boot_id.clone(),
        ad.offer_generation,
    );
    robot.attach_selected_playback(selected.clone()).unwrap();
    let owner = robot.advertisement();
    assert_ne!(owner.host_id, member.host_id);
    let playback = robot
        .reply_playback_authority_grant("grant/pete-fixture/robot-speaker")
        .unwrap();
    let advertisements = [member.clone(), owner.clone()];
    let mut placement = default_expanded_placements(&plot.expanded, &advertisements).unwrap();
    let gear = |kind| {
        plot.expanded
            .gears
            .iter()
            .find(|g| g.kind_id.as_str() == kind)
            .expect("one expected fixture Gear")
            .gear_id
            .clone()
    };
    let ryan = gear("speech/synthesize-reply-events");
    let convert = gear("audio/convert-pcm-replies");
    assert_eq!(placement.by_gear[&ryan].host_id, member.host_id);
    assert_eq!(placement.by_gear[&convert].host_id, owner.host_id);
    assert_eq!(
        placement.by_gear[&gear("audio/play-pcm-replies")].host_id,
        owner.host_id
    );
    let endpoint = gear(conduit_tongues::SPEECH_ENDPOINT_KIND);
    let recognizer = gear(conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND);
    assert_eq!(placement.by_gear[&recognizer].host_id, member.host_id);
    let (uplink_source, uplink_sink, capture_bound, capture_kind) = if microphone.is_some() {
        placement.by_gear.insert(
            endpoint.clone(),
            conduit_planner::PlacementChoice {
                host_id: member.host_id.clone(),
                capability_id: endpoint_offer.capability_id,
            },
        );
        (
            gear(conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND),
            endpoint,
            conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
            conduit_audio::AUDIO_PCM_INFO_ID,
        )
    } else {
        placement.by_gear.insert(
            endpoint.clone(),
            conduit_planner::PlacementChoice {
                host_id: owner.host_id.clone(),
                capability_id: endpoint_offer.capability_id,
            },
        );
        let recognition = member
            .capabilities
            .iter()
            .find(|offer| offer.capability_id == placement.by_gear[&recognizer].capability_id)
            .unwrap();
        let clip_bound = (conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32)
            .min(endpoint_offer.limits.max_queue_bytes)
            .min(recognition.limits.max_queue_bytes);
        (
            endpoint,
            recognizer,
            clip_bound,
            conduit_audio::AUDIO_PCM_CLIP_INFO_ID,
        )
    };
    let audio_bound = conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES;
    let base = BaseImplementationId::from("fixture/pete-pcm-return@1");
    let mut line = process_owned_line_offer_with_limits(
        "line/fixture/pete-pcm-return",
        "binding/fixture/pete-pcm-return",
        base.clone(),
        "base-instance/fixture/pete-pcm-return",
        member,
        owner,
        LinkLimits {
            maximum_in_flight_items: 1,
            maximum_payload_bytes: audio_bound,
            maximum_buffered_bytes: audio_bound,
            maximum_frame_bytes: 8_192,
        },
    );
    line.contract.scope = conduit_core::LineScope::PointToPoint;
    let capture_base = BaseImplementationId::from("fixture/pete-pcm-uplink@1");
    let mut uplink = process_owned_line_offer_with_limits(
        "line/fixture/pete-pcm-uplink",
        "binding/fixture/pete-pcm-uplink",
        capture_base.clone(),
        "base-instance/fixture/pete-pcm-uplink",
        owner,
        member,
        LinkLimits {
            maximum_in_flight_items: 1,
            maximum_payload_bytes: capture_bound,
            maximum_buffered_bytes: capture_bound,
            maximum_frame_bytes: capture_bound + 8_192,
        },
    );
    uplink.contract.scope = conduit_core::LineScope::PointToPoint;
    let candidates = BTreeMap::from([
        ((ryan, convert), vec![line.line_id.clone()]),
        ((uplink_source, uplink_sink), vec![uplink.line_id.clone()]),
    ]);
    let line_ids = [line.line_id.clone(), uplink.line_id.clone()];
    let bases = [
        BaseImplementationId::from("conduit.base/local@1"),
        base,
        capture_base,
    ];
    let offers = [line, uplink];
    let plan = |grants: &[AuthorityGrant]| {
        plan_with_speech_routes(
            &advertisements,
            &placement,
            plot,
            true,
            false,
            &bases,
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &candidates,
                connection_item_capacity: 1,
                connection_byte_capacity: 16_384,
                authority_grants: grants,
                protected_resource_grants: &[],
                line_offers: &offers,
            },
        )
    };
    let mut grants = vec![voice, playback];
    if let Some(microphone) = microphone.as_ref() {
        let refusal = plan(&grants).unwrap_err();
        assert!(refusal.contains("AuthorityGrantMissing"), "{refusal}");
        println!("Standing capture refused without its selected grant: {refusal}");
        grants.push(microphone.clone());
    }
    let plan = plan(&grants).unwrap();
    let realization = selected
        .reply_realization_advertisement(owner.host_id.clone())
        .unwrap();
    let observation = selected.resource_observation(
        owner.host_id.clone(),
        conduit_core::SignId::from("sign/pete-fixture/robot-speaker"),
    );
    let plan = conduit_planner::seal_exact_plan_with_selected_realizations(
        plan,
        &advertisements,
        &[realization],
        &[observation],
    )
    .unwrap();
    assert_eq!(plan.fragments.len(), 2);
    let matched: Vec<_> = plan
        .fragments
        .iter()
        .flat_map(|fragment| &fragment.connections)
        .filter(|cord| cord.selected_line.is_some())
        .collect();
    assert_eq!(matched.len(), 4);
    for cord in &matched {
        let selected_line = cord.selected_line.as_ref().unwrap();
        let (source, sink, bound, value_kind) = if selected_line.line_id == line_ids[0] {
            (
                &member.host_id,
                &owner.host_id,
                audio_bound,
                conduit_audio::PCM_REPLY_EVENT_VALUE_KIND,
            )
        } else {
            assert_eq!(selected_line.line_id, line_ids[1]);
            (&owner.host_id, &member.host_id, capture_bound, capture_kind)
        };
        assert_eq!(&selected_line.binding.source.host_id, source);
        assert_eq!(&selected_line.binding.sink.host_id, sink);
        assert_eq!(cord.item_capacity, 1);
        assert_eq!(cord.byte_capacity, bound);
        assert_eq!(cord.value_kind.as_str(), value_kind);
    }
    if microphone.is_some() {
        body_scope::verify(&plan, &advertisements);
        let clock = verify_standing_capture(
            &plan,
            &owner.host_id,
            &member.host_id,
            capture_bound,
            audio_bound,
        );
        if std::env::var_os("PETE_STANDING_CAPTURE_REPLAY").is_some() {
            whisper_reply_fixture::set_standing_clock(clock);
            execution::standing::run(compute, &mut robot, plot, &plan);
        }
        return;
    }
    let pcm_input = plan
        .fragments
        .iter()
        .find(|fragment| fragment.host_id == owner.host_id)
        .unwrap()
        .fore_ports
        .iter()
        .find(|fore| fore.front_port_id.as_str() == "pcm")
        .unwrap();
    assert_eq!(
        pcm_input.byte_capacity,
        conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES
    );
    println!(
        "Fixture Plan {} seals PCM ingress at {} bytes on {}, a {capture_bound}-byte clip uplink and a {}-byte return Cord to {}",
        plan.plan_id.as_str(),
        pcm_input.byte_capacity,
        owner.host_id.as_str(),
        audio_bound,
        owner.host_id.as_str()
    );
    execution::run(compute, &mut robot, plot, &plan);
}

fn verify_standing_capture(
    plan: &conduit_core::Plan,
    host: &conduit_core::HostId,
    compute: &conduit_core::HostId,
    pcm_bound: u32,
    reply_bound: u32,
) -> u64 {
    use conduit_semantic_catalog::MICROPHONE_STANDING_PCM_SOURCE_KIND;
    let fragment = plan
        .fragments
        .iter()
        .find(|fragment| &fragment.host_id == host)
        .unwrap();
    assert!(!fragment
        .fore_ports
        .iter()
        .any(|fore| fore.front_port_id.as_str() == "pcm"));
    let capture = fragment
        .placements
        .iter()
        .find(|gear| gear.kind_id.as_str() == MICROPHONE_STANDING_PCM_SOURCE_KIND)
        .unwrap();
    let compute = plan
        .fragments
        .iter()
        .find(|part| &part.host_id == compute)
        .unwrap();
    let endpoint = compute
        .placements
        .iter()
        .find(|gear| gear.kind_id.as_str() == conduit_tongues::SPEECH_ENDPOINT_KIND)
        .unwrap();
    let recognizer = compute
        .placements
        .iter()
        .find(|gear| {
            gear.kind_id.as_str() == conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND
        })
        .unwrap();
    let clip = compute
        .connections
        .iter()
        .find(|cord| {
            cord.source_placement_id == endpoint.placement_id
                && cord.sink_placement_id == recognizer.placement_id
        })
        .unwrap();
    assert!(clip.selected_line.is_none());
    assert_eq!(
        capture.implementation_id.as_str(),
        conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION
    );
    assert_eq!(capture.resources.len(), 1);
    let cord = fragment
        .connections
        .iter()
        .find(|cord| {
            cord.source_placement_id == capture.placement_id
                && cord.sink_placement_id == endpoint.placement_id
        })
        .unwrap();
    assert!(cord.selected_line.is_some());
    assert_eq!(cord.item_capacity, 1);
    assert_eq!(
        cord.byte_capacity,
        conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES
    );
    let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
    let capture_node = lowered
        .identity
        .node_for_placement(&capture.placement_id)
        .unwrap();
    let call = lowered
        .host_calls
        .iter()
        .find(|call| call.node == capture_node)
        .unwrap();
    assert_eq!(
        call.contract_id.as_str(),
        conduit_std_offers::MICROPHONE_PCM_OPERATION
    );
    println!(
        "Standing capture Plan {} lowers exact {} on {} with a {pcm_bound}-byte PCM uplink, a {}-byte local clip Cord and {reply_bound}-byte reply Cord",
        plan.plan_id.as_str(), call.contract_id.as_str(), host.as_str(), clip.byte_capacity,
    );
    u64::from(capture_node.0) + 1
}
