mod address_detect_back;
mod alife_backs;
mod alife_host;
mod ambient_home_back;
mod ambient_home_factory;
mod ambient_home_route;
mod audio_pitch_analysis_back;
mod audio_play_back;
mod audio_spectral_analysis_back;
mod audio_stream_budget;
mod audio_time_analysis_back;
mod audio_tone_back;
mod back;
mod back_capacity;
mod back_kind;
mod back_step;
mod body_chat_prompt_back;
mod body_conversation_context_back;
pub(crate) mod body_kernel;
mod body_scan_back;
mod bool_face;
mod calendar_proposal_back;
mod calendar_proposal_codec;
pub(super) mod calendar_proposal_encoding;
mod calendar_provider_back;
mod calendar_provider_host;
mod catalog;
mod committed_chat_face_back;
pub(super) mod contract;
mod coordinate_back;
mod enclosure_back;
mod enclosure_comparison_back;
mod enclosure_comparison_cords;
pub(crate) use enclosure_back::{offer as enclosure_offer, owns_offer as owns_enclosure_offer};
pub(crate) use enclosure_comparison_back::{
    offer as enclosure_comparison_offer, owns_offer as owns_enclosure_comparison_offer,
    validate_fragment as validate_enclosure_comparison_fragment,
    validate_result_routes as validate_enclosure_comparison_result_routes,
};
mod count_backs;
mod creche_back;
mod deadline_host;
mod distance_frequency_back;
mod dsp_demand_back;
mod episode_context_back;
mod episode_integration_back;
mod episode_loop_back;
mod episode_memory_back;
mod episode_retrieval_context_back;
mod episode_retrieval_producer_back;
mod experience_evidence_back;
#[cfg(test)]
mod experience_evidence_back_tests;
mod experience_model_request;
mod external_fore_feeder;
mod external_websocket;
mod external_websocket_host;
mod facade;
mod face_contribution_back;
mod face_contribution_route;
pub(crate) mod factory;
mod final_normalized_pattern_back;
mod flow_first_back;
mod flow_gate_back;
mod flow_pressure_backs;
#[cfg(test)]
mod flow_pressure_plot_tests;
mod flow_state_backs;
mod fragment_profile;
mod generated_speech_commit_back;
mod generated_validation_backs;
pub(crate) mod hosted_frame_back;
mod house_prompt_back;
mod http;
mod http_host;
mod ieee_back;
mod image_text_back;
mod image_text_record_back;
mod indicator_host;
mod input_semantic_backs;
mod instrument_map_back;
mod ipa_constructor_back;
pub(crate) use coordinate_back::{offer as coordinate_offer, owns_offer as owns_coordinate_offer};
pub(crate) mod closed_numerical_scope;
mod near_back;
#[cfg(target_os = "linux")]
pub(crate) mod numeric_values;
mod numerical_back;
mod patchbay_interaction_factory;
mod pcm_block_back;
mod pcm_clip_frames_back;
mod prepared_face_route;
mod quantity_observation_factory;
mod quantity_observation_route;
mod reported_generation_factory;
mod reported_generation_route;
mod resident_chat_route;
pub use reported_generation_route::PreparedIndependentRecordingHistoryFace;
mod startup_chime_back;
mod startup_contract;
mod startup_source_back;
mod temporal_evidence_back;
pub(crate) use ieee_back::{offer as ieee_offer, owns_offer as owns_ieee_offer};
pub(crate) use near_back::{
    admitted as prepare_near_value, algorithm as near_algorithm,
    enclosed_offers as enclosed_near_offers, offers as near_offers, owns_offer as owns_near_offer,
    IMPLEMENTATION as NEAR_VALUE_IMPLEMENTATION,
};
mod committed_fore;
mod native_source_dispatch;
pub(crate) use native_source_dispatch::supports_with_adapters;
mod fore_outputs;
pub use committed_fore::{CommittedForeScope, CommittedForeValue};
pub use numerical_back::validate_recorded_closed_numerical_offer;
pub(crate) use numerical_back::{offers as numerical_offers, owns_offer as owns_numerical_offer};
pub(crate) mod parsec_instruction_source_admission;
pub(crate) mod parsec_instruction_source_back;
mod quantity_conversion_back;
pub(super) use quantity_conversion_back::offers as quantity_conversion_offers;
mod fusion;
mod json_backs;
mod json_summary_back;
mod kernel_preparation;
mod keyboard_input_back;
mod keyboard_input_binding;
mod keyboard_input_completion;
mod keyboard_input_host;
mod layout_backs;
mod local_model_back;
mod local_model_pending;
mod local_vision_back;
mod logic_backs;
mod math_backs;
mod measurement_plot_back;
#[cfg(test)]
pub(crate) use measurement_plot_back::tests::plan as measurement_plan_fixture;
mod finite_microphone_back;
pub(crate) mod finite_microphone_host;
mod math_host;
mod microphone_clip_back;
pub(crate) mod microphone_host;
mod midi_input_back;
mod midi_output_back;
mod model_host;
mod model_text_back;
mod morse_backs;
mod native_speech_back;
mod navigation_backs;
mod pacing_backs;
mod pattern_comparison_back;
mod pcm_profile_conversion_back;
mod preparation;
mod prepared_host_calls;
#[cfg(all(test, unix))]
mod streaming_speech_tests;
pub(super) use preparation::{
    lower_fragment_with_continuity, state_storage_profile, validate_retained_inputs,
};
mod lifecycle;
mod retained_run;
#[cfg(test)]
pub(super) use retained_run::run_fragment;
pub(crate) use retained_run::DurableStateRun;
pub(super) use retained_run::{InstalledRunHost, RunLifecycle};
mod combine_latest_back;
mod current_sample_back;
mod current_sample_finite_back;
mod data_text_back;
mod data_text_host;
mod face_composition;
mod face_construction_host;
mod flow_coalesce_finite_back;
mod flow_collect_back;
mod flow_join_by_key_back;
mod flow_merge_text_back;
mod flow_singleton_back;
mod flow_traverse_back;
mod flow_zip_back;
mod fore_sign_storage;
mod json_snapshot_back;
pub(crate) mod local_collection_operations;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use json_snapshot_back::prepare_json_snapshot_for_allocation_test;
mod durable_state_host;
#[cfg(target_os = "linux")]
mod json_snapshot_host;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use json_snapshot_host::prepare_recording_test;
mod model_infer_back;
mod model_work_back;
mod model_work_host;
mod model_work_pending;
mod pulse_observation_back;
#[cfg(test)]
mod pulse_observation_sink;
mod pure_expression_back;
mod quantity_mapping;
mod recognition_text_back;
mod recognized_turn_commit_back;
mod record_delivery_back;
mod record_queue_back;
mod record_temporal_back;
mod record_transcript_back;
#[cfg(any(test, feature = "local-model-proof"))]
pub(crate) mod recorded_speech_back;
mod recurrence_back;
mod recurrence_codec;
mod recurrence_encoding;
mod remote_fragment_kernel;
mod speech_endpoint_back;
pub(crate) use remote_fragment_kernel::RemoteIngressDeliveryEvidence;
#[cfg(test)]
pub(crate) use speech_endpoint_back::run_pcm_endpoint;
mod render_demand_back;
mod rhythm_compare_back;
pub(super) mod rhythm_compare_host;
mod robotics_backs;
mod robotics_effect;
mod sequence_normalization_back;
mod simple_face_host;
mod speech_recognition_adapter_back;
mod speech_synthesis_back;
mod speech_synthesis_host;
mod spoken_mask_backs;
mod state_select_back;
mod structured_face_host;
mod structured_selector_back;
mod structured_values_back;
mod synth_back;
mod synth_render;
mod template_storage_back;
mod template_storage_host;
mod test_audio_source;
#[cfg(test)]
mod test_audio_tone;
#[cfg(test)]
mod test_data_terminal_recovery;
#[cfg(test)]
mod test_gate;
#[cfg(test)]
mod test_input_semantics;
#[cfg(test)]
mod test_json_codec;
#[cfg(any(test, feature = "local-model-proof"))]
pub(crate) mod test_local_model_io;
#[cfg(test)]
mod test_logic;
#[cfg(test)]
mod test_midi_source;
#[cfg(test)]
mod test_recurrence_sink;
#[cfg(test)]
mod test_scalar_flow;
#[cfg(any(test, feature = "local-model-proof"))]
pub(crate) mod test_speech_sink;
#[cfg(test)]
pub(super) mod test_structured_selector;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod test_text_source;
#[cfg(test)]
mod test_timing_sink;
mod text_apply_edit_back;
mod text_backs;
#[cfg(test)]
mod text_backs_tests;
mod text_state_back;
mod thermostat_combine_back;
mod tick_backs;
mod tick_face;
mod time_sample_back;
mod time_window_back;
mod timed_button_attempt_back;
mod timed_button_attempt_host;
mod timed_pattern_back;
mod timing_backs;
mod timing_configuration;
mod todo_checkpoint_back;
mod todo_checkpoint_read_back;
mod todo_combine_back;
mod toggle_back;
mod typed_record_back;
mod vector_search_back;
mod vector_search_host;
mod vision_describe_back;
mod vision_experience_back;
mod wav_artifact_back;
mod whisper_language;
mod whisper_speech_back;

use self::back::InstalledBack;
pub(crate) use self::catalog::supports;
#[cfg(test)]
use self::contract::parse_tick_configuration;
use self::contract::{decode_tick, TICK_ENCODED_LEN};
pub use self::remote_fragment_kernel::{
    InstalledRemoteFragment, RemoteHostWork, RemoteHostWorkRef, RemoteSignRetention,
    RemoteValueIdentity, RemoteValueTransfer,
};
#[cfg(test)]
use self::tick_backs::{TEST_OBSERVER_IMPLEMENTATION, TICK_FACTORY};
use super::{
    RunControl, RunControlDisposition, RunControlReceipt, StdKernelExecutionReport, StdRunReport,
    TimerAdapter,
};
#[cfg(test)]
use conduit_core::present_host_call_requirement;
use conduit_core::{
    bind_active_play, bind_sign, kind_id, wait_host_call_requirement, CancellationReason,
    Observation, ObservationKind, PlanFragment, TerminalDisposition,
};
use conduit_kernel::scheduler::{FixedScheduler, SchedulerStatus};
use conduit_kernel::{
    BoundedValueRef, HostCallDisposition, HostCallOutcome, HostedSignLog, HostedValueStore,
    SignSink, ValueStorage,
};
use conduit_plan_lowering::lowering::KernelExecutionIdentityMap;
use std::io::Write;
use std::time::Duration;

mod storage_profile;
pub(crate) use facade::*;
pub(crate) use storage_profile::MAX_NODES as MAXIMUM_INSTALLED_NODES;
use storage_profile::{
    HOST_BINDING_SLOTS, HOST_CALLS_PER_NODE, MAX_CORDS, MAX_NODES, MAX_QUEUE_SLOTS,
    PENDING_REQUESTS, PORTS, ROUTE_SLOTS, ROUTE_TARGETS,
};
const PROOF_PCM_CLIP_SOURCE_OPERATION: &str = "conduit.host/proof-recorded-pcm-clip@1";

pub(in crate::installed_std) type InstalledScheduler = FixedScheduler<
    InstalledBack,
    HostedValueStore,
    HostedSignLog,
    MAX_NODES,
    MAX_CORDS,
    PORTS,
    MAX_QUEUE_SLOTS,
    ROUTE_SLOTS,
    ROUTE_TARGETS,
    HOST_BINDING_SLOTS,
    PENDING_REQUESTS,
>;

pub(super) use contract::every_offer;
pub(super) use contract::tick_offer;

pub(super) fn run_fragment_retaining<W: Write, T: TimerAdapter>(
    host: InstalledRunHost<'_, '_, '_>,
    fragment: &PlanFragment,
    play_sequence: u64,
    next_sign_sequence: &mut u64,
    _output: &mut W,
    timer: &mut T,
    lifecycle: RunLifecycle<'_, '_, '_>,
) -> Result<crate::state_value::RetainedStdRun, String> {
    timer.observe_kernel_phase(crate::KernelTimingPhase::PreparationStarted);
    let RunLifecycle {
        control,
        retained,
        indicator,
        attach_live,
        mut speech_recognition,
        mut microphone,
        wav_artifact,
        speech_synthesis,
        mut vision,
        mut external_fore,
        spoken_mask,
        direct_spoken_mask,
        durable_state,
        hosted_frame,
        closed_numerical,
    } = lifecycle;
    let current_output_capacity = external_fore
        .as_ref()
        .and_then(|fore| fore.current_output_capacity);
    let flow_output_capacity = external_fore
        .as_ref()
        .and_then(|fore| fore.flow_output_capacity);
    if let Some(capacity) = current_output_capacity {
        crate::host_execution::validate_current_output_capacity(capacity)?;
    }
    let InstalledRunHost {
        #[cfg(target_os = "linux")]
        selected_json_snapshot,
        #[cfg(target_os = "linux")]
        selected_text_file,
        advertisement,
        native_source,
        playback,
        midi_input,
        midi_output,
        keyboard,
        local_model,
        mut vector_search,
        mut model_work,
        mut calendar,
        body_conversation_context,
    } = host;
    #[cfg(not(target_os = "linux"))]
    if fragment.placements.iter().any(|placement| {
        [
            conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION,
            conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION,
        ]
        .contains(&placement.implementation_id.as_str())
    }) {
        return Err("selected JSON file snapshots require a Linux Host".into());
    }
    let lowered = preparation::lower_fragment_with_continuity(fragment, retained.is_some())?;
    let active_nodes = lowered.nodes.len();
    fragment_profile::validate(
        fragment,
        &lowered,
        native_source.as_ref().map(|(_, source)| &**source),
        hosted_frame,
    )?;
    let whisper_languages =
        whisper_language::WhisperLanguages::prepare(fragment, &lowered.identity)?;
    let planned_inputs = lowered
        .fore_ports
        .iter()
        .filter(|port| port.direction == conduit_core::PortDirection::Input)
        .collect::<Vec<_>>();
    let supplied_inputs = external_fore
        .as_ref()
        .map_or(&[][..], |binding| binding.inputs);
    let live_fore = external_fore.as_ref().and_then(|run| run.live);
    let mut fore_inputs = if let Some(queue) = live_fore {
        external_fore_feeder::PreparedForeInputs::prepare_live(&planned_inputs, &[queue])?
    } else if let Some(config) = external_fore.as_ref().and_then(|run| run.stream) {
        external_fore_feeder::PreparedForeInputs::prepare_stream(
            &planned_inputs,
            supplied_inputs,
            config,
        )?
    } else {
        external_fore_feeder::PreparedForeInputs::prepare(
            &planned_inputs,
            supplied_inputs,
            external_fore.as_ref().is_some_and(|run| run.sequential),
        )?
    };

    let mut value_items = 0_u16;
    let mut value_bytes = 0_u32;
    let mut request_capacity = 0_usize;
    let mut maximum_value_bytes = TICK_ENCODED_LEN;
    let mut sign_items = 32_u16;
    for placement in &fragment.placements {
        let budget = if let Some(source) = native_source
            .as_ref()
            .map(|(_, source)| &**source)
            .filter(|source| source.matches(placement))
        {
            source.budget(fragment, placement)?
        } else if let Some(frame) = hosted_frame.filter(|frame| frame.matches(placement)) {
            frame.budget()
        } else if let Some(budget) =
            closed_numerical.and_then(|scope| scope.budget(&placement.placement_id))
        {
            budget
        } else {
            preparation::back_budget(placement)?
        };
        value_items = value_items
            .checked_add(budget.value_items)
            .ok_or_else(|| "installed value item budget overflow".to_string())?;
        value_bytes = value_bytes
            .checked_add(budget.value_bytes)
            .ok_or_else(|| "installed value byte budget overflow".to_string())?;
        request_capacity = request_capacity
            .checked_add(budget.host_requests)
            .ok_or_else(|| "installed request budget overflow".to_string())?;
        sign_items = sign_items
            .checked_add(budget.sign_items)
            .ok_or_else(|| "installed sign item budget overflow".to_string())?;
        maximum_value_bytes = maximum_value_bytes.max(budget.maximum_value_bytes);
    }
    for fore in lowered
        .fore_ports
        .iter()
        .filter(|fore| fore.direction == conduit_core::PortDirection::Input)
    {
        value_items = value_items
            .checked_add(fore.item_capacity)
            .ok_or_else(|| "external Fore input value item budget overflow".to_string())?;
        value_bytes = value_bytes
            .checked_add(fore.byte_capacity)
            .ok_or_else(|| "external Fore input value byte budget overflow".to_string())?;
        maximum_value_bytes = maximum_value_bytes.max(fore.byte_capacity);
    }
    #[cfg(test)]
    if fragment
        .placements
        .iter()
        .any(|placement| placement.implementation_id.as_str() == TEST_OBSERVER_IMPLEMENTATION)
    {
        request_capacity = request_capacity
            .checked_mul(2)
            .ok_or_else(|| "fixture request budget overflow".to_string())?;
    }

    let mut values =
        HostedValueStore::new(value_items.max(1), maximum_value_bytes, value_bytes.max(1))
            .map_err(|error| format!("installed value store: {error:?}"))?;
    let active_play = bind_active_play(
        &fragment.plan_id,
        &advertisement.host_id,
        &advertisement.boot_id,
        play_sequence,
    );
    let mut spoken_mask_session = spoken_mask
        .as_ref()
        .map(|preparation| preparation.prepare_session(active_play.clone()))
        .transpose()?;
    let mut direct_spoken_mask_session = direct_spoken_mask
        .map(|preparation| preparation.prepare_session(active_play.clone()))
        .transpose()?;
    if spoken_mask_session.is_some() && direct_spoken_mask_session.is_some() {
        return Err("one Play cannot prepare two spoken Mask semantic sessions".into());
    }
    let mut native_call = match native_source {
        Some((registry, source)) => {
            source.prepare(registry, advertisement, fragment, &lowered, &active_play)?
        }
        None => None,
    };
    let drivers = preparation::prepare_operations_with_native(
        fragment,
        &lowered,
        &mut values,
        &active_play,
        retained,
        durable_state.as_ref().map(|state| state.body),
        preparation::NativePreparation {
            native_source: native_call
                .as_ref()
                .map(|source| (source.node, source.input_bytes())),
            hosted_frame,
            closed_numerical,
        },
    )?;
    let mut durable_state_hosts = (0..MAX_NODES).map(|_| None).collect::<Vec<_>>();
    for state in &lowered.states {
        let placement = fragment
            .placements
            .get(usize::from(state.node.0))
            .ok_or_else(|| "durable State node has no exact placement".to_string())?;
        if placement.implementation_id.as_str()
            != conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION
        {
            continue;
        }
        let durable = durable_state.as_ref().ok_or_else(|| {
            "Body-durable State has no admitted residence execution binding".to_string()
        })?;
        let binding = crate::state_value::DurableStateBinding {
            body: durable.body.as_str().into(),
            state: state.contract.state_id.clone(),
            value_kind: state.contract.value_kind.clone(),
            maximum_value_bytes: state.contract.maximum_value_bytes,
        };
        durable_state_hosts[usize::from(state.node.0)] = Some(
            crate::state_value::InstalledDurableStateHost::open(durable.root, binding)
                .map_err(|error| format!("open durable State residence: {error:?}"))?,
        );
    }
    let driver_capacity_before = drivers
        .iter()
        .map(InstalledBack::allocation_capacity)
        .sum::<usize>();
    let value_allocation_before = values.allocation_capacities();

    let mut kernel_tables = kernel_preparation::KernelTables::prepare(&[&lowered])?;
    kernel_tables.bind_fusions(fragment, &lowered)?;
    let external_input_items = fore_inputs.input_items();
    let remote_sign_items = external_fore_feeder::remote_sign_items_with_output_capacity(
        &lowered.fore_ports,
        external_input_items,
        current_output_capacity,
        flow_output_capacity,
    )?;
    sign_items = sign_items
        .checked_add(remote_sign_items)
        .ok_or_else(|| "external Fore Sign capacity overflow".to_string())?;
    let mut sign = fore_sign_storage::prepare_installed(sign_items, &lowered, control)?;
    if let Some(body) = &control.debug_body {
        use conduit_kernel::debug_observation::{
            DebugExecutionIdentity, DebugNodeBinding, DebugObservationBuffer,
            DebugObservationRecord,
        };
        use sha2::{Digest, Sha256};

        const RECORDS: usize = 128;
        let execution = DebugExecutionIdentity {
            body: Sha256::digest(body.as_str()).into(),
            plan: Sha256::digest(fragment.plan_id.as_str()).into(),
            play: Sha256::digest(active_play.active_play_id.as_str()).into(),
        };
        let history = DebugObservationBuffer::<RECORDS>::new(
            execution,
            RECORDS as u16,
            (RECORDS * size_of::<DebugObservationRecord>()) as u32,
            0,
        )
        .map_err(|error| format!("prepare debugger history: {error:?}"))?;
        sign.attach_debug_history::<MAX_NODES, PORTS, RECORDS>(
            [DebugNodeBinding { plot: 0, host: 0 }; MAX_NODES],
            history,
        )
        .map_err(|error| format!("attach debugger history: {error:?}"))?;
    }
    let mut external_listener = external_websocket_host::prepare(fragment)?;
    let mut http_host = http_host::InstalledHttpHost::prepare(fragment)?;
    let mut calendar_host = calendar_provider_host::CalendarProviderHost::prepare(fragment)?;
    let mut alife_host = alife_host::AlifeHost::prepare(fragment)?;
    let alife_capacity_before = alife_host.allocation_capacity();
    if let Some(listener) = &external_listener {
        writeln!(
            _output,
            "external-websocket-ready address={}",
            listener
                .local_addr()
                .map_err(|error| format!("read external WebSocket address: {error:?}"))?
        )
        .map_err(|error| error.to_string())?;
        _output.flush().map_err(|error| error.to_string())?;
    }
    if let Some(address) = http_host.listener_address()? {
        writeln!(_output, "http-server-ready address={address}")
            .map_err(|error| error.to_string())?;
        _output.flush().map_err(|error| error.to_string())?;
    }
    let mut scheduler = kernel_tables.install(drivers, values, sign)?;
    let bounded_current = current_output_capacity.is_some();
    let mut prepared_fore_outputs = if bounded_current {
        fore_outputs::PreparedForeOutputs::prepare_bounded_current(
            &lowered.fore_ports,
            current_output_capacity.expect("selected finite Current history"),
        )
    } else if let Some(capacity) = flow_output_capacity {
        fore_outputs::PreparedForeOutputs::prepare_bounded_flow(&lowered.fore_ports, capacity)
    } else {
        fore_outputs::PreparedForeOutputs::prepare(&lowered.fore_ports)
    };
    let bounded_output = bounded_current || flow_output_capacity.is_some();
    let report_capacity = if bounded_output {
        prepared_fore_outputs.report_capacity()
    } else {
        lowered
            .fore_ports
            .iter()
            .filter(|port| port.direction == conduit_core::PortDirection::Output)
            .count()
            .saturating_mul(usize::from(external_input_items))
    };
    let mut external_fore_deliveries = Vec::with_capacity(report_capacity);
    let mut committed_fore =
        committed_fore::PreparedCommittedFore::prepare(fragment, &lowered, &active_play)?;
    fore_inputs.start(&mut scheduler)?;
    if lowered
        .fore_ports
        .iter()
        .any(|port| port.direction == conduit_core::PortDirection::Output)
        && external_fore.is_none()
    {
        return Err("sealed external Fore output has no acknowledging adapter".into());
    }

    let face_capacity = fragment
        .placements
        .iter()
        .filter(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::STRUCTURED_FACE_STD_IMPLEMENTATION
        })
        .count();
    let mut execution_identity = KernelExecutionIdentityMap::new(
        &lowered.identity,
        &active_play,
        request_capacity,
        face_capacity,
        face_capacity.saturating_add(2),
    )
    .map_err(|error| format!("prepare std execution identity: {error:?}"))?;
    let mut host_calls =
        prepared_host_calls::PreparedHostCalls::prepare(&lowered.host_calls, request_capacity)?;
    let wait_contract_id = wait_host_call_requirement().contract_id;
    let deadline_contract_id =
        conduit_core::HostCallContractId::from(conduit_core::MONOTONIC_TIMER_HOST_CALL_CONTRACT);
    let midi_input_contract_id =
        conduit_core::HostCallContractId::from(conduit_std_offers::MUSIC_INPUT_MIDI_OPERATION);
    let keyboard_contract_id = conduit_core::HostCallContractId::from(
        conduit_std_offers::NEXT_KEY_EVENT_HOST_CALL_CONTRACT,
    );
    let button_contract_id = conduit_core::HostCallContractId::from(
        conduit_std_offers::button::NEXT_TRANSITION_HOST_CALL,
    );
    let mut deadlines = deadline_host::InstalledDeadlineHost::<PENDING_REQUESTS>::new();
    let graphics_face_target_kind = kind_id("face/graphics-scene");
    let structured_face_target_kind = kind_id(conduit_semantic_catalog::STRUCTURED_FACE_TARGET);
    let upper_contract_id =
        conduit_core::HostCallContractId::from(conduit_std_offers::TEXT_UPPER_HOST_CALL_CONTRACT);
    let upper_target_kind = kind_id(conduit_std_offers::TEXT_UPPER_HOST_CALL_TARGET);
    let join_contract_id =
        conduit_core::HostCallContractId::from(conduit_std_offers::TEXT_JOIN_HOST_CALL_CONTRACT);
    let join_target_kind = kind_id(conduit_std_offers::TEXT_JOIN_HOST_CALL_TARGET);
    let morse_contract_id =
        conduit_core::HostCallContractId::from(conduit_std_offers::TEXT_MORSE_HOST_CALL_CONTRACT);
    let morse_target_kind = kind_id(conduit_std_offers::TEXT_MORSE_HOST_CALL_TARGET);
    let gate_bool_contract_id = conduit_core::HostCallContractId::from(
        conduit_std_offers::FLOW_GATE_BOOL_HOST_CALL_CONTRACT,
    );
    let gate_bool_target_kind = kind_id(conduit_std_offers::FLOW_GATE_BOOL_HOST_CALL_TARGET);
    let keymap_contract_id =
        conduit_core::HostCallContractId::from(conduit_std_offers::KEYMAP_HOST_CALL);
    let keymap_target_kind = kind_id(conduit_std_offers::KEYMAP_HOST_TARGET);
    let chords_contract_id =
        conduit_core::HostCallContractId::from(conduit_std_offers::CHORDS_HOST_CALL);
    let chords_target_kind = kind_id(conduit_std_offers::CHORDS_HOST_TARGET);
    let mut math_host = math_host::MathHost::prepare(fragment)?;
    let face_construction = face_construction_host::FaceConstructionHost::prepare();
    let mut text_output_buffer = Vec::with_capacity(
        (contract::MAX_TEXT_BYTES as usize).max(conduit_text::MAXIMUM_MORSE_PATTERN_BYTES),
    );
    let mut input_keymaps = input_semantic_backs::prepare_keymaps::<MAX_NODES>(
        fragment.placements.iter().map(|placement| {
            (
                lowered
                    .identity
                    .node_for_placement(&placement.placement_id)
                    .map(|node| usize::from(node.0)),
                placement,
            )
        }),
    )?;
    let mut text_state_hosts = fragment
        .placements
        .iter()
        .map(text_state_back::TextStateHost::from_placement)
        .collect::<Result<Vec<_>, String>>()?;
    let mut external_output =
        Vec::with_capacity(conduit_net::MAXIMUM_EXTERNAL_WEBSOCKET_MESSAGE_BYTES as usize + 1);
    let mut http_output =
        Vec::with_capacity(conduit_web::HTTP_MAXIMUM_ENCODED_RESPONSE_BYTES as usize);
    let mut json_host = json_backs::JsonHost::prepare(fragment);
    let mut sequence_normalization_host =
        sequence_normalization_back::SequenceNormalizationHost::prepare();
    let mut timed_pattern_host = timed_pattern_back::TimedPatternHost::prepare();
    let mut timed_button_attempt_hosts = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::TIMED_BUTTON_ATTEMPT_STD_IMPLEMENTATION
            {
                timed_button_attempt_back::host_maximum(placement).map(|maximum| {
                    Some(timed_button_attempt_host::TimedButtonAttemptHost::prepare(
                        maximum,
                    ))
                })
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut structured_selector_hosts = structured_selector_back::prepare_hosts(fragment)?;
    let expression_documents = pure_expression_back::documents(fragment)?;
    let mut pure_expression_hosts =
        pure_expression_back::prepare_hosts(&expression_documents, fragment)?;
    let mut qualified_custody = pure_expression_back::qualified_cord::Custody::prepare(
        fragment,
        value_items.max(1),
        &pure_expression_hosts,
    )?;
    let mut image_text_hosts = image_text_back::prepare_hosts(fragment);
    let mut image_text_record_hosts = image_text_record_back::prepare_hosts(fragment);
    let mut vision_request_sequence = 0_u64;
    let mut vision_run_id = String::with_capacity(active_play.active_play_id.as_str().len() + 64);
    let vision_clock_basis = format!("{}/monotonic", fragment.boot_id.as_str());
    let mut vision_tracker = if fragment.placements.iter().any(|placement| {
        placement.implementation_id.as_str()
            == conduit_std_offers::LOCAL_VISION_TRACK_IMPLEMENTATION
    }) {
        Some(crate::vision_tracker::LocalVisionTracker::prepare(
            format!(
                "{}/{}",
                fragment.host_id.as_str(),
                fragment.boot_id.as_str()
            ),
            format!("{}/vision-track", active_play.active_play_id.as_str()),
        )?)
    } else {
        None
    };
    let mut address_detect_hosts = address_detect_back::prepare_hosts(fragment);
    #[cfg(any(test, feature = "local-model-proof"))]
    let mut recorded_speech_hosts = recorded_speech_back::prepare_hosts(fragment)?;
    let mut speech_synthesis_hosts =
        speech_synthesis_host::prepare_hosts(fragment, speech_synthesis)?;
    let mut house_prompt_hosts = house_prompt_back::prepare_hosts(fragment);
    let mut body_chat_prompt_hosts = body_chat_prompt_back::prepare_hosts(fragment);
    let mut recognized_turn_commit_hosts = recognized_turn_commit_back::prepare_hosts(fragment);
    let mut speech_window_hosts = speech_endpoint_back::SpeechWindowHosts::prepare(fragment)?;
    let mut speech_result_stream_hosts =
        speech_recognition_adapter_back::prepare_result_hosts(fragment);
    let mut generated_speech_commit_hosts = generated_speech_commit_back::prepare_hosts(fragment)?;
    let mut body_conversation_context_host =
        body_conversation_context_back::BodyConversationContextHost::new(body_conversation_context);
    let mut navigation_hosts = navigation_backs::prepare_hosts(fragment);
    let mut typed_record_hosts = typed_record_back::prepare_hosts(fragment);
    let mut record_delivery_hosts = record_delivery_back::prepare_hosts(fragment)?;
    let mut structured_face_host =
        structured_face_host::StructuredFaceHost::prepare(fragment, &lowered.identity)?;
    let mut rhythm_compare_hosts = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::RHYTHM_COMPARE_STD_IMPLEMENTATION
            {
                rhythm_compare_host::RhythmCompareHost::from_placement(placement).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut pattern_comparison_hosts = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::COMPARE_PATTERN_STD_IMPLEMENTATION
            {
                pattern_comparison_back::PatternComparisonHost::from_placement(placement).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut template_storage_hosts = fragment
        .placements
        .iter()
        .map(|placement| {
            (placement.implementation_id.as_str()
                == conduit_std_offers::TEMPLATE_STORAGE_STD_IMPLEMENTATION)
                .then(template_storage_host::TemplateStorageHost::prepare)
        })
        .collect::<Vec<_>>();
    #[cfg(target_os = "linux")]
    let mut json_snapshot = json_snapshot_host::JsonSnapshotHost::prepare(
        fragment,
        &lowered.identity,
        selected_json_snapshot,
    )?;
    let mut data_text_hosts = data_text_host::DataTextGenerationHosts::prepare(
        fragment,
        &lowered.identity,
        &active_play,
        #[cfg(target_os = "linux")]
        selected_text_file,
    )?;
    let mut model_work_output =
        Vec::with_capacity(conduit_ai::MODEL_WORK_MAXIMUM_OUTPUT_BYTES as usize);
    let mut installed_model_work =
        model_work_pending::InstalledModelWorkHost::new(model_work.take());
    let mut installed_local_model = local_model_pending::InstalledLocalModelHost::prepare(
        local_model,
        &fragment.placements,
        active_play.active_play_id.as_str(),
    )?;
    let mut local_model_output = Vec::with_capacity(conduit_ai::MAXIMUM_LLM_OUTPUT_BYTES as usize);
    let mut vector_search_output =
        Vec::with_capacity(conduit_ai::MAXIMUM_VECTOR_SEARCH_OUTPUT_BYTES as usize);
    let mut synth_output = Vec::with_capacity(synth_back::PCM_BLOCK_BYTES as usize);
    let mut pcm_conversion_output =
        Vec::with_capacity(conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES as usize);
    let mut pcm_conversion_hosts = pcm_profile_conversion_back::prepare_hosts(fragment);
    let mut synth_states = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_synth::REFERENCE_SYNTH_IMPLEMENTATION_ID
            {
                synth_back::InstalledSynthState::from_placement(placement).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    if synth_states.iter().any(Option::is_some) {
        let clock_origin_micros = timer.monotonic_now_micros().ok_or_else(|| {
            "installed music/synth requires the admitted host/Boot monotonic-microsecond basis"
                .to_string()
        })?;
        for state in synth_states.iter_mut().flatten() {
            state.set_clock_origin(clock_origin_micros);
        }
    }
    let mut playback_sessions = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
            {
                audio_play_back::prepare_session(placement, playback).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut wav_artifact_sessions = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::AUDIO_WAV_ARTIFACT_IMPLEMENTATION
            {
                wav_artifact_back::prepare_session(
                    &fragment.plan_id,
                    &active_play.active_play_id,
                    placement,
                    wav_artifact,
                )
                .map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut spoken_artifact_hosts =
        spoken_mask_backs::prepare_artifact_hosts(fragment, &active_play, wav_artifact)?;
    let mut midi_input_sessions = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::MUSIC_INPUT_MIDI_IMPLEMENTATION
            {
                midi_input_back::prepare_session(placement, midi_input).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut midi_input_requests = vec![None; active_nodes];
    let mut playback_requests: Vec<Option<conduit_kernel::scheduler::HostCallRequest>> =
        vec![None; playback_sessions.len()];
    let mut keyboard_host = keyboard_input_host::KeyboardInputHost::new(
        keyboard,
        lowered
            .host_calls
            .iter()
            .map(|operation| &operation.contract_id),
    );
    if keyboard_input_binding::has_input_source(&lowered.host_calls) {
        keyboard_host.install_request_admission(
            keyboard_input_binding::KeyboardRequestAdmission::prepare(
                advertisement,
                fragment,
                &lowered.identity,
                &lowered.host_calls,
                &active_play,
            )?,
        )?;
    }
    let mut indicator_host = indicator_host::IndicatorHost::prepare(
        indicator,
        advertisement,
        fragment,
        &lowered.identity,
        &active_play,
    )?;
    let mut midi_output_sessions = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::MUSIC_PLAY_MIDI_IMPLEMENTATION
            {
                midi_output_back::prepare_session(placement, midi_output).map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut midi_output_adapters = fragment
        .placements
        .iter()
        .map(|placement| {
            if placement.implementation_id.as_str()
                == conduit_std_offers::MUSIC_PLAY_MIDI_IMPLEMENTATION
            {
                midi_output_back::prepare_adapter().map(Some)
            } else {
                Ok(None)
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    #[cfg(test)]
    let mut observed_ticks = Vec::with_capacity(request_capacity / 2);
    #[cfg(test)]
    let observer_contract_id =
        present_host_call_requirement(kind_id("conduit-test/tick-observation"), TICK_ENCODED_LEN)
            .contract_id;
    #[cfg(test)]
    let observer_target_kind = kind_id("conduit-test/tick-observation");
    timer.observe_kernel_phase(crate::KernelTimingPhase::PlayStarted);
    #[cfg(test)]
    let play_start_probe = crate::allocation_probe::begin();
    if let Some(queue) = live_fore {
        queue.mark_fragment_play_started(play_sequence);
    }
    let mut accepted_stop = None;
    let terminal_disposition = loop {
        let live_observed = fore_inputs.activity_generation();
        if let Some(source) = native_call.as_mut() {
            native_source_dispatch::poll(
                source,
                control.stop_requested(),
                &mut scheduler,
                &mut host_calls,
            )?;
        }
        for planned in lowered
            .fore_ports
            .iter()
            .filter(|port| port.direction == conduit_core::PortDirection::Output)
        {
            // A cancelled kernel no longer offers egress. Native cleanup may
            // span several polling turns while its actual IO owner quiesces.
            if accepted_stop.is_some() {
                break;
            }
            while let Some((offer, committed)) = committed_fore.offer(&mut scheduler, planned)? {
                if bounded_output && external_fore_deliveries.len() == report_capacity {
                    return Err("durable Fore output exceeded its admitted finite history".into());
                }
                let borrowed = committed.bytes();
                let (delivery, adapter_delivery) =
                    if bounded_current && planned.temporal == conduit_core::PortTemporal::Current {
                        let (report, adapter) = prepared_fore_outputs
                            .take_current(planned, offer.sequence, borrowed)
                            .map_err(str::to_owned)?;
                        (report, Some(adapter))
                    } else if flow_output_capacity.is_some() {
                        let (report, adapter) = prepared_fore_outputs
                            .take_bounded_stream(planned, offer.sequence, borrowed)
                            .map_err(str::to_owned)?;
                        (report, Some(adapter))
                    } else if planned.temporal == conduit_core::PortTemporal::Value {
                        let (report, adapter) =
                            prepared_fore_outputs.take(planned, offer.sequence, borrowed)?;
                        (report, Some(adapter))
                    } else {
                        let delivery =
                            prepared_fore_outputs.stream(planned, offer.sequence, borrowed)?;
                        (delivery, None)
                    };
                let adapter = &mut external_fore
                    .as_mut()
                    .expect("output adapter checked above")
                    .output;
                if let Some(adapter_delivery) = adapter_delivery {
                    adapter.deliver_committed(committed, adapter_delivery)?;
                } else {
                    adapter.deliver_committed(committed, delivery.clone())?;
                }
                scheduler
                    .remote_egress_accept(planned.endpoint, planned.cord, offer.sequence)
                    .map_err(|error| format!("accept external Fore output: {error:?}"))?;
                scheduler
                    .remote_egress_delivered(planned.endpoint, planned.cord, offer.sequence)
                    .map_err(|error| format!("acknowledge external Fore output: {error:?}"))?;
                external_fore_deliveries.push(delivery);
            }
        }
        if accepted_stop.is_none() {
            if let Some(request_id) = control.requested_stop() {
                installed_model_work.cancel_all();
                installed_local_model.cancel_all();
                if let Some(source) = native_call.as_mut() {
                    source.cancel();
                }
                scheduler
                    .cancel()
                    .map_err(|error| format!("cancel installed kernel: {error:?}"))?;
                deadlines.clear();
                accepted_stop = Some(request_id);
            }
        }
        if accepted_stop.is_none() {
            fore_inputs.feed_next(scheduler.as_mut())?;
        }
        while let Some(cancellation) = scheduler.next_host_cancellation() {
            let cancelled_operation = host_calls
                .get(cancellation.node, cancellation.call)
                .ok_or_else(|| "cancelled host request has no lowered identity".to_string())?;
            if native_call
                .as_ref()
                .is_some_and(|source| source.node == cancellation.node)
            {
                native_call
                    .as_mut()
                    .expect("matched native source")
                    .cancel();
            } else if cancelled_operation.contract_id.as_str() == audio_play_back::HOST_CALL {
                let node = usize::from(cancellation.node.0);
                let session = playback_sessions
                    .get_mut(node)
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "cancelled audio/play has no admitted session".to_string())?;
                playback_requests[node] = None;
                session
                    .stop()
                    .map_err(|error| format!("stop cancelled audio/play: {error:?}"))?;
            } else if cancelled_operation.contract_id.as_str() == wav_artifact_back::HOST_CALL {
                // The incomplete artifact is never finalized on cancellation.
            } else if matches!(
                cancelled_operation.contract_id.as_str(),
                http::CLIENT_OPERATION
                    | http::SERVER_ACCEPT_OPERATION
                    | http::SERVER_RESPOND_OPERATION
            ) {
                http_host.cancel();
            } else if matches!(
                cancelled_operation.contract_id.as_str(),
                conduit_std_offers::MUSIC_PLAY_MIDI_NOTE_OPERATION
                    | conduit_std_offers::MUSIC_PLAY_MIDI_CONTROL_OPERATION
            ) {
                let session = midi_output_sessions
                    .get_mut(usize::from(cancellation.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "cancelled MIDI output has no admitted session".to_string())?;
                session
                    .stop()
                    .map_err(|error| format!("stop cancelled MIDI output: {error:?}"))?;
            } else if cancelled_operation.contract_id == midi_input_contract_id {
                let node = usize::from(cancellation.node.0);
                let session = midi_input_sessions
                    .get_mut(node)
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "cancelled MIDI input has no admitted session".to_string())?;
                session.cancel();
                midi_input_requests[node] = None;
            } else if cancelled_operation.contract_id == keyboard_contract_id
                || cancelled_operation.contract_id == button_contract_id
            {
                keyboard_host.cancel();
            } else if cancelled_operation.contract_id.as_str()
                == conduit_std_offers::BODY_CONVERSATION_CONTEXT_OPERATION
            {
                body_conversation_context_host.cancel();
            } else if matches!(
                cancelled_operation.contract_id.as_str(),
                conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION
                    | conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION
                    | conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION
            ) {
                generated_speech_commit_hosts
                    .get_mut(usize::from(cancellation.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "cancelled generated-speech commit has no admitted host".to_string()
                    })?
                    .cancel();
            } else if cancelled_operation.contract_id.as_str()
                == conduit_ai::VECTOR_SEARCH_OPERATION
            {
                if let Some(adapter) = &mut vector_search {
                    adapter.cancel();
                }
            } else if speech_synthesis_host::is_operation(cancelled_operation.contract_id.as_str())
            {
                speech_synthesis_host::cancel(&mut speech_synthesis_hosts, cancellation);
            } else if cancelled_operation.contract_id.as_str() == conduit_ai::LOCAL_MODEL_OPERATION
            {
                installed_local_model.cancel(cancellation);
            } else if matches!(
                cancelled_operation.contract_id.as_str(),
                conduit_ai::MODEL_WORK_OPERATION | crate::hosted_model_infer::MODEL_INFER_OPERATION
            ) {
                installed_model_work.cancel(cancellation);
            } else {
                deadlines.cancel(cancellation, &mut scheduler)?;
            }
        }
        speech_synthesis_host::poll_hosts(&mut speech_synthesis_hosts, &mut scheduler, control)?;
        installed_local_model.poll(
            &mut scheduler,
            &fragment.placements,
            &mut local_model_output,
            || control.stop_requested(),
        )?;
        installed_model_work.poll(&mut scheduler, &mut model_work_output, || {
            control.stop_requested()
        })?;
        if accepted_stop.is_some()
            && native_call
                .as_ref()
                .is_some_and(|source| source.is_pending())
        {
            std::thread::park_timeout(Duration::from_millis(1));
            continue;
        }
        for (request, session) in playback_requests.iter_mut().zip(&mut playback_sessions) {
            let Some(call) = *request else { continue };
            let session = session
                .as_mut()
                .ok_or("pending audio/play has no admitted session")?;
            let input = scheduler
                .host_value(call.input.value)
                .map_err(|error| format!("read pending audio/play input: {error:?}"))?;
            if let Some(outcome) = audio_play_back::poll(session, input) {
                scheduler
                    .complete_host_call(call.node, call.request, outcome)
                    .map_err(|error| format!("complete pending audio/play: {error:?}"))?;
                *request = None;
            }
        }
        while !control.stop_requested() {
            let Some(request) = scheduler.next_host_request() else {
                break;
            };
            if let Some(source) = native_call
                .as_mut()
                .filter(|source| source.node == request.node)
            {
                let maximum_output_bytes = host_calls
                    .get(request.node, request.call)
                    .ok_or("native Source request has no lowered contract identity")?
                    .binding
                    .maximum_output_bytes;
                native_source_dispatch::complete(
                    source,
                    request,
                    &mut scheduler,
                    &mut host_calls,
                    maximum_output_bytes,
                )?;
                continue;
            }
            let operation = host_calls
                .get(request.node, request.call)
                .ok_or("measurement request has no lowered contract identity")?;
            if measurement_plot_back::complete(operation, request, &mut scheduler)? {
                host_calls.record(request)?;
                continue;
            }
            let input = scheduler
                .host_value(request.input.value)
                .map_err(|error| format!("read std host input: {error:?}"))?;
            let lowered_operation = host_calls
                .get(request.node, request.call)
                .ok_or_else(|| "host request has no lowered contract identity".to_string())?;
            let contract = &lowered_operation.contract_id;
            if matches!(
                contract.as_str(),
                conduit_std_offers::STATE_VALUE_DURABLE_RECOVER_HOST_CALL
                    | conduit_std_offers::STATE_VALUE_DURABLE_COMMIT_HOST_CALL
            ) {
                let host = durable_state_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "durable State request has no exact admitted residence".to_string()
                    })?;
                let outcome =
                    durable_state_host::outcome(&mut scheduler, lowered_operation, request, host)?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete durable State operation: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::MICROPHONE_CLIP_OPERATION {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or("microphone request has no exact placement")?;
                let capture = microphone_host::execute(
                    input,
                    placement.implementation_id.as_str(),
                    microphone.as_deref_mut(),
                    || control.requested_stop().is_some(),
                )?;
                let (disposition, output, failure) = match capture {
                    Ok(clip) => {
                        let value = scheduler.store_host_value(&clip).map_err(|error| {
                            format!("store captured microphone clip: {error:?}")
                        })?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound captured microphone clip: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output), None)
                    }
                    Err(error) => {
                        let outcome = microphone_host::failure_outcome(error);
                        (outcome.disposition, None, outcome.failure)
                    }
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete microphone clip capture: {error:?}"))?;
                continue;
            } else if [
                conduit_std_offers::TYPED_RECORD_FRAME_HOST_CALL,
                conduit_std_offers::TYPED_RECORD_DEFRAME_HOST_CALL,
                conduit_std_offers::TEXT_TO_TYPED_RECORD_HOST_CALL,
                conduit_std_offers::TYPED_RECORD_TO_TEXT_HOST_CALL,
            ]
            .contains(&contract.as_str())
            {
                let completion = typed_record_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "typed-record codec request has no admitted host".to_string())?
                    .execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store framed typed record: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound framed typed record: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output), None)
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: refusal,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete typed-record codec: {error:?}"))?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::RECORD_DELIVERY_STATUS_HOST_CALL {
                let completion = record_delivery_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "record delivery request has no admitted status codec".to_string()
                    })?
                    .execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store delivery status: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound delivery status: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output), None)
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: record_delivery_back::refusal_detail(refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete delivery status: {error:?}"))?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::IMAGE_TEXT_RECORD_OPERATION {
                let encoded = image_text_record_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "image-text record request has no admitted host".to_string())?
                    .execute(input);
                let (disposition, output, failure) = match encoded {
                    Ok(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store typed image-text record: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound typed image-text record: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output), None)
                    }
                    Err(_) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: 1,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete image-text record operation: {error:?}"))?;
                continue;
            }
            if matches!(
                contract.as_str(),
                conduit_std_offers::LOCAL_VISION_MOTION_OPERATION
                    | conduit_std_offers::LOCAL_VISION_OBJECTS_OPERATION
                    | conduit_std_offers::LOCAL_VISION_OCR_OPERATION
                    | conduit_std_offers::LOCAL_VISION_DESCRIBE_OPERATION
                    | conduit_std_offers::LOCAL_VISION_EXPERIENCE_OPERATION
                    | conduit_std_offers::LOCAL_VISION_TRACK_OPERATION
            ) {
                vision_request_sequence = vision_request_sequence
                    .checked_add(1)
                    .ok_or_else(|| "local Vision request sequence exhausted".to_string())?;
                vision_run_id.clear();
                std::fmt::Write::write_fmt(
                    &mut vision_run_id,
                    format_args!(
                        "{}/node-{}/request-{vision_request_sequence}",
                        active_play.active_play_id.as_str(),
                        request.node.0
                    ),
                )
                .map_err(|_| "local Vision run identity exceeded admitted storage".to_string())?;
                let observed_at_micros = timer.monotonic_now_micros().ok_or_else(|| {
                    "local Vision observation requires admitted monotonic time".to_string()
                })?;
                let encoded = if contract.as_str()
                    == conduit_std_offers::LOCAL_VISION_TRACK_OPERATION
                {
                    vision_tracker
                        .as_mut()
                        .ok_or("local Vision tracker was not prepared")?
                        .process(
                            input,
                            observed_at_micros,
                            &vision_clock_basis,
                            &vision_run_id,
                        )
                        .map(Some)
                        .map_err(|_| crate::hosted_vision::HostedVisionRefusal::InvalidOutput)
                } else {
                    let vision = vision
                        .as_deref_mut()
                        .ok_or_else(|| "local Vision request has no admitted Base".to_string())?;
                    if contract.as_str() == conduit_std_offers::LOCAL_VISION_MOTION_OPERATION {
                        vision
                            .execute_motion(
                                input,
                                &vision_run_id,
                                observed_at_micros,
                                &vision_clock_basis,
                            )
                            .map(Some)
                    } else if contract.as_str() == conduit_std_offers::LOCAL_VISION_OCR_OPERATION {
                        vision
                            .execute_ocr(
                                input,
                                &vision_run_id,
                                observed_at_micros,
                                &vision_clock_basis,
                            )
                            .map(Some)
                    } else if contract.as_str()
                        == conduit_std_offers::LOCAL_VISION_DESCRIBE_OPERATION
                    {
                        vision.execute_describe(
                            input,
                            &vision_run_id,
                            observed_at_micros,
                            &vision_clock_basis,
                        )
                    } else if contract.as_str()
                        == conduit_std_offers::LOCAL_VISION_EXPERIENCE_OPERATION
                    {
                        vision.execute_experience(input)
                    } else {
                        vision
                            .execute_objects(
                                input,
                                &vision_run_id,
                                observed_at_micros,
                                &vision_clock_basis,
                            )
                            .map(Some)
                    }
                };
                let (disposition, output, failure) = match encoded {
                    Ok(Some(encoded)) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store local Vision result: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound local Vision result: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output), None)
                    }
                    Ok(None) => (HostCallDisposition::Completed, None, None),
                    Err(_) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: 1,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete local Vision operation: {error:?}"))?;
                continue;
            }
            if matches!(
                contract.as_str(),
                conduit_std_offers::IMAGE_TEXT_IMAGE_OPERATION
                    | conduit_std_offers::IMAGE_TEXT_CAPTION_OPERATION
            ) {
                let completion = image_text_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "image-text request has no admitted host".to_string())?
                    .execute(contract.as_str(), input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let output = encoded
                            .map(|encoded| scheduler.store_host_value(encoded))
                            .transpose()
                            .map_err(|error| format!("store image-text output: {error:?}"))?
                            .map(|value| {
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                            })
                            .transpose()
                            .map_err(|error| format!("bound image-text output: {error:?}"))?;
                        (HostCallDisposition::Completed, output, None)
                    }
                    Err(_) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: 1,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete image-text operation: {error:?}"))?;
                continue;
            }
            if json_backs::matches(contract.as_str()) {
                let completion =
                    json_host.execute(usize::from(request.node.0), contract.as_str(), input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store bounded JSON output: {error:?}"))?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound JSON output: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: refusal,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete bounded JSON operation: {error:?}"))?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::TEMPLATE_STORAGE_HOST_CALL {
                let completion = template_storage_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "template request has no admitted storage host".to_string())?
                    .execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store bounded template result: {error:?}"))?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound template result: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: template_storage_back::refusal_detail(refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete bounded template storage: {error:?}"))?;
                continue;
            }
            #[cfg(target_os = "linux")]
            if json_snapshot
                .as_ref()
                .is_some_and(|host| host.contains_node(request.node))
            {
                host_calls.record(request)?;
                let completion = json_snapshot
                    .as_mut()
                    .expect("selected exact JSON node")
                    .execute(request, input);
                json_snapshot_host::complete(
                    &mut scheduler,
                    lowered_operation,
                    request,
                    completion,
                )?;
                continue;
            }
            if let Some(operation) = data_text_host::operation_for_contract(contract) {
                let completion = data_text_hosts.execute(request.node, operation, input);
                host_calls.record(request)?;
                data_text_host::complete(&mut scheduler, lowered_operation, request, completion)?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::TIMED_BUTTON_ATTEMPT_OBSERVE_HOST_CALL {
                let now_micros = timer.monotonic_now_micros().ok_or_else(|| {
                    "admitted pressed-button monotonic-microsecond Base is unavailable".to_string()
                })?;
                let completion = timed_button_attempt_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "pressed-button request has no admitted observation host".to_string()
                    })?
                    .observe(input, now_micros);
                let (disposition, output, failure) = match completion {
                    Ok(timed_button_attempt_host::Observation::Released) => {
                        (HostCallDisposition::Completed, None, None)
                    }
                    Ok(timed_button_attempt_host::Observation::Pressed) => {
                        let value = scheduler.store_host_value(&[0]).map_err(|error| {
                            format!("store bounded pressed-button marker: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(BoundedValueRef::new(value, 1).map_err(|error| {
                                format!("bound pressed-button marker: {error:?}")
                            })?),
                            None,
                        )
                    }
                    Ok(timed_button_attempt_host::Observation::Complete(encoded)) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded pressed-button attempt: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound pressed-button attempt: {error:?}")
                                })?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: timed_button_attempt_back::refusal_detail(refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| {
                        format!("complete bounded pressed-button observation: {error:?}")
                    })?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::STRUCTURED_SELECTOR_HOST_CALL {
                let completion = structured_selector_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "structured selector request has no admitted host".to_string())?
                    .execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(Some(encoded)) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded structured selector output: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound structured selector output: {error:?}")
                                })?,
                            ),
                            None,
                        )
                    }
                    Ok(None) => (HostCallDisposition::Completed, None, None),
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: structured_selector_back::refusal_detail(&refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| {
                        format!("complete bounded structured selector operation: {error:?}")
                    })?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::PURE_EXPRESSION_HOST_CALL {
                let node = usize::from(request.node.0);
                let incoming = qualified_custody.incoming(node, input);
                let completion = pure_expression_hosts
                    .get_mut(node)
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "pure expression request has no admitted host".to_string())?
                    .execute_with_custody(input, node, request.input.value, &mut qualified_custody);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded pure expression output: {error:?}")
                        })?;
                        if let Some(incoming) = incoming {
                            qualified_custody.record(node, value, incoming)?;
                        }
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound pure expression output: {error:?}")
                                })?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: pure_expression_back::refusal_detail(&refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| {
                        format!("complete bounded pure expression operation: {error:?}")
                    })?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::PURE_FILTER_HOST_CALL {
                let completion = pure_expression_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "pure filter request has no admitted host".to_string())?
                    .execute_filter(input);
                let (disposition, output, failure) = match completion {
                    Ok(Some(encoded)) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded pure filter output: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound pure filter output: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Ok(None) => (HostCallDisposition::Completed, None, None),
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: pure_expression_back::refusal_detail(&refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| {
                        format!("complete bounded pure filter operation: {error:?}")
                    })?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::TEXT_STATE_HOST_CALL {
                let completion = text_state_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "text state request has no admitted host".to_string())?
                    .execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(Some(encoded)) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded text state output: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound text state output: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Ok(None) => (HostCallDisposition::Completed, None, None),
                    Err(refusal) => (HostCallDisposition::Failed, None, Some(refusal)),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete bounded text state: {error:?}"))?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::ORDERED_EVENT_INTERVALS_HOST_CALL {
                let completion = timed_pattern_host.execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded timed-pattern output: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound timed-pattern output: {error:?}")
                                })?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: timed_pattern_back::refusal_detail(&refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| {
                        format!("complete bounded timed-pattern operation: {error:?}")
                    })?;
                continue;
            }
            if contract.as_str() == conduit_std_offers::NORMALIZE_SEQUENCE_HOST_CALL {
                let completion = sequence_normalization_host.execute(input);
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded normalized sequence: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound normalized sequence: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: sequence_normalization_back::refusal_detail(&refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| {
                        format!("complete bounded normalization operation: {error:?}")
                    })?;
                continue;
            }
            if let Some(calendar_operation) =
                crate::hosted_calendar::CalendarHostedOperation::from_contract(contract.as_str())
            {
                let completion = calendar_host.execute(
                    usize::from(request.node.0),
                    calendar_operation,
                    input,
                    calendar.as_deref_mut(),
                );
                let (disposition, output, failure) = match completion {
                    Ok(encoded) => {
                        let value = scheduler.store_host_value(&encoded).map_err(|error| {
                            format!("store calendar provider output: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound calendar provider output: {error:?}")
                                })?,
                            ),
                            None,
                        )
                    }
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: calendar_provider_host::refusal_detail(refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete calendar provider host-call: {error:?}"))?;
                continue;
            }
            if matches!(
                contract.as_str(),
                conduit_std_offers::RHYTHM_PERFORMANCE_HOST_CALL
                    | conduit_std_offers::RHYTHM_REFERENCE_HOST_CALL
                    | conduit_std_offers::RHYTHM_DRAIN_HOST_CALL
            ) {
                let completion = rhythm_compare_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "rhythm request has no admitted comparison host".to_string())?
                    .execute(contract.as_str(), input);
                let (disposition, output, failure) = match completion {
                    Ok(Some(encoded)) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store bounded rhythm feedback: {error:?}"))?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound structured rhythm feedback: {error:?}")
                                })?,
                            ),
                            None,
                        )
                    }
                    Ok(None) => (HostCallDisposition::Completed, None, None),
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: refusal as u16,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete bounded rhythm comparison: {error:?}"))?;
                continue;
            }
            if matches!(
                contract.as_str(),
                conduit_std_offers::COMPARE_PATTERN_CANDIDATE_OPERATION
                    | conduit_std_offers::COMPARE_PATTERN_TEMPLATE_OPERATION
            ) {
                let completion = pattern_comparison_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "pattern request has no admitted comparison host".to_string())?
                    .execute(contract.as_str(), input);
                let (disposition, output, failure) = match completion {
                    Ok(Some(encoded)) => {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded pattern comparison: {error:?}")
                        })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound pattern comparison: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Ok(None) => (HostCallDisposition::Completed, None, None),
                    Err(refusal) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: pattern_comparison_back::refusal_detail(&refusal),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete bounded pattern comparison: {error:?}"))?;
                continue;
            }
            if matches!(
                contract.as_str(),
                http::CLIENT_OPERATION
                    | http::SERVER_ACCEPT_OPERATION
                    | http::SERVER_RESPOND_OPERATION
            ) {
                let completion = http_host.execute(contract.as_str(), input, &mut http_output);
                let (disposition, output, failure) = match completion {
                    Ok(()) => {
                        let output = if http_output.is_empty() {
                            None
                        } else {
                            let value = scheduler
                                .store_host_value(&http_output)
                                .map_err(|error| format!("store hosted HTTP output: {error:?}"))?;
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound hosted HTTP output: {error:?}"))?,
                            )
                        };
                        (HostCallDisposition::Completed, output, None)
                    }
                    Err(error) => (
                        HostCallDisposition::Failed,
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: error.detail(),
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete hosted HTTP operation: {error:?}"))?;
                continue;
            }
            if contract == &midi_input_contract_id {
                if !input.is_empty() {
                    return Err("MIDI input request carries unexpected bytes".into());
                }
                let node = usize::from(request.node.0);
                if midi_input_requests[node].replace(request).is_some() {
                    return Err("MIDI input node has two pending host requests".into());
                }
                host_calls.record(request)?;
                continue;
            } else if contract == &keyboard_contract_id {
                keyboard_host.accept(
                    request,
                    input,
                    keyboard_input_host::InputRequestKind::Keyboard,
                )?;
                host_calls.record(request)?;
                continue;
            } else if contract == &button_contract_id {
                keyboard_host.accept(
                    request,
                    input,
                    keyboard_input_host::InputRequestKind::SpaceButton,
                )?;
                host_calls.record(request)?;
                continue;
            } else if contract.as_str() == synth_back::SYNTH_HOST_CALL {
                let state = synth_states
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "synth request has no exact admitted state".to_string())?;
                let has_output = synth_back::execute(state, input, &mut synth_output)?;
                let output = if has_output {
                    let value = scheduler
                        .store_host_value(&synth_output)
                        .map_err(|error| format!("store reference synth PCM: {error:?}"))?;
                    Some(
                        BoundedValueRef::new(value, synth_back::PCM_BLOCK_BYTES)
                            .map_err(|error| format!("bound reference synth PCM: {error:?}"))?,
                    )
                } else {
                    None
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete reference synth render: {error:?}"))?;
                continue;
            } else if contract.as_str() == audio_play_back::HOST_CALL {
                let session = playback_sessions
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "audio/play request has no exact admitted session".to_string()
                    })?;
                let outcome = audio_play_back::poll(session, input);
                host_calls.record(request)?;
                if let Some(outcome) = outcome {
                    scheduler
                        .complete_host_call(request.node, request.request, outcome)
                        .map_err(|error| format!("complete audio/play host-call: {error:?}"))?;
                } else if playback_requests[usize::from(request.node.0)]
                    .replace(request)
                    .is_some()
                {
                    return Err("audio/play node has two pending Host Calls".into());
                }
                continue;
            } else if contract.as_str() == wav_artifact_back::HOST_CALL {
                let session = wav_artifact_sessions
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "WAV artifact request has no exact admitted session".to_string()
                    })?;
                let outcome = wav_artifact_back::execute(session, input);
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete WAV artifact host-call: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::FACE_REQUEST_OPERATION
                    | conduit_std_offers::REGISTER_VALIDATION_REQUEST_OPERATION
                    | conduit_std_offers::BUILD_VALIDATION_ENVELOPE_OPERATION
                    | conduit_std_offers::ASSESS_GENERATED_ENVELOPE_OPERATION
                    | conduit_std_offers::REGISTER_GENERATED_CANDIDATE_OPERATION
                    | conduit_std_offers::RETAIN_GENERATED_ASSESSMENT_OPERATION
                    | conduit_std_offers::GENERATED_SPEECH_OPERATION
                    | conduit_std_offers::REGISTER_MANIFESTATION_OPERATION
                    | conduit_std_offers::ARTIFACT_SHOW_OPERATION
                    | conduit_std_offers::DIRECT_FACE_WORDING_OPERATION
                    | conduit_std_offers::REGISTER_DIRECT_FACE_OPERATION
                    | conduit_std_offers::DIRECT_ARTIFACT_SHOW_OPERATION
            ) {
                let result = if matches!(
                    contract.as_str(),
                    conduit_std_offers::DIRECT_FACE_WORDING_OPERATION
                        | conduit_std_offers::REGISTER_DIRECT_FACE_OPERATION
                        | conduit_std_offers::DIRECT_ARTIFACT_SHOW_OPERATION
                ) {
                    let session = direct_spoken_mask_session.as_mut().ok_or_else(|| {
                        "direct spoken Mask Host Call has no exact prepared session".to_string()
                    })?;
                    match contract.as_str() {
                        conduit_std_offers::DIRECT_FACE_WORDING_OPERATION => {
                            session.next_wording(input)
                        }
                        conduit_std_offers::REGISTER_DIRECT_FACE_OPERATION => {
                            session.register_face(input).map(|()| None)
                        }
                        conduit_std_offers::DIRECT_ARTIFACT_SHOW_OPERATION => {
                            session.acknowledge_artifact_and_build_show(input).map(Some)
                        }
                        _ => unreachable!(),
                    }
                } else {
                    let session = spoken_mask_session.as_mut().ok_or_else(|| {
                        "spoken Mask semantic Host Call has no exact prepared session".to_string()
                    })?;
                    match contract.as_str() {
                        conduit_std_offers::FACE_REQUEST_OPERATION => {
                            session.adapt_face(input).map(Some)
                        }
                        conduit_std_offers::REGISTER_VALIDATION_REQUEST_OPERATION => {
                            session.register_validation_request(input).map(|()| None)
                        }
                        conduit_std_offers::BUILD_VALIDATION_ENVELOPE_OPERATION => {
                            session.finish_validation_envelope(input).map(Some)
                        }
                        conduit_std_offers::ASSESS_GENERATED_ENVELOPE_OPERATION => {
                            session.assess_generated_envelope(input).map(Some)
                        }
                        conduit_std_offers::REGISTER_GENERATED_CANDIDATE_OPERATION => {
                            session.register_generated_candidate(input).map(|()| None)
                        }
                        conduit_std_offers::RETAIN_GENERATED_ASSESSMENT_OPERATION => {
                            session.retain_generated_assessment(input).map(Some)
                        }
                        conduit_std_offers::GENERATED_SPEECH_OPERATION => session
                            .validate_and_extract_speech_bounded(
                                input,
                                lowered_operation.binding.maximum_output_bytes,
                            )
                            .map(Some),
                        conduit_std_offers::REGISTER_MANIFESTATION_OPERATION => session
                            .register_generated_manifestation(input)
                            .map(|()| None),
                        conduit_std_offers::ARTIFACT_SHOW_OPERATION => {
                            session.acknowledge_artifact_and_build_show(input).map(Some)
                        }
                        _ => unreachable!(),
                    }
                };
                let (output_value, failure) = match result {
                    Ok(Some(bytes)) => {
                        let value = scheduler.store_host_value(&bytes).map_err(|error| {
                            format!("store spoken Mask semantic output: {error:?}")
                        })?;
                        (
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound spoken Mask output: {error:?}"))?,
                            ),
                            None,
                        )
                    }
                    Ok(None) => (None, None),
                    Err(_) => (
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::InvalidInput,
                            detail: 4115,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: if failure.is_some() {
                                HostCallDisposition::Failed
                            } else {
                                HostCallDisposition::Completed
                            },
                            output: output_value,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete spoken Mask semantic call: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::SPOKEN_ARTIFACT_OPERATION {
                let host = spoken_artifact_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "spoken artifact call has no exact host".to_string())?;
                let sign = bind_sign(
                    &advertisement.host_id,
                    &advertisement.boot_id,
                    Some(&active_play.active_play_id),
                    *next_sign_sequence,
                );
                *next_sign_sequence = next_sign_sequence
                    .checked_add(1)
                    .ok_or_else(|| "spoken artifact sign sequence exhausted".to_string())?;
                let result = spoken_mask_backs::execute_artifact(host, input, sign.sign_id.clone());
                let (output_value, failure) = match result {
                    Ok(Some(bytes)) => {
                        execution_identity
                            .bind_sign(&sign, None, None, None)
                            .map_err(|error| format!("bind spoken artifact Sign: {error:?}"))?;
                        let value = scheduler
                            .store_host_value(&bytes)
                            .map_err(|error| format!("store spoken artifact receipt: {error:?}"))?;
                        (
                            Some(BoundedValueRef::new(value, 4_096).map_err(|error| {
                                format!("bound spoken artifact receipt: {error:?}")
                            })?),
                            None,
                        )
                    }
                    Ok(None) => (None, None),
                    Err(_) => (
                        None,
                        Some(conduit_kernel::Failure {
                            code: conduit_kernel::FailureCode::HostCallFailed,
                            detail: 4115,
                        }),
                    ),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: if failure.is_some() {
                                HostCallDisposition::Failed
                            } else {
                                HostCallDisposition::Completed
                            },
                            output: output_value,
                            failure,
                        },
                    )
                    .map_err(|error| format!("complete spoken artifact call: {error:?}"))?;
                continue;
            } else if contract.as_str() == pcm_profile_conversion_back::HOST_CALL {
                let host = pcm_conversion_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "PCM conversion request has no exact admitted state".to_string()
                    })?;
                let conversion = host.convert(input, &mut pcm_conversion_output);
                let outcome = match conversion {
                    Ok(()) => {
                        let value = scheduler
                            .store_host_value(&pcm_conversion_output)
                            .map_err(|error| format!("store converted PCM: {error:?}"))?;
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: Some(
                                BoundedValueRef::new(
                                    value,
                                    conduit_std_offers::AUDIO_CONVERT_PCM_MAXIMUM_OUTPUT_BYTES,
                                )
                                .map_err(|error| format!("bound converted PCM: {error:?}"))?,
                            ),
                            failure: None,
                        }
                    }
                    Err(failure) => HostCallOutcome {
                        disposition: HostCallDisposition::Failed,
                        output: None,
                        failure: Some(failure),
                    },
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete PCM conversion: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::MUSIC_PLAY_MIDI_NOTE_OPERATION
                    | conduit_std_offers::MUSIC_PLAY_MIDI_CONTROL_OPERATION
            ) {
                let node = usize::from(request.node.0);
                let session = midi_output_sessions
                    .get_mut(node)
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "MIDI request has no exact admitted session".to_string())?;
                let adapter = midi_output_adapters
                    .get_mut(node)
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "MIDI request has no exact admitted adapter".to_string())?;
                let outcome = midi_output_back::execute(adapter, session, contract.as_str(), input);
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete MIDI output operation: {error:?}"))?;
                continue;
            } else if contract.as_str() == test_audio_source::YIELD_OPERATION
                && lowered_operation.target_kind.is_none()
            {
                if input != [0] {
                    return Err("proof PCM source yield marker is malformed".to_string());
                }
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: None,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete proof PCM source yield: {error:?}"))?;
                continue;
            } else if contract.as_str() == PROOF_PCM_CLIP_SOURCE_OPERATION {
                if !input.is_empty() && input != [0] {
                    return Err("proof PCM clip request is malformed".to_string());
                }
                let clip = speech_recognition
                    .as_deref()
                    .and_then(
                        crate::hosted_speech_recognition::WhisperSpeechAdapter::proof_pcm_clip,
                    )
                    .ok_or_else(|| "proof PCM clip source is unavailable".to_string())?;
                conduit_audio::decode_pcm_clip(clip)
                    .map_err(|error| format!("proof PCM clip is invalid: {error:?}"))?;
                let value = scheduler
                    .store_host_value(clip)
                    .map_err(|error| format!("store proof PCM clip: {error:?}"))?;
                let output =
                    BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound proof PCM clip: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: Some(output),
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete proof PCM clip source: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::WHISPER_SPEECH_OPERATION
                || contract.as_str() == conduit_std_offers::WHISPER_CLIP_SPEECH_OPERATION
            {
                let recognition = whisper_language::execute(
                    speech_recognition.as_deref_mut(),
                    whisper_languages.get(request.node)?,
                    contract.as_str(),
                    input,
                    || control.requested_stop().is_some(),
                );
                let outcome = match recognition {
                    Ok(encoded) => {
                        let value = scheduler
                            .store_host_value(&encoded)
                            .map_err(|error| format!("store Whisper recognition: {error:?}"))?;
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| format!("bound Whisper recognition: {error:?}"))?,
                            ),
                            failure: None,
                        }
                    }
                    Err(failure) => whisper_speech_back::failure_outcome(failure),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete Whisper recognition: {error:?}"))?;
                continue;
            } else if contract.as_str() == "conduit.host/proof-recorded-speech-recognize@1" {
                #[cfg(any(test, feature = "local-model-proof"))]
                {
                    let encoded = recorded_speech_hosts
                        .get_mut(usize::from(request.node.0))
                        .and_then(Option::as_mut)
                        .ok_or_else(|| {
                            "recorded-speech request has no admitted proof Host".to_string()
                        })?
                        .execute(input)?;
                    let value = scheduler
                        .store_host_value(encoded)
                        .map_err(|error| format!("store recorded recognition: {error:?}"))?;
                    let output =
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound recorded recognition: {error:?}"))?;
                    host_calls.record(request)?;
                    scheduler
                        .complete_host_call(
                            request.node,
                            request.request,
                            HostCallOutcome {
                                disposition: HostCallDisposition::Completed,
                                output: Some(output),
                                failure: None,
                            },
                        )
                        .map_err(|error| format!("complete recorded recognition: {error:?}"))?;
                    continue;
                }
                #[cfg(not(any(test, feature = "local-model-proof")))]
                return Err("proof-only recorded-speech contract is unavailable".into());
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::SPEECH_WINDOW_PUSH_OPERATION
                    | conduit_std_offers::SPEECH_WINDOW_CLOSE_OPERATION
                    | conduit_std_offers::SPEECH_ENDPOINT_OPERATION
            ) {
                let completion = speech_window_hosts.execute(
                    contract.as_str(),
                    usize::from(request.node.0),
                    input,
                )?;
                let output = completion
                    .map(|encoded| scheduler.store_host_value(encoded))
                    .transpose()
                    .map_err(|error| format!("store speech-window output: {error:?}"))?
                    .map(|value| {
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                    })
                    .transpose()
                    .map_err(|error| format!("bound speech-window output: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete speech-window operation: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::SPEECH_RESULT_TO_EVENT_OPERATION {
                let encoded = speech_result_stream_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "speech-result adapter request has no admitted host".to_string()
                    })?
                    .execute(input)?;
                let value = scheduler
                    .store_host_value(&encoded)
                    .map_err(|error| format!("store recognition event: {error:?}"))?;
                let output =
                    BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                        .map_err(|error| format!("bound recognition event: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: Some(output),
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete speech-result adapter: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::RECOGNIZED_TURN_COMMIT_OPERATION {
                let completion = recognized_turn_commit_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "recognized-turn commit request has no admitted host".to_string()
                    })?
                    .execute(input)?;
                let output = completion
                    .map(|encoded| scheduler.store_host_value(encoded))
                    .transpose()
                    .map_err(|error| format!("store committed recognition turn: {error:?}"))?
                    .map(|value| {
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                    })
                    .transpose()
                    .map_err(|error| format!("bound committed recognition turn: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete recognized-turn commit: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION
                    | conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION
                    | conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION
            ) {
                let completion = generated_speech_commit_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| {
                        "generated-speech commit request has no admitted host".to_string()
                    })?
                    .execute(contract.as_str(), input)?;
                let output = completion
                    .map(|encoded| scheduler.store_host_value(encoded))
                    .transpose()
                    .map_err(|error| format!("store committed speech segment: {error:?}"))?
                    .map(|value| {
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                    })
                    .transpose()
                    .map_err(|error| format!("bound committed speech segment: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete generated-speech commit: {error:?}"))?;
                continue;
            } else if speech_synthesis_host::is_operation(contract.as_str()) {
                let host = speech_synthesis_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or("speech request has no admitted provider")?;
                host.complete(
                    &mut scheduler,
                    request,
                    lowered_operation.binding.maximum_output_bytes,
                    control,
                )?;
                host_calls.record(request)?;
                continue;
            } else if contract.as_str() == conduit_std_offers::RECOGNITION_TO_TEXT_OPERATION {
                let (disposition, output) = match conduit_tongues::project_recognized_text(input) {
                    Ok(text) => {
                        let value = scheduler
                            .store_host_value(&text)
                            .map_err(|error| format!("store bounded recognized text: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
                        )
                        .map_err(|error| format!("bound recognized text: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output))
                    }
                    Err(_) => (HostCallDisposition::Denied, None),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete recognition-to-text: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::COMMITTED_TURN_TO_TEXT_OPERATION {
                let (disposition, output) =
                    match conduit_tongues::project_encoded_committed_turn_text(input) {
                        Ok(text) => {
                            let value = scheduler.store_host_value(&text).map_err(|error| {
                                format!("store bounded committed turn text: {error:?}")
                            })?;
                            let output = BoundedValueRef::new(
                                value,
                                conduit_tongues::MAXIMUM_RECOGNIZED_TEXT_BYTES as u32,
                            )
                            .map_err(|error| format!("bound committed turn text: {error:?}"))?;
                            (HostCallDisposition::Completed, Some(output))
                        }
                        Err(_) => (HostCallDisposition::Denied, None),
                    };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete committed-turn-to-text: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::MODEL_RESULT_TO_TEXT_OPERATION
                    | conduit_std_offers::GENERATED_CHUNK_TO_TEXT_OPERATION
            ) {
                let projected =
                    if contract.as_str() == conduit_std_offers::GENERATED_CHUNK_TO_TEXT_OPERATION {
                        conduit_ai::project_encoded_generated_chunk_text(input)
                    } else {
                        conduit_ai::project_generated_text(input)
                    };
                let (disposition, output) = match projected {
                    Ok(text) => {
                        let value = scheduler
                            .store_host_value(&text)
                            .map_err(|error| format!("store bounded model text: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound projected model text: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output))
                    }
                    Err(_) => (HostCallDisposition::Denied, None),
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete model-text projection: {error:?}"))?;
                continue;
            } else if navigation_backs::is_host_call(contract.as_str()) {
                let completion = navigation_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "navigation request has no admitted host".to_string())?
                    .execute(contract.as_str(), input)?;
                let output = completion
                    .map(|encoded| {
                        let value = scheduler.store_host_value(encoded).map_err(|error| {
                            format!("store bounded navigation result: {error:?}")
                        })?;
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound navigation result: {error:?}"))
                    })
                    .transpose()?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete navigation operation: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::ADDRESS_DETECT_RECOGNIZED_OPERATION
                    | conduit_std_offers::ADDRESS_DETECT_ADDRESSES_OPERATION
            ) {
                let completion = address_detect_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "address-detect request has no admitted host".to_string())?
                    .execute(contract.as_str(), input)?;
                let output = match completion {
                    address_detect_back::HostCompletion::Stored => None,
                    address_detect_back::HostCompletion::Output(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store address detection: {error:?}"))?;
                        Some(
                            BoundedValueRef::new(
                                value,
                                conduit_text::MAX_ADDRESS_DETECTION_VALUE_BYTES as u32,
                            )
                            .map_err(|error| format!("bound address detection: {error:?}"))?,
                        )
                    }
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete address detection: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::BODY_CONVERSATION_CONTEXT_OPERATION
            ) {
                host_calls.record(request)?;
                body_conversation_context_host.accept(request, input)?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::BODY_CHAT_MESSAGE_OPERATION
                    | conduit_std_offers::BODY_CHAT_RESPONSE_OPERATION
                    | conduit_std_offers::BODY_CHAT_CONTEXT_OPERATION
            ) {
                let completion = body_chat_prompt_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "Body Chat prompt request has no admitted host".to_string())?
                    .execute(contract.as_str(), input)?;
                let output = completion
                    .map(|encoded| scheduler.store_host_value(encoded))
                    .transpose()
                    .map_err(|error| format!("store Body Chat prompt output: {error:?}"))?
                    .map(|value| {
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                    })
                    .transpose()
                    .map_err(|error| format!("bound Body Chat prompt output: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete Body Chat prompt operation: {error:?}"))?;
                continue;
            } else if matches!(
                contract.as_str(),
                conduit_std_offers::HOUSE_PROMPT_DETECTION_OPERATION
                    | conduit_std_offers::HOUSE_PROMPT_CONTEXT_OPERATION
            ) {
                let completion = house_prompt_hosts
                    .get_mut(usize::from(request.node.0))
                    .and_then(Option::as_mut)
                    .ok_or_else(|| "House prompt request has no admitted host".to_string())?
                    .execute(contract.as_str(), input)?;
                let (disposition, output) = match completion {
                    house_prompt_back::HostCompletion::Stored => {
                        (HostCallDisposition::Completed, None)
                    }
                    house_prompt_back::HostCompletion::Output(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store bounded House prompt: {error:?}"))?;
                        let output = BoundedValueRef::new(
                            value,
                            lowered_operation.binding.maximum_output_bytes,
                        )
                        .map_err(|error| format!("bound House prompt: {error:?}"))?;
                        (HostCallDisposition::Completed, Some(output))
                    }
                    house_prompt_back::HostCompletion::NotAddressed => {
                        (HostCallDisposition::Denied, None)
                    }
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete House prompt operation: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_ai::LOCAL_MODEL_OPERATION {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or_else(|| "model request has no exact placement".to_string())?;
                let completion = installed_local_model.execute(
                    request,
                    lowered_operation.binding.maximum_output_bytes,
                    placement,
                    input,
                    &mut local_model_output,
                )?;
                host_calls.record(request)?;
                let Some(completion) = completion else {
                    continue;
                };
                let output = if completion.has_output() {
                    let value = scheduler
                        .store_host_value(&local_model_output)
                        .map_err(|error| format!("store model output: {error:?}"))?;
                    Some(
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound model output: {error:?}"))?,
                    )
                } else {
                    None
                };
                scheduler
                    .complete_host_call(request.node, request.request, completion.outcome(output))
                    .map_err(|error| format!("complete model operation: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_ai::MODEL_WORK_OPERATION
                || contract.as_str() == crate::hosted_model_infer::MODEL_INFER_OPERATION
            {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or_else(|| "model-work request has no exact placement".to_string())?;
                let completion = installed_model_work.execute(
                    request,
                    lowered_operation.binding.maximum_output_bytes,
                    placement,
                    input,
                    &mut model_work_output,
                )?;
                host_calls.record(request)?;
                let Some(completion) = completion else {
                    continue;
                };
                let output = if completion.has_output() {
                    let value = scheduler
                        .store_host_value(&model_work_output)
                        .map_err(|error| format!("store model-work output: {error:?}"))?;
                    Some(
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound model-work output: {error:?}"))?,
                    )
                } else {
                    None
                };
                scheduler
                    .complete_host_call(request.node, request.request, completion.outcome(output))
                    .map_err(|error| format!("complete model-work operation: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_ai::VECTOR_SEARCH_OPERATION {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or_else(|| "vector-search request has no exact placement".to_string())?;
                let completion = vector_search_host::execute(
                    placement,
                    input,
                    match &mut vector_search {
                        Some(adapter) => Some(&mut **adapter),
                        None => None,
                    },
                    &mut vector_search_output,
                )?;
                let output = if completion.has_output() {
                    let value = scheduler
                        .store_host_value(&vector_search_output)
                        .map_err(|error| format!("store vector-search output: {error:?}"))?;
                    Some(
                        BoundedValueRef::new(value, lowered_operation.binding.maximum_output_bytes)
                            .map_err(|error| format!("bound vector-search output: {error:?}"))?,
                    )
                } else {
                    None
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, completion.outcome(output))
                    .map_err(|error| format!("complete vector-search operation: {error:?}"))?;
                continue;
            } else if contract
                .as_str()
                .starts_with("conduit.host/external-websocket-listener-")
            {
                let completion = external_websocket_host::execute(
                    contract.as_str(),
                    input,
                    &mut external_listener,
                    &mut external_output,
                )?;
                let (disposition, output) = match completion {
                    external_websocket_host::ExternalHostCompletion::Output => {
                        let value =
                            scheduler
                                .store_host_value(&external_output)
                                .map_err(|error| {
                                    format!("store external WebSocket output: {error:?}")
                                })?;
                        (
                            HostCallDisposition::Completed,
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound external WebSocket output: {error:?}")
                                })?,
                            ),
                        )
                    }
                    external_websocket_host::ExternalHostCompletion::NoOutput => {
                        (HostCallDisposition::Completed, None)
                    }
                    external_websocket_host::ExternalHostCompletion::ReturnedInput => {
                        (HostCallDisposition::Completed, Some(request.input))
                    }
                    external_websocket_host::ExternalHostCompletion::Disconnected => {
                        let output = if external_output.is_empty() {
                            None
                        } else {
                            let value =
                                scheduler
                                    .store_host_value(&external_output)
                                    .map_err(|error| {
                                        format!("store external WebSocket disconnect: {error:?}")
                                    })?;
                            Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound external WebSocket disconnect: {error:?}")
                                })?,
                            )
                        };
                        (HostCallDisposition::Cancelled, output)
                    }
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition,
                            output,
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete external WebSocket host-call: {error:?}"))?;
                continue;
            } else if let Some(completion) = alife_host.execute(
                contract,
                lowered_operation.target_kind.as_ref(),
                request.node,
                input,
                fragment,
                _output,
            ) {
                let outcome = match completion {
                    alife_host::AlifeCompletion::Completed => HostCallOutcome {
                        disposition: HostCallDisposition::Completed,
                        output: None,
                        failure: None,
                    },
                    alife_host::AlifeCompletion::Output(encoded) => {
                        let value = scheduler
                            .store_host_value(encoded)
                            .map_err(|error| format!("store Lenia field: {error:?}"))?;
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: Some(
                                BoundedValueRef::new(
                                    value,
                                    conduit_alife::LENIA_MAXIMUM_FIELD_BYTES,
                                )
                                .map_err(|error| format!("bound Lenia field: {error:?}"))?,
                            ),
                            failure: None,
                        }
                    }
                    alife_host::AlifeCompletion::Failed(failure) => HostCallOutcome {
                        disposition: HostCallDisposition::Failed,
                        output: None,
                        failure: Some(failure),
                    },
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete alife host-call: {error:?}"))?;
                continue;
            } else if contract == &wait_contract_id {
                let duration = decode_tick(input).map_err(|error| error.to_string())?;
                let now_ms = timer
                    .monotonic_now_ms()
                    .ok_or_else(|| "admitted monotonic wait Base is unavailable".to_string())?;
                deadlines.arm(request, duration, now_ms)?;
                host_calls.record(request)?;
                continue;
            } else if contract == &deadline_contract_id {
                let duration = conduit_core::decode_monotonic_duration(input)
                    .map_err(|error| format!("decode admitted deadline: {error:?}"))?;
                let now_ms = timer
                    .monotonic_now_ms()
                    .ok_or_else(|| "admitted monotonic deadline Base is unavailable".to_string())?;
                deadlines.arm(request, duration, now_ms)?;
                host_calls.record(request)?;
                continue;
            } else if contract == &upper_contract_id
                && lowered_operation.target_kind.as_ref() == Some(&upper_target_kind)
            {
                text_backs::uppercase_utf8(input, &mut text_output_buffer)?;
                let value = scheduler
                    .store_host_value(&text_output_buffer)
                    .map_err(|error| format!("store uppercase text output: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        text_backs::completed_with_output(value),
                    )
                    .map_err(|error| format!("complete text/upper host-call: {error:?}"))?;
                continue;
            } else if contract == &join_contract_id
                && lowered_operation.target_kind.as_ref() == Some(&join_target_kind)
            {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or_else(|| "text/join request has no exact placement".to_string())?;
                let prefix = text_backs::join_prefix(placement)?;
                text_backs::prefix_utf8(prefix, input, &mut text_output_buffer)?;
                let value = scheduler
                    .store_host_value(&text_output_buffer)
                    .map_err(|error| format!("store joined text output: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        text_backs::completed_with_output(value),
                    )
                    .map_err(|error| format!("complete text/join host-call: {error:?}"))?;
                continue;
            } else if contract == &morse_contract_id
                && lowered_operation.target_kind.as_ref() == Some(&morse_target_kind)
            {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or_else(|| "text/morse request has no exact placement".to_string())?;
                morse_backs::encode(placement, input, &mut text_output_buffer)?;
                let value = scheduler
                    .store_host_value(&text_output_buffer)
                    .map_err(|error| format!("store Morse pattern output: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        morse_backs::completed_with_output(value),
                    )
                    .map_err(|error| format!("complete text/morse host-call: {error:?}"))?;
                continue;
            } else if lowered_operation
                .target_kind
                .as_ref()
                .is_some_and(|target| morse_backs::is_composition_operation(contract, target))
            {
                let placement = fragment
                    .placements
                    .get(usize::from(request.node.0))
                    .ok_or_else(|| {
                        "Morse composition request has no exact placement".to_string()
                    })?;
                morse_backs::compose(placement, input, &mut text_output_buffer)?;
                let value = scheduler
                    .store_host_value(&text_output_buffer)
                    .map_err(|error| format!("store Morse composition output: {error:?}"))?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        morse_backs::composition_completed_with_output(placement, value),
                    )
                    .map_err(|error| format!("complete Morse composition host-call: {error:?}"))?;
                continue;
            } else if contract == &gate_bool_contract_id
                && lowered_operation.target_kind.as_ref() == Some(&gate_bool_target_kind)
            {
                let enabled = flow_gate_back::decode_bool(input)?;
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(
                        request.node,
                        request.request,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: enabled.then_some(request.input),
                            failure: None,
                        },
                    )
                    .map_err(|error| format!("complete flow/gate bool decode: {error:?}"))?;
                continue;
            } else if contract.as_str() == conduit_std_offers::KEYMAP_SELECT_HOST_CALL
                || (contract == &keymap_contract_id
                    && lowered_operation.target_kind.as_ref() == Some(&keymap_target_kind))
                || (contract == &chords_contract_id
                    && lowered_operation.target_kind.as_ref() == Some(&chords_target_kind))
            {
                let node = usize::from(request.node.0);
                let completion = if contract.as_str() == conduit_std_offers::KEYMAP_SELECT_HOST_CALL
                {
                    input_semantic_backs::select_host(&mut input_keymaps[node], input)
                } else {
                    input_semantic_backs::execute_host(
                        contract == &keymap_contract_id,
                        &mut input_keymaps[node],
                        input,
                    )
                };
                let outcome = match completion {
                    Ok(Some(encoded)) => {
                        let value = scheduler
                            .store_host_value(encoded.as_slice())
                            .map_err(|error| format!("store input semantic output: {error:?}"))?;
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: Some(
                                BoundedValueRef::new(
                                    value,
                                    lowered_operation.binding.maximum_output_bytes,
                                )
                                .map_err(|error| {
                                    format!("bound input semantic output: {error:?}")
                                })?,
                            ),
                            failure: None,
                        }
                    }
                    Ok(None) => HostCallOutcome {
                        disposition: HostCallDisposition::Completed,
                        output: None,
                        failure: None,
                    },
                    Err(failure) => HostCallOutcome {
                        disposition: HostCallDisposition::Failed,
                        output: None,
                        failure: Some(failure),
                    },
                };
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete input semantic host-call: {error:?}"))?;
                continue;
            } else if math_host.matches(contract, lowered_operation.target_kind.as_ref()) {
                math_host.complete(fragment, request, &mut scheduler, &mut host_calls)?;
                continue;
            } else if face_construction.matches(contract, lowered_operation.target_kind.as_ref()) {
                face_construction.complete(
                    fragment,
                    request,
                    contract,
                    lowered_operation.target_kind.as_ref(),
                    &mut scheduler,
                    &mut host_calls,
                )?;
                continue;
            } else if contract.as_str() == conduit_std_offers::indicator_resource::OPERATION {
                let outcome = indicator_host.present(request, input);
                host_calls.record(request)?;
                scheduler
                    .complete_host_call(request.node, request.request, outcome)
                    .map_err(|error| format!("complete indicator operation: {error:?}"))?;
                continue;
            } else if lowered_operation.target_kind.as_ref() == Some(&graphics_face_target_kind) {
                let scene = conduit_face::GraphicsScene::decode(input)
                    .map_err(|error| format!("graphics face input is invalid: {error:?}"))?;
                writeln!(
                    _output,
                    "graphics scene commands={}",
                    scene.commands().len()
                )
                .map_err(|error| error.to_string())?;
            } else if lowered_operation.target_kind.as_ref() == Some(&structured_face_target_kind) {
                structured_face_host.capture(request, input)?;
            } else if !simple_face_host::present_named(
                lowered_operation.target_kind.as_ref(),
                input,
                _output,
                fragment
                    .placements
                    .iter()
                    .find(|placement| {
                        lowered.identity.node_for_placement(&placement.placement_id)
                            == Some(request.node)
                    })
                    .filter(|placement| {
                        placement
                            .configuration
                            .iter()
                            .any(|entry| entry.key == "label")
                    })
                    .map(|placement| {
                        conduit_semantic_catalog::face_data_label(&placement.configuration)
                    })
                    .transpose()?,
            )? {
                #[cfg(test)]
                {
                    if contract != &observer_contract_id
                        || lowered_operation.target_kind.as_ref() != Some(&observer_target_kind)
                    {
                        return Err("installed Host Call contract is unsupported".to_string());
                    }
                    let tick = decode_tick(input).map_err(|error| error.to_string())?;
                    observed_ticks.push(tick);
                    writeln!(_output, "receipt tick sequence={tick}")
                        .map_err(|error| error.to_string())?;
                }
                #[cfg(not(test))]
                return Err("installed Host Call contract is unsupported".to_string());
            }
            host_calls.record(request)?;
            scheduler
                .complete_host_call(
                    request.node,
                    request.request,
                    HostCallOutcome {
                        disposition: HostCallDisposition::Completed,
                        output: None,
                        failure: None,
                    },
                )
                .map_err(|error| format!("complete std host-call: {error:?}"))?;
        }
        // A synchronous effect may observe a newly requested stop. Return to
        // the ordinary cancellation owner before its cancelled completion can
        // be interpreted as an unrelated Back failure, preserving the request.
        if accepted_stop.is_none() && control.stop_requested() {
            continue;
        }
        let step = if lowered.fusions.is_empty() {
            scheduler.step()
        } else {
            scheduler.step_with_checkpoint(|_| accepted_stop.is_some() || !control.stop_requested())
        };
        let status = match step {
            Ok(status) => status,
            Err(conduit_kernel::scheduler::SchedulerError::BackFailed(failure))
                if math_host.accept_failure(
                    scheduler
                        .signs()
                        .events()
                        .filter(|event| {
                            event.kind == conduit_kernel::KernelEventKind::StepFuelGranted
                        })
                        .last()
                        .map(|event| event.node),
                    failure.detail,
                ) =>
            {
                scheduler
                    .cancel()
                    .map_err(|error| format!("clean up failed quantity Play: {error:?}"))?;
                deadlines.clear();
                break TerminalDisposition::Failed {
                    reason: conduit_core::FailureReason::RequiredBranchFailed,
                };
            }
            Err(error) => return Err(fusion::step_failure(error, &scheduler, fragment, &lowered)),
        };
        if !lowered.fusions.is_empty() && accepted_stop.is_none() && control.stop_requested() {
            continue;
        }
        match status {
            SchedulerStatus::Progress { .. } => {}
            SchedulerStatus::Drained if lifecycle::drained_completes(fragment, attach_live) => {
                break TerminalDisposition::Completed;
            }
            SchedulerStatus::Drained => {
                lifecycle::await_live_control(control);
            }
            SchedulerStatus::Idle => {
                if body_conversation_context_host.poll(&mut scheduler)? {
                    continue;
                }
                if keyboard_host.poll(&mut scheduler)? {
                    continue;
                }
                let mut completed_midi_input = false;
                let mut pending_midi_input = false;
                for node in 0..midi_input_requests.len() {
                    let Some(request) = midi_input_requests[node] else {
                        continue;
                    };
                    pending_midi_input = true;
                    let session = midi_input_sessions[node]
                        .as_mut()
                        .ok_or_else(|| "pending MIDI input has no admitted session".to_string())?;
                    let readable = match session.wait_readable(Duration::from_millis(u64::from(
                        crate::hosted_midi::MIDI_READINESS_WAIT_MILLIS,
                    ))) {
                        Ok(readable) => readable,
                        Err(error) => {
                            scheduler
                                .complete_host_call(
                                    request.node,
                                    request.request,
                                    midi_input_back::failure_outcome(error),
                                )
                                .map_err(|completion| {
                                    format!("complete MIDI input readiness failure: {completion:?}")
                                })?;
                            midi_input_requests[node] = None;
                            completed_midi_input = true;
                            continue;
                        }
                    };
                    if !readable {
                        continue;
                    }
                    let now_micros = timer.monotonic_now_micros().ok_or_else(|| {
                        "admitted MIDI input monotonic-microsecond Base is unavailable".to_string()
                    })?;
                    let outcome = match session.poll(now_micros) {
                        Ok(crate::hosted_midi::MidiInputPoll::Pending) => continue,
                        Ok(crate::hosted_midi::MidiInputPoll::Observation(observation)) => {
                            let encoded = observation.encode().map_err(|error| {
                                format!("encode exact MIDI input observation: {error:?}")
                            })?;
                            let value = scheduler.store_host_value(&encoded).map_err(|error| {
                                format!("store MIDI input observation: {error:?}")
                            })?;
                            HostCallOutcome {
                                disposition: HostCallDisposition::Completed,
                                output: Some(
                                    BoundedValueRef::new(
                                        value,
                                        conduit_midi::MIDI_INPUT_OBSERVATION_ENCODED_LEN as u32,
                                    )
                                    .map_err(|error| {
                                        format!("bound MIDI input observation: {error:?}")
                                    })?,
                                ),
                                failure: None,
                            }
                        }
                        Err(error) => midi_input_back::failure_outcome(error),
                    };
                    scheduler
                        .complete_host_call(request.node, request.request, outcome)
                        .map_err(|error| format!("complete MIDI input host-call: {error:?}"))?;
                    midi_input_requests[node] = None;
                    completed_midi_input = true;
                }
                if completed_midi_input {
                    continue;
                }
                let pending_audio = playback_requests.iter().any(Option::is_some)
                    || speech_synthesis_host::has_pending(&speech_synthesis_hosts);
                let completed_deadline = if pending_audio
                    || installed_local_model.is_pending()
                    || installed_model_work.is_pending()
                    || native_call
                        .as_ref()
                        .is_some_and(|source| source.is_pending())
                {
                    deadlines.complete_ready(&mut scheduler, timer)?
                } else {
                    deadlines.complete_next(&mut scheduler, timer)?
                };
                if completed_deadline {
                    continue;
                }
                if !deadlines.is_empty()
                    || pending_midi_input
                    || pending_audio
                    || installed_local_model.is_pending()
                    || installed_model_work.is_pending()
                    || native_call
                        .as_ref()
                        .is_some_and(|source| source.is_pending())
                    || keyboard_host.is_pending()
                    || body_conversation_context_host.is_pending()
                {
                    std::thread::park_timeout(Duration::from_millis(1));
                    continue;
                }
                if accepted_stop.is_none() {
                    if let Some(observed) = live_observed {
                        if fore_inputs.wait_for_activity(observed)? {
                            continue;
                        }
                    }
                }
                return Err(format!(
                    "installed kernel became idle before completion: {:?}",
                    scheduler.signs().events().collect::<Vec<_>>()
                ));
            }
            SchedulerStatus::Cancelled => {
                break TerminalDisposition::Cancelled {
                    reason: CancellationReason::OperatorRequested,
                };
            }
        }
    };
    for planned in lowered
        .fore_ports
        .iter()
        .filter(|port| port.direction == conduit_core::PortDirection::Output)
    {
        if !scheduler
            .remote_egress_terminal(planned.endpoint, planned.cord)
            .map_err(|error| format!("observe external Fore terminal: {error:?}"))?
        {
            return Err(format!(
                "external Fore output '{}' did not reach an observed normal terminal",
                planned.front_port_id.as_str()
            ));
        }
    }
    for state in synth_states.iter_mut().flatten() {
        state.stop();
    }
    for session in playback_sessions.iter_mut().flatten() {
        if session.lifecycle() != crate::hosted_audio::PlaybackLifecycle::StoppedClosed {
            session
                .stop()
                .map_err(|error| format!("close terminal audio/play: {error:?}"))?;
        }
    }
    if !deadlines.is_empty() {
        return Err("installed deadline effects survived terminal Play state".to_string());
    }
    timer.observe_kernel_phase(crate::KernelTimingPhase::PlayFinished);
    let requests = host_calls.into_requests();
    #[cfg(test)]
    let post_play_start_allocations = play_start_probe.finish();

    let speech_recognition_receipts = if let Some(adapter) = speech_recognition {
        let discovery = adapter.discovery();
        let executable_sha256 = discovery.executable_sha256.clone();
        let model_sha256 = discovery.model_sha256.clone();
        match adapter.take_receipt() {
            Some(receipt) => {
                let placement = fragment
                    .placements
                    .iter()
                    .find(|placement| {
                        placement.implementation_id.as_str()
                            == conduit_std_offers::WHISPER_SPEECH_IMPLEMENTATION
                            || placement.implementation_id.as_str()
                                == conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION
                    })
                    .ok_or_else(|| "Whisper receipt has no exact planned placement".to_string())?;
                vec![crate::SpeechRecognitionExecutionReceipt {
                    plan_id: fragment.plan_id.clone(),
                    active_play_id: active_play.active_play_id.clone(),
                    placement_id: placement.placement_id.clone(),
                    implementation_id: placement.implementation_id.clone(),
                    executable_sha256,
                    model_sha256,
                    audio_sha256: receipt.audio_sha256,
                    text_sha256: receipt.text_sha256,
                    text_bytes: receipt.text_bytes,
                    diagnostic_bytes: receipt.diagnostic_bytes,
                }]
            }
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };

    for driver in scheduler.drivers() {
        robotics_effect::write_simulated_drive_effect(_output, driver.simulated_drive_effect())?;
    }

    #[cfg(test)]
    if fragment
        .placements
        .iter()
        .any(|placement| placement.implementation_id.as_str() == TEST_OBSERVER_IMPLEMENTATION)
    {
        let tick_placement = fragment
            .placements
            .iter()
            .find(|placement| {
                placement.implementation_id.as_str() == TICK_FACTORY.implementation_id
            })
            .ok_or_else(|| "tick observer fixture has no installed tick source".to_string())?;
        let count = parse_tick_configuration(&tick_placement.configuration)
            .map_err(|error| error.to_string())?
            .count;
        if observed_ticks != (0..count).collect::<Vec<_>>() {
            return Err("tick observer received an incomplete or reordered sequence".to_string());
        }
    }
    if scheduler.values().used_items() != 0 {
        return Err(format!(
            "installed kernel retained values after completion: items={} bytes={}",
            scheduler.values().used_items(),
            scheduler.values().used_bytes()
        ));
    }
    let driver_capacity_after = scheduler
        .drivers()
        .iter()
        .map(InstalledBack::allocation_capacity)
        .sum::<usize>();
    let value_allocation_after = scheduler.values().allocation_capacities();
    let alife_capacity_after = alife_host.allocation_capacity();
    if driver_capacity_after != driver_capacity_before
        || value_allocation_after != value_allocation_before
        || alife_capacity_after != alife_capacity_before
    {
        return Err("installed storage grew after Play start".to_string());
    }
    for request in &requests {
        execution_identity
            .bind_request(
                &lowered.identity,
                request.node,
                request.request,
                request.call,
            )
            .map_err(|error| format!("bind std request identity: {error:?}"))?;
    }
    if !matches!(terminal_disposition, TerminalDisposition::Completed) {
        structured_face_host.retain_realized_effects();
    }
    let (mut observations, face_ids) = structured_face_host.project(
        advertisement,
        fragment,
        &active_play,
        &lowered.identity,
        &mut execution_identity,
        next_sign_sequence,
    )?;
    if let Some(failure) = math_host.failure_observation(
        advertisement,
        fragment,
        &active_play,
        &mut execution_identity,
        next_sign_sequence,
    )? {
        observations.push(failure);
    }
    let terminal_sign = bind_sign(
        &advertisement.host_id,
        &advertisement.boot_id,
        Some(&active_play.active_play_id),
        *next_sign_sequence,
    );
    *next_sign_sequence = next_sign_sequence
        .checked_add(1)
        .ok_or_else(|| "std sign sequence exhausted".to_string())?;
    execution_identity
        .bind_sign(&terminal_sign, None, None, None)
        .map_err(|error| format!("bind std terminal sign: {error:?}"))?;
    observations.push(Observation {
        sign_id: terminal_sign.sign_id,
        active_play_id: Some(active_play.active_play_id.clone()),
        face_id: None,
        host_id: advertisement.host_id.clone(),
        boot_id: advertisement.boot_id.clone(),
        plan_id: Some(fragment.plan_id.clone()),
        placement_id: None,
        connection_id: None,
        kind: ObservationKind::PlanTerminal {
            disposition: terminal_disposition,
        },
    });
    let control_receipts = accepted_stop
        .map(|request_id| RunControlReceipt {
            request_id,
            active_play_id: active_play.active_play_id.clone(),
            disposition: RunControlDisposition::Accepted,
        })
        .into_iter()
        .collect();
    let playback = playback_sessions
        .iter()
        .flatten()
        .map(crate::hosted_audio::PlaybackSession::report)
        .collect();
    let wav_artifacts = wav_artifact_sessions
        .iter()
        .flatten()
        .map(crate::hosted_wav_artifact::WavArtifactSession::report)
        .collect();
    for session in midi_input_sessions.iter_mut().flatten() {
        if session.report().lifecycle == crate::hosted_midi::MidiInputLifecycle::Open {
            session.cancel();
        }
    }
    let midi_input = midi_input_sessions
        .iter()
        .flatten()
        .map(crate::hosted_midi::MidiInputSession::report)
        .collect();
    for session in midi_output_sessions.iter_mut().flatten() {
        if session.report().lifecycle != crate::hosted_midi::MidiOutputLifecycle::StoppedClosed {
            session
                .stop()
                .map_err(|error| format!("close MIDI output: {error:?}"))?;
        }
    }
    let midi_output = midi_output_sessions
        .iter()
        .flatten()
        .map(crate::hosted_midi::MidiOutputSession::report)
        .collect();
    let report = StdRunReport {
        observations,
        receipts: Vec::new(),
        control_receipts,
        speech_recognition: speech_recognition_receipts,
        microphone: microphone
            .and_then(crate::hosted_microphone::AlsaMicrophoneAdapter::take_receipt)
            .into_iter()
            .collect(),
        external_fore_deliveries,
        kernel: Some(StdKernelExecutionReport {
            external_fore_stream: fore_inputs.stream_stats(),
            active_play_id: active_play.active_play_id.clone(),
            active_play,
            decisions: scheduler.decisions(),
            logical_invocations: scheduler.logical_invocations(),
            kernel_events: scheduler.signs().len(),
            kernel_sign: scheduler.signs().events().collect(),
            routed_values: None,
            debug_history: scheduler.signs().debug_history(),
            value_allocation_capacity_before: value_allocation_before,
            value_allocation_capacity_after: value_allocation_after,
            face_ids,
            playback,
            wav_artifacts,
            midi_input,
            midi_output,
            identity: execution_identity,
            fore_endpoints: lowered.identity.fore_endpoints.clone(),
            #[cfg(test)]
            post_play_start_allocations,
        }),
    };
    let graceful_state_count = fragment
        .states
        .iter()
        .filter(|state| {
            fragment
                .placements
                .iter()
                .find(|placement| placement.gear_id == state.gear_id)
                .is_some_and(|placement| {
                    placement.implementation_id.as_str()
                        == conduit_std_offers::STATE_VALUE_STD_IMPLEMENTATION
                })
        })
        .count();
    retained_run::finish(report, scheduler, graceful_state_count, lowered.identity)
}
