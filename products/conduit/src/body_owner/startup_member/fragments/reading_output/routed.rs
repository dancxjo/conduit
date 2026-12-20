//! Resolve a protected spoken route from the sealed Plan.
use super::*;
use conduit_core::{HostAdvertisement, LineSecurity, Plan, PlanFragment, PlannedGear};

pub(super) struct RoutedReading<'a> {
    pub(super) boundary: &'a PlanFragment,
    pub(super) speaker_fragment: &'a PlanFragment,
    pub(super) input: PortId,
    pub(super) output: PortId,
    pub(super) provider_sha256: String,
}

pub(super) fn prepare(
    plan: &BodyPlan,
    owner: &HostAdvertisement,
) -> Result<Option<ReadingOutput>, String> {
    let mut selected = None;
    let plans = plan.plots.iter().map(|plot| &plot.plan).chain(
        plan.mask_topologies
            .iter()
            .flat_map(|topology| &topology.chains)
            .map(|chain| &chain.plan),
    );
    for plan in plans {
        if let Some(route) = resolve(plan, owner)? {
            if selected.is_some() {
                return Err("spoken readings require one exact selected speaker Flow".into());
            }
            selected = Some(ReadingOutput {
                endpoint: ReadingEndpoint::from_fragment(route.boundary),
                input: route.input,
                output: route.output,
                provider_sha256: route.provider_sha256,
                speaker: SpeakerSelection::Routed {
                    endpoint: Box::new(ReadingEndpoint::from_fragment(route.speaker_fragment)),
                    play: None,
                },
                next_input: 0,
                next_reply: 0,
                pending: None,
                lookahead: None,
                last_reading: None,
                recent_speaker_text: VecDeque::with_capacity(RECENT_SPEAKER_PACKETS),
            });
        }
    }
    Ok(selected)
}

pub(super) fn resolve<'a>(
    plan: &'a Plan,
    owner: &HostAdvertisement,
) -> Result<Option<RoutedReading<'a>>, String> {
    let exact = |implementation: &str| {
        let mut placements = plan
            .fragments
            .iter()
            .flat_map(|fragment| fragment.placements.iter().map(move |gear| (fragment, gear)))
            .filter(|(_, gear)| gear.implementation_id.as_str() == implementation);
        let first = placements.next();
        if placements.next().is_some() {
            return Err(format!(
                "spoken route repeats selected implementation {implementation}"
            ));
        }
        Ok(first)
    };
    let send = exact(conduit_std_offers::SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION)?;
    let receive = exact(conduit_std_offers::PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION)?;
    let ((boundary, send), (return_boundary, receive)) = match (send, receive) {
        (None, None) => return Ok(None),
        (Some(send), Some(receive)) => (send, receive),
        _ => return Err("spoken route needs both exact forwarding placements".into()),
    };
    if boundary != return_boundary
        || boundary.host_id != owner.host_id
        || boundary.boot_id != owner.boot_id
        || boundary.offer_generation != owner.offer_generation
    {
        return Err("spoken route has no exact coordinator Fore fragment".into());
    }
    let (_, voice) = exact(conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION)?
        .ok_or("spoken route has no exact synthesis placement")?;
    let mut converters = plan
        .fragments
        .iter()
        .flat_map(|fragment| &fragment.placements)
        .filter(|gear| {
            gear.kind_id.as_str() == conduit_semantic_catalog::AUDIO_CONVERT_PCM_REPLY_KIND
        });
    let converter = converters
        .next()
        .filter(|_| converters.next().is_none())
        .ok_or("spoken route has no exact converter placement")?;
    let (speaker_fragment, speaker) =
        exact(conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION)?
            .ok_or("spoken route has no exact speaker placement")?;
    let speech_kind = conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND;
    let receipt_kind = conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_VALUE_KIND;
    let pcm_kind = conduit_std_host::spoken_face_mask::PCM_REPLY_EVENT_VALUE_KIND;
    for (source, source_port, sink, sink_port, kind) in [
        (send, "output", voice, "text", speech_kind),
        (voice, "audio", converter, "audio", pcm_kind),
        (converter, "converted", speaker, "audio", pcm_kind),
        (speaker, "completion", receive, "input", receipt_kind),
    ] {
        if !connects(plan, source, source_port, sink, sink_port, kind) {
            return Err("spoken route lacks an exact protected payload Cord".into());
        }
    }
    let port = |direction, placement: &PlannedGear, gear_port, kind, maximum_bytes| {
        let mut ports = boundary.fore_ports.iter().filter(|port| {
            port.direction == direction
                && port.placement_id == placement.placement_id
                && port.gear_port_id.as_str() == gear_port
                && port.value_kind.as_str() == kind
                && port.track == ConnectionTrack::Payload
                && port.temporal == (PortTemporal::Flow { closes: true })
                && port.selected_line.is_none()
                && port.byte_capacity as usize >= maximum_bytes
        });
        let first = ports.next()?;
        ports.next().is_none().then(|| first.front_port_id.clone())
    };
    let input = port(
        PortDirection::Input,
        send,
        "input",
        speech_kind,
        conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES,
    )
    .ok_or("spoken route has no exact committed speech ingress")?;
    let output = port(
        PortDirection::Output,
        receive,
        "output",
        receipt_kind,
        conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_BYTES,
    )
    .ok_or("spoken route has no exact playback receipt egress")?;
    let mut providers = voice
        .resources
        .iter()
        .filter_map(|resource| resource.content.as_ref())
        .filter(|content| {
            content.contract.content_profile.as_str() == "std/ryan-onnx-provider-closure@1"
                && content.owner_host == voice.host_id
                && content.owner_boot == voice.boot_id
                && content.contract.identity.digest() == content.contract.version.digest()
        });
    let provider = providers
        .next()
        .filter(|_| providers.next().is_none())
        .ok_or("spoken route has no exact selected Ryan provider content")?;
    use std::fmt::Write;
    let mut provider_sha256 = String::with_capacity(64);
    for byte in provider.contract.identity.digest() {
        write!(provider_sha256, "{byte:02x}").expect("String formatting cannot fail");
    }
    Ok(Some(RoutedReading {
        boundary,
        speaker_fragment,
        input,
        output,
        provider_sha256,
    }))
}

fn connects(
    plan: &Plan,
    source: &PlannedGear,
    source_port: &str,
    sink: &PlannedGear,
    sink_port: &str,
    kind: &str,
) -> bool {
    let Some(source_fragment) = plan
        .fragments
        .iter()
        .find(|fragment| fragment.placements.contains(source))
    else {
        return false;
    };
    let Some(sink_fragment) = plan
        .fragments
        .iter()
        .find(|fragment| fragment.placements.contains(sink))
    else {
        return false;
    };
    let Some(cord) = exact_cord(source_fragment, source, source_port, sink, sink_port, kind) else {
        return false;
    };
    if source_fragment.fragment_id == sink_fragment.fragment_id {
        return cord.selected_line.is_none() && cord.admitted_lines.is_empty();
    }
    exact_cord(sink_fragment, source, source_port, sink, sink_port, kind)
        .is_some_and(|sink_cord| sink_cord == cord)
        && cord.selected_line.as_ref().is_some_and(|line| {
            cord.permits_line(line)
                && cord.admitted_lines.iter().all(|admitted| {
                    admitted.contract.security == LineSecurity::AuthenticatedEncrypted
                })
                && line.binding.source.host_id == source.host_id
                && line.binding.source.boot_id == source.boot_id
                && line.binding.sink.host_id == sink.host_id
                && line.binding.sink.boot_id == sink.boot_id
        })
}

fn exact_cord<'a>(
    fragment: &'a PlanFragment,
    source: &PlannedGear,
    source_port: &str,
    sink: &PlannedGear,
    sink_port: &str,
    kind: &str,
) -> Option<&'a conduit_core::PlannedConnection> {
    let mut cords = fragment.connections.iter().filter(|cord| {
        cord.source_placement_id == source.placement_id
            && cord.source_port_id.as_str() == source_port
            && cord.sink_placement_id == sink.placement_id
            && cord.sink_port_id.as_str() == sink_port
            && cord.value_kind.as_str() == kind
            && cord.track == ConnectionTrack::Payload
            && cord.pressure_policy == conduit_core::DeliveryPressurePolicy::PreserveOrder
            && cord.temporal == (PortTemporal::Flow { closes: true })
    });
    let first = cords.next()?;
    cords.next().is_none().then_some(first)
}
