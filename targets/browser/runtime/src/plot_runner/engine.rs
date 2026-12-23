//! Finite generic browser execution envelope for inline Plots.

#[path = "engine_application.rs"]
pub(super) mod application;
#[path = "engine_attempt.rs"]
mod attempt;
#[path = "engine_completions.rs"]
mod completions;
#[path = "engine_input_effects.rs"]
mod inputs;
#[path = "engine_patchbay_fore.rs"]
mod patchbay_fore;
#[path = "engine_thermostat.rs"]
pub(super) mod thermostat;
pub(super) use completions::{complete_host_effect, complete_host_effect_with_output};
#[path = "engine_preparation.rs"]
pub(super) mod preparation;
#[path = "resource_effect.rs"]
pub(super) mod resource_effect;
#[path = "engine_transforms.rs"]
pub(super) mod transforms;
use preparation::{prepare_scheduler, validate_envelope};
#[path = "engine_timer.rs"]
mod timer;
use timer::decode_timer_duration;
#[path = "engine_stem.rs"]
mod stem;

#[cfg(test)]
#[path = "quantity_tests.rs"]
mod quantity_tests;

#[cfg(test)]
use crate::installed_browser::BROWSER_TOTAL_VALUE_BYTES;
use crate::installed_browser::{
    factory, BrowserBack, BrowserManifestation, BROWSER_HOST_CALLS_PER_GEAR,
    BROWSER_HOST_CALL_BINDINGS, BROWSER_PENDING_REQUESTS, BROWSER_PORTS_PER_GEAR,
    BROWSER_QUEUE_SLOTS, BROWSER_ROUTE_SLOTS, BROWSER_ROUTE_TARGETS, BROWSER_SIGN_ITEMS,
    BROWSER_VALUE_ITEMS, MAXIMUM_BROWSER_CORDS, MAXIMUM_BROWSER_GEARS, MAXIMUM_BROWSER_PLOT_CORDS,
    MAXIMUM_BROWSER_PLOT_GEARS, MAXIMUM_BROWSER_VALUE_BYTES,
};
use conduit_core::PlanFragment;
use conduit_kernel::scheduler::{
    CordSpec, FixedScheduler, HostCallRequest, NodeSpec, SchedulerStatus,
};
use conduit_kernel::{
    BoundedValueRef, CordId, FixedHostCallBindings, FixedRoutes, HostCallDisposition,
    HostCallOutcome, HostedSignLog, HostedValueStore, NodeId,
};
#[cfg(test)]
use conduit_plan_lowering::lowering::lower_plan_fragment;
use conduit_plan_lowering::lowering::{lower_plan_fragment_for_profile, LoweredPlanFragment};

#[path = "engine_storage.rs"]
mod storage;
use storage::{BrowserKernel, PreparedStorageWitness};

/// Host-prepared state accompanies, but never replaces, the production kernel.
pub(super) struct TourScheduler {
    pub(super) failure: Option<conduit_kernel::Failure>,
    // Hosted preparation may allocate; keeping the fixed-capacity kernel in
    // one stable allocation avoids copying its bounded tables through native
    // and Wasm ABI session transitions. Play itself performs no allocation.
    kernel: Box<BrowserKernel>,
    pub(super) _prepared_storage: PreparedStorageWitness,
    snapshots: Vec<Option<Box<resource_effect::SnapshotState>>>,
    selectors: Vec<Option<crate::installed_browser::pointer_selector::PreparedSelector>>,
    mappings: Vec<Option<conduit_semantic_catalog::QuantityMapping>>,
    audio_tones: Vec<Option<crate::installed_browser::audio_tone::PreparedAudioTone>>,
    audio_gains: Vec<Option<crate::installed_browser::audio_gain::PreparedAudioGain>>,
    attempts: Vec<Option<conduit_semantic_catalog::BoundedButtonAttemptCodec>>,
    comparisons: Vec<Option<conduit_semantic_catalog::BoundedPatternComparisonCodec>>,
    timing: Vec<Option<crate::installed_browser::timing::PreparedTiming>>,
    keymaps: Vec<Option<crate::installed_browser::keymap::PreparedKeymap>>,
    pub(super) saved_choices:
        Vec<Option<crate::installed_browser::saved_choice::SavedChoiceConfiguration>>,
    pub(super) documents: Vec<Option<Box<crate::installed_browser::body_document::Document>>>,
    text_states: Vec<Option<Box<crate::installed_browser::text_state::PreparedTextState>>>,
    deliveries: Vec<Option<conduit_net::BoundedRecordDeliveryStatusCodec>>,
    histories: Vec<Option<crate::installed_browser::historical::PreparedHistory>>,
    replay_sources: Vec<Option<Box<crate::installed_browser::replay_source::PreparedReplaySource>>>,
    replay_controls:
        Vec<Option<Box<crate::installed_browser::replay_control::PreparedReplayControl>>>,
    template_stores:
        Vec<Option<Box<crate::installed_browser::template_storage::PreparedTemplateStore>>>,
    structured_selectors:
        Vec<Option<crate::installed_browser::structured_selector::PreparedSelector>>,
    pure_expressions: Vec<Option<crate::installed_browser::pure_expression::PreparedExpression>>,
    measurement_windows:
        Vec<Option<Box<crate::installed_browser::measurement_window::PreparedWindow>>>,
    measurement_hysteresis:
        Vec<Option<Box<crate::installed_browser::measurement_hysteresis::PreparedHysteresis>>>,
    garden_steps: Vec<Option<Box<crate::installed_browser::garden_step::PreparedGardenStep>>>,
    stroke_captures:
        Vec<Option<Box<crate::installed_browser::stroke_capture::PreparedStrokeCapture>>>,
    applications: Vec<Option<Box<super::application_state::PreparedApplication>>>,
    thermostat: Option<thermostat::ThermostatFore>,
    patchbay_fore: Vec<patchbay_fore::PatchbayFore>,
    stem_fore: Option<stem::StemFore>,
}

impl core::ops::Deref for TourScheduler {
    type Target = BrowserKernel;

    fn deref(&self) -> &Self::Target {
        &self.kernel
    }
}

impl core::ops::DerefMut for TourScheduler {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.kernel
    }
}

#[path = "engine_effect.rs"]
mod effect;
pub(super) use effect::{BrowserHostEffect, PendingHostEffect};

pub(super) enum DriveStatus {
    Effect(PendingHostEffect),
    Quiescent,
    SemanticCompleted,
    Waiting { pending_effects: usize },
}

pub(super) fn prepare(
    fragment: &PlanFragment,
) -> Result<(TourScheduler, PendingHostEffect), String> {
    let lowered = lower_plan_fragment_for_profile(
        fragment,
        crate::installed_browser::typed_state::storage_profile(),
    )
    .map_err(|error| format!("lower executable-tour Plan: {error:?}"))?;
    validate_envelope(fragment, &lowered, false)?;
    let mut scheduler = prepare_scheduler(fragment, &lowered)?;
    let pending = match drive(&mut scheduler, fragment)? {
        DriveStatus::Effect(pending) => pending,
        DriveStatus::Quiescent => {
            return Err("Tour Play became quiescent without a planned host effect".into())
        }
        DriveStatus::SemanticCompleted => {
            return Err("Tour Play semantically completed without a planned host effect".into())
        }
        DriveStatus::Waiting { .. } => {
            return Err("initial browser effect is already pending".into())
        }
    };
    Ok((scheduler, pending))
}

pub(super) fn prepare_remote_fragment(
    fragment: &PlanFragment,
) -> Result<(TourScheduler, LoweredPlanFragment), String> {
    let lowered = lower_plan_fragment_for_profile(
        fragment,
        crate::installed_browser::typed_state::storage_profile(),
    )
    .map_err(|error| format!("lower multi-host executable-tour Plan: {error:?}"))?;
    validate_envelope(fragment, &lowered, true)?;
    let scheduler = prepare_scheduler(fragment, &lowered)?;
    Ok((scheduler, lowered))
}

pub(super) fn drive(
    scheduler: &mut TourScheduler,
    fragment: &PlanFragment,
) -> Result<DriveStatus, String> {
    drive_with_placement(scheduler, fragment.completion_policy, |node| {
        fragment.placements.get(usize::from(node.0))
    })
}

pub(super) fn drive_with_placement<'a>(
    scheduler: &mut TourScheduler,
    completion_policy: conduit_core::PlanCompletionPolicy,
    placement_for: impl Fn(NodeId) -> Option<&'a conduit_core::PlannedGear>,
) -> Result<DriveStatus, String> {
    drive_with_boundary(scheduler, completion_policy, placement_for, false, &[])
}

/// The same installed effects, with an external Cord allowed to await traffic.
/// Waiting is not completion; the remote owner must inspect its exact endpoint.
pub(super) fn drive_remote(
    scheduler: &mut TourScheduler,
    fragment: &PlanFragment,
    egress: &[(conduit_kernel::RemoteEndpointId, CordId)],
) -> Result<DriveStatus, String> {
    drive_with_boundary(
        scheduler,
        fragment.completion_policy,
        |node| fragment.placements.get(usize::from(node.0)),
        true,
        egress,
    )
}

fn drive_with_boundary<'a>(
    scheduler: &mut TourScheduler,
    completion_policy: conduit_core::PlanCompletionPolicy,
    placement_for: impl Fn(NodeId) -> Option<&'a conduit_core::PlannedGear>,
    allow_remote_wait: bool,
    remote_egress: &[(conduit_kernel::RemoteEndpointId, CordId)],
) -> Result<DriveStatus, String> {
    loop {
        stem::capture(scheduler)?;
        thermostat::capture_output(scheduler)?;
        for &(endpoint, cord) in remote_egress {
            if scheduler
                .remote_egress_offer(endpoint, cord)
                .map_err(debug_error)?
                .is_some()
            {
                return Ok(DriveStatus::Waiting {
                    pending_effects: scheduler.pending_host_call_count(),
                });
            }
        }
        if scheduler.has_ready_work() {
            match scheduler.step().map_err(|error| {
                if let conduit_kernel::scheduler::SchedulerError::BackFailed(detail) = &error {
                    scheduler.failure = Some(*detail);
                }
                debug_error(error)
            })? {
                SchedulerStatus::Progress { .. } => continue,
                SchedulerStatus::Cancelled => return Err("Tour Play was cancelled".into()),
                SchedulerStatus::Drained | SchedulerStatus::Idle => {}
            }
        }
        if let Some(request) = scheduler.next_host_request() {
            let placement = placement_for(request.node)
                .ok_or_else(|| "browser request has no planned placement".to_string())?;
            let operation = placement
                .host_calls
                .get(usize::from(request.call.0))
                .ok_or_else(|| "browser request has no planned Host Call".to_string())?;
            if operation.contract_id.as_str()
                == conduit_body_make::stem_runtime_catalog::STEM_HOST_CALL
            {
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::StemPrepare,
                }));
            }
            if resource_effect::matches(operation.contract_id.as_str()) {
                if let Some(pending) = resource_effect::begin(scheduler, placement, request)? {
                    return Ok(DriveStatus::Effect(pending));
                }
                continue;
            }
            if transforms::complete_transform(scheduler, placement, operation, request)? {
                continue;
            }
            let input = scheduler
                .host_value(request.input.value)
                .map_err(debug_error)?
                .to_vec();
            if operation.contract_id.as_str()
                == crate::installed_browser::audio_io::CAPTURE_OPERATION
            {
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::AudioCapture,
                }));
            }
            if operation.contract_id.as_str() == crate::installed_browser::audio_io::DRAIN_OPERATION
            {
                if !input.is_empty() {
                    return Err("PCM drain input must be empty".into());
                }
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::PcmPlayback { frame: None },
                }));
            }
            if operation.contract_id.as_str() == crate::installed_browser::audio_io::PLAY_OPERATION
            {
                conduit_audio::PcmFrameHeader::decode_frame(&input)
                    .map_err(|error| format!("browser PCM playback frame: {error:?}"))?;
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::PcmPlayback { frame: Some(input) },
                }));
            }
            if operation.contract_id.as_str()
                == crate::installed_browser::button_attempt::TIMED_BUTTON_ATTEMPT_OBSERVE_HOST_CALL
            {
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::ClockObservation,
                }));
            }
            if operation.contract_id.as_str()
                == crate::installed_browser::ambient_wallpaper::OPERATION
            {
                if !input.is_empty() {
                    return Err("wallpaper clock observation input must be empty".into());
                }
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::WallpaperClock,
                }));
            }
            if operation.contract_id.as_str() == crate::browser_civil_clock::CIVIL_CLOCK_OPERATION {
                if !input.is_empty() {
                    return Err("civil clock observation input must be empty".into());
                }
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::CivilClockObservation,
                }));
            }
            if operation.contract_id.as_str() == conduit_core::WAIT_HOST_CALL_CONTRACT
                || operation.contract_id.as_str()
                    == conduit_core::MONOTONIC_TIMER_HOST_CALL_CONTRACT
            {
                let duration_millis = decode_timer_duration(operation, &input)?;
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::Timer { duration_millis },
                }));
            }
            if operation.contract_id.as_str() == crate::installed_browser::startup_chime::HOST_CALL
            {
                let pulse = conduit_core::InfoBool::decode(&input)
                    .map_err(|error| format!("audio cue pulse: {error:?}"))?;
                if pulse.get() {
                    return Ok(DriveStatus::Effect(PendingHostEffect {
                        request,
                        effect: BrowserHostEffect::AudioCue,
                    }));
                }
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
                    .map_err(debug_error)?;
                continue;
            }
            if operation.contract_id.as_str() == crate::installed_browser::pitch_tone::HOST_CALL {
                let quantity = conduit_core::Quantity::decode(&input)
                    .map_err(|error| format!("pitch tone quantity: {error:?}"))?
                    .to_i64(conduit_core::Unit::Hertz)
                    .map_err(|error| format!("pitch tone frequency: {error:?}"))?;
                let hertz = u32::try_from(quantity)
                    .map_err(|_| "pitch tone frequency must be positive".to_string())?;
                if !(20..=20_000).contains(&hertz) {
                    return Err("pitch tone frequency must be between 20 Hz and 20000 Hz".into());
                }
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::PitchTone { hertz },
                }));
            }
            if operation.contract_id.as_str() == crate::installed_browser::body_document::HOST_CALL
            {
                scheduler.documents[usize::from(request.node.0)]
                    .as_mut()
                    .ok_or("Body document was not prepared")?
                    .begin(&input)?;
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::BodyDocument,
                }));
            }
            if operation.contract_id.as_str() == crate::installed_browser::text_editor::HOST_CALL {
                let document = crate::installed_browser::text_editor::document(placement, &input)?;
                return Ok(DriveStatus::Effect(PendingHostEffect {
                    request,
                    effect: BrowserHostEffect::TextEditor(document),
                }));
            }
            if let Some(effect) = inputs::effect(operation.contract_id.as_str()) {
                return Ok(DriveStatus::Effect(PendingHostEffect { request, effect }));
            }
            let installation = factory(&placement.implementation_id)
                .ok_or_else(|| "browser request implementation is not installed".to_string())?;
            let perform = installation.perform.ok_or_else(|| {
                "local browser implementation requested an unknown Host Call".to_string()
            })?;
            let result = perform(placement, &input)?;
            match (result.output, result.manifestation) {
                (Some(output), None) => {
                    let output = scheduler.store_host_value(&output).map_err(debug_error)?;
                    scheduler
                        .complete_host_call(
                            request.node,
                            request.request,
                            HostCallOutcome {
                                disposition: HostCallDisposition::Completed,
                                output: Some(
                                    BoundedValueRef::new(output, operation.maximum_output_bytes)
                                        .map_err(|_| {
                                            "browser Host output exceeded its planned bound"
                                        })?,
                                ),
                                failure: None,
                            },
                        )
                        .map_err(debug_error)?;
                }
                (None, Some(manifestation)) => {
                    return Ok(DriveStatus::Effect(PendingHostEffect {
                        request,
                        effect: BrowserHostEffect::Manifestation(manifestation),
                    }));
                }
                _ => return Err("browser Host result has an invalid output shape".into()),
            }
            continue;
        }
        let status = scheduler.step().map_err(|error| {
            if let conduit_kernel::scheduler::SchedulerError::BackFailed(detail) = &error {
                scheduler.failure = Some(*detail);
            }
            debug_error(error)
        })?;
        match status {
            SchedulerStatus::Progress { .. } => {}
            SchedulerStatus::Drained => {
                return Ok(match completion_policy {
                    conduit_core::PlanCompletionPolicy::Live => DriveStatus::Quiescent,
                    conduit_core::PlanCompletionPolicy::SemanticCompletion => {
                        DriveStatus::SemanticCompleted
                    }
                })
            }
            SchedulerStatus::Idle if scheduler.pending_host_call_count() > 0 => {
                return Ok(DriveStatus::Waiting {
                    pending_effects: scheduler.pending_host_call_count(),
                });
            }
            SchedulerStatus::Idle
                if allow_remote_wait
                    || scheduler.thermostat.is_some()
                    || !scheduler.patchbay_fore.is_empty() =>
            {
                return Ok(DriveStatus::Quiescent)
            }
            SchedulerStatus::Idle => return Err("Tour Play became idle".into()),
            SchedulerStatus::Cancelled => return Err("Tour Play was cancelled".into()),
        }
    }
}

#[cfg(test)]
#[path = "body_partition_tests.rs"]
mod body_partition_tests;

fn debug_error(error: impl core::fmt::Debug) -> String {
    format!("{error:?}")
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod json_tests;

#[cfg(test)]
#[path = "timing_kernel_tests.rs"]
mod timing_kernel_tests;

#[cfg(test)]
#[path = "history_kernel_tests.rs"]
mod history_kernel_tests;

#[cfg(test)]
#[path = "measurement_plot_kernel_tests.rs"]
mod measurement_plot_kernel_tests;

#[cfg(test)]
#[path = "measurement_window_kernel_tests.rs"]
mod measurement_window_kernel_tests;

#[cfg(test)]
#[path = "stroke_capture_kernel_tests.rs"]
mod stroke_capture_kernel_tests;

#[cfg(test)]
#[path = "garden_step_kernel_tests.rs"]
mod garden_step_kernel_tests;
#[cfg(test)]
#[path = "measurement_hysteresis_kernel_tests.rs"]
mod measurement_hysteresis_kernel_tests;

#[cfg(test)]
#[path = "little_seismograph_kernel_tests.rs"]
mod little_seismograph_kernel_tests;

#[cfg(test)]
#[path = "concurrent_effect_tests.rs"]
mod concurrent_effect_tests;
#[cfg(test)]
#[path = "resource_effect_tests.rs"]
mod resource_effect_tests;

#[cfg(test)]
#[path = "engine_editor_observation.rs"]
mod editor_observation;

#[cfg(all(test, feature = "creche-surface"))]
#[path = "patchbay_publication_tests.rs"]
mod publication_tests;

#[cfg(test)]
#[path = "ambient_home_kernel_tests.rs"]
mod ambient_home_kernel_tests;
