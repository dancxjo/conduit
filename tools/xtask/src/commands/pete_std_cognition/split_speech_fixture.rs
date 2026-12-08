//! Exact fixture placement and recorded speech execution across two local Hosts.
use super::*;
use conduit_core::{process_owned_line_offer_with_limits, AuthorityGrant, LinkLimits};

#[path = "split_speech_execution.rs"]
mod execution;

pub(super) fn verify(
    plot: &conduit_plot::ExpandedAuthoringPlot,
    compute: &mut StdHost,
    voice: AuthorityGrant,
) {
    let member = compute.advertisement();
    let mut robot = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "host/pete-robot-speaker-fixture".into(),
            boot_id: "boot/pete-robot-speaker-fixture".into(),
            offer_generation: conduit_core::OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    );
    robot.install_fixture_speech_endpoint().unwrap();
    let ad = robot.advertisement();
    let selected = conduit_std_host::hosted_audio::HostedPlaybackSelection::deterministic_fixture(
        ad.boot_id.clone(),
        ad.offer_generation,
    );
    robot.attach_selected_playback(selected.clone()).unwrap();
    let owner = robot.advertisement();
    assert_ne!(owner.host_id, member.host_id);
    let playback = robot
        .continuous_playback_authority_grant("grant/pete-fixture/robot-speaker")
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
    let convert = gear("audio/convert-pcm-flow");
    assert_eq!(placement.by_gear[&ryan].host_id, member.host_id);
    assert_eq!(placement.by_gear[&convert].host_id, owner.host_id);
    assert_eq!(
        placement.by_gear[&gear("audio/continuous-play")].host_id,
        owner.host_id
    );
    let endpoint = gear(conduit_tongues::SPEECH_ENDPOINT_KIND);
    let recognizer = gear(conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND);
    assert_eq!(placement.by_gear[&recognizer].host_id, member.host_id);
    let endpoint_offer = conduit_std_offers::speech_endpoint_offer();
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
    let capture_bound = (conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32)
        .min(endpoint_offer.limits.max_queue_bytes)
        .min(recognition.limits.max_queue_bytes);
    let audio_bound = conduit_std_offers::RYAN_PCM_BLOCK_BYTES;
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
        ((endpoint, recognizer), vec![uplink.line_id.clone()]),
    ]);
    let line_ids = [line.line_id.clone(), uplink.line_id.clone()];
    let plan = plan_with_speech_routes(
        &advertisements,
        &placement,
        plot,
        true,
        false,
        &[
            BaseImplementationId::from("conduit.base/local@1"),
            base,
            capture_base,
        ],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &candidates,
            connection_item_capacity: 1,
            connection_byte_capacity: 16_384,
            authority_grants: &[voice, playback],
            protected_resource_grants: &[],
            line_offers: &[line, uplink],
        },
    )
    .unwrap();
    let realization = selected
        .continuous_realization_advertisement(owner.host_id.clone())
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
                conduit_audio::AUDIO_PCM_INFO_ID,
            )
        } else {
            assert_eq!(selected_line.line_id, line_ids[1]);
            (
                &owner.host_id,
                &member.host_id,
                capture_bound,
                conduit_audio::AUDIO_PCM_CLIP_INFO_ID,
            )
        };
        assert_eq!(&selected_line.binding.source.host_id, source);
        assert_eq!(&selected_line.binding.sink.host_id, sink);
        assert_eq!(cord.item_capacity, 1);
        assert_eq!(cord.byte_capacity, bound);
        assert_eq!(cord.value_kind.as_str(), value_kind);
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
