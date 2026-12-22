//! Finite staging for PCM delivered to one planned stream converter.
use super::*;
use conduit_core::ConfigurationValue;

impl BodyLiveForeQueue {
    /// Stage exact manual capture requests on a sealed converted microphone Flow.
    pub fn for_microphone_clip_sequence_plan(
        plan: &Plan,
        control: RunControl,
        slots: usize,
        maximum_requests: u16,
    ) -> Result<Self, String> {
        Self::prepare_microphone_clip_sequence_flow(plan, control, slots, maximum_requests, 1)
    }

    pub(super) fn prepare_microphone_clip_sequence_flow(
        plan: &Plan,
        control: RunControl,
        slots: usize,
        maximum_requests: u16,
        input_count: usize,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || plan.fragments.len() != 1 || !plan.activations.is_empty() {
            return Err("microphone sequence requires one ordinary sealed local Plan".into());
        }
        if maximum_requests == 0
            || maximum_requests > conduit_semantic_catalog::MAXIMUM_MICROPHONE_CLIP_REQUESTS
            || slots == 0
            || slots > MAX_LIVE_FORE_SLOTS
            || slots > usize::from(maximum_requests)
        {
            return Err("microphone sequence queue exceeds its admitted bounds".into());
        }
        let fragment = &plan.fragments[0];
        let inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let mut requests = inputs.clone().filter(|port| {
            port.gear_port_id.as_str() == "request"
                && has_pcm_target(
                    fragment,
                    port,
                    conduit_semantic_catalog::MICROPHONE_CLIP_SEQUENCE_KIND,
                    conduit_std_offers::MICROPHONE_CLIP_SEQUENCE_IMPLEMENTATION,
                )
        });
        let port = requests.next().ok_or("microphone request Fore is absent")?;
        if inputs.count() != input_count
            || requests.next().is_some()
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.track != ConnectionTrack::Payload
            || port.value_kind.as_str() != conduit_text::TEXT_VALUE_KIND
            || port.byte_capacity != 16
            || port.selected_line.is_some()
            || port.abnormal_kind.is_some()
        {
            return Err("capture requests require one exact converted microphone Fore".into());
        }
        Ok(Self::bounded_local_flow(
            plan,
            port,
            control,
            slots,
            maximum_requests,
        ))
    }

    /// Stage a finite Flow of already-delimited clips for one recognition Back.
    pub fn for_recognition_windows_plan(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        maximum_windows: u16,
    ) -> Result<Self, String> {
        Self::prepare_recognition_windows_flow(plan, control, queue_slots, maximum_windows, 1)
    }

    pub(super) fn prepare_recognition_windows_flow(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        maximum_windows: u16,
        input_count: usize,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || plan.fragments.len() != 1 || !plan.activations.is_empty() {
            return Err("recognition windows require one ordinary sealed local Plan".into());
        }
        if maximum_windows == 0
            || maximum_windows > conduit_tongues::MAXIMUM_RECOGNITION_WINDOWS
            || queue_slots == 0
            || queue_slots > MAX_LIVE_FORE_SLOTS
            || queue_slots > usize::from(maximum_windows)
        {
            return Err("recognition window queue exceeds its admitted bounds".into());
        }
        let fragment = &plan.fragments[0];
        let inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let mut clip_inputs = inputs.clone().filter(|port| {
            port.gear_port_id.as_str() == "clip"
                && has_pcm_target(
                    fragment,
                    port,
                    conduit_tongues::SPEECH_RECOGNIZE_WINDOWS_KIND,
                    conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION,
                )
        });
        let port = clip_inputs
            .next()
            .ok_or("recognition window Fore is absent")?;
        if inputs.count() != input_count
            || clip_inputs.next().is_some()
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.track != ConnectionTrack::Payload
            || port.value_kind.as_str() != conduit_audio::AUDIO_PCM_CLIP_INFO_ID
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
            || port.byte_capacity > conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32
        {
            return Err("live clips require one selected local recognition window Flow".into());
        }
        Ok(Self::bounded_local_flow(
            plan,
            port,
            control,
            queue_slots,
            maximum_windows,
        ))
    }

    pub fn for_pcm_conversion_plan(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
    ) -> Result<Self, String> {
        Self::prepare_pcm_flow(plan, control, queue_slots, 1)
    }

    /// Stage one bounded capture window without selecting a microphone.
    pub fn for_speech_window_plan(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        maximum_blocks: u16,
    ) -> Result<Self, String> {
        Self::prepare_speech_window_flow(plan, control, queue_slots, maximum_blocks, 1)
    }

    pub(super) fn prepare_speech_window_flow(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        maximum_blocks: u16,
        input_count: usize,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || plan.fragments.len() != 1 || !plan.activations.is_empty() {
            return Err("speech window input requires one ordinary sealed local Plan".into());
        }
        if maximum_blocks == 0
            || usize::from(maximum_blocks) > conduit_tongues::MAXIMUM_ACOUSTIC_WINDOW_ITEMS
            || queue_slots == 0
            || queue_slots > MAX_LIVE_FORE_SLOTS
            || queue_slots > usize::from(maximum_blocks)
        {
            return Err("speech window input exceeds its admitted bounds".into());
        }
        let fragment = &plan.fragments[0];
        let inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let mut windows = inputs.clone().filter(|port| {
            port.gear_port_id.as_str() == "frames"
                && (has_pcm_target(
                    fragment,
                    port,
                    conduit_tongues::SPEECH_WINDOW_TO_CLIP_KIND,
                    conduit_std_offers::SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION,
                ) || has_pcm_target(
                    fragment,
                    port,
                    conduit_tongues::SPEECH_ENDPOINT_KIND,
                    conduit_std_offers::SPEECH_ENDPOINT_IMPLEMENTATION,
                ))
        });
        let port = windows.next().ok_or("speech window Fore is absent")?;
        if inputs.count() != input_count
            || windows.next().is_some()
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.track != ConnectionTrack::Payload
            || port.value_kind.as_str() != conduit_audio::AUDIO_PCM_INFO_ID
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
            || port.byte_capacity
                > conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                    + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32
        {
            return Err("live PCM is not routed to one selected local speech window".into());
        }
        Ok(Self::bounded_local_flow(
            plan,
            port,
            control,
            queue_slots,
            maximum_blocks,
        ))
    }

    pub(super) fn prepare_pcm_flow(
        plan: &Plan,
        control: RunControl,
        queue_slots: usize,
        input_count: usize,
    ) -> Result<Self, String> {
        if !verify_plan(plan) || plan.fragments.len() != 1 || !plan.activations.is_empty() {
            return Err("live PCM requires one ordinary sealed local Plan".into());
        }
        let fragment = &plan.fragments[0];
        let inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let mut converters = inputs.clone().filter(|port| {
            port.gear_port_id.as_str() == "audio"
                && has_pcm_target(
                    fragment,
                    port,
                    conduit_semantic_catalog::AUDIO_CONVERT_PCM_STREAM_KIND,
                    conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION,
                )
        });
        let port = converters
            .next()
            .ok_or("live PCM converter Fore is absent")?;
        if inputs.count() != input_count
            || converters.next().is_some()
            || port.temporal != (PortTemporal::Flow { closes: true })
            || port.track != ConnectionTrack::Payload
            || port.value_kind.as_str() != conduit_audio::AUDIO_PCM_INFO_ID
            || port.abnormal_kind.is_some()
            || port.selected_line.is_some()
            || port.byte_capacity != conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_INPUT_BYTES
        {
            return Err(
                "live PCM requires one local closing PCM Flow with the converter bound".into(),
            );
        }
        let placement = fragment
            .placements
            .iter()
            .find(|placement| placement.placement_id == port.placement_id)
            .ok_or("live PCM is not routed to the selected stream converter")?;
        let maximum_items = placement
            .configuration
            .iter()
            .find_map(|entry| match &entry.value {
                ConfigurationValue::U64(value)
                    if entry.key.as_str() == conduit_semantic_catalog::AUDIO_MAXIMUM_BLOCKS_KEY
                        && *value > 0
                        && *value
                            <= u64::from(conduit_semantic_catalog::AUDIO_STREAM_MAXIMUM_BLOCKS) =>
                {
                    Some(*value as u16)
                }
                _ => None,
            })
            .ok_or("live PCM converter has no finite block budget")?;
        if queue_slots == 0
            || queue_slots > MAX_LIVE_FORE_SLOTS
            || queue_slots > usize::from(maximum_items)
        {
            return Err("live PCM queue exceeds its admitted slots".into());
        }
        Ok(Self::bounded_local_flow(
            plan,
            port,
            control,
            queue_slots,
            maximum_items,
        ))
    }
}

fn has_pcm_target(
    fragment: &conduit_core::PlanFragment,
    port: &PlannedForePort,
    kind: &str,
    implementation: &str,
) -> bool {
    fragment.placements.iter().any(|placement| {
        placement.placement_id == port.placement_id
            && placement.kind_id.as_str() == kind
            && placement.implementation_id.as_str() == implementation
    })
}
