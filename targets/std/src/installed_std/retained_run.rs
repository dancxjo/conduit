//! Keep owned State separate from cloneable execution reports.
use super::{InstalledBack, InstalledScheduler};
#[cfg(test)]
use super::{RunControl, TimerAdapter};
use crate::{state_value::RetainedStdRun, StdRunReport};
use conduit_core::HostAdvertisement;
#[cfg(test)]
use conduit_core::PlanFragment;
#[cfg(test)]
use std::io::Write;
use std::path::Path;

pub(crate) struct DurableStateRun<'a> {
    pub body: &'a conduit_body::BodyId,
    pub root: &'a Path,
}

pub(crate) struct RunLifecycle<'a, 'indicator, 'external> {
    pub control: &'a super::RunControl,
    pub retained: Option<&'a mut Vec<crate::state_value::RetainedTypedState>>,
    pub indicator: Option<&'indicator mut dyn crate::hosted_indicator::HostedIndicatorAdapter>,
    pub attach_live: bool,
    pub speech_recognition: Option<&'a mut crate::hosted_speech_recognition::WhisperSpeechAdapter>,
    pub microphone: Option<&'a mut crate::hosted_microphone::AlsaMicrophoneAdapter>,
    pub wav_artifact: Option<&'a crate::hosted_wav_artifact::WavArtifactSelection>,
    pub speech_synthesis: Option<&'a crate::hosted_speech_synthesis::EspeakSpeechAdapter>,
    pub vision: Option<&'a mut crate::hosted_vision::FiniteHostedVisionBase>,
    pub external_fore: Option<crate::host_execution::ExternalForeRun<'external>>,
    pub spoken_mask: Option<crate::spoken_mask_runtime::SpokenMaskPreparation>,
    pub direct_spoken_mask: Option<crate::direct_spoken_mask_runtime::DirectSpokenMaskPreparation>,
    pub durable_state: Option<DurableStateRun<'a>>,
    pub hosted_frame: Option<&'a crate::HostedFrameBack>,
    pub closed_numerical: Option<&'a super::closed_numerical_scope::ClosedNumericalScope>,
}

pub(crate) struct InstalledRunHost<'a, 'keyboard, 'model> {
    #[cfg(target_os = "linux")]
    pub selected_json_snapshot:
        Option<&'a crate::json_snapshot_file::SelectedJsonSnapshotResidence>,
    pub native_source: Option<(
        &'a conduit_core::BaseRegistry,
        &'model mut crate::selected_native_source::InitializedNativeSource,
    )>,
    #[cfg(target_os = "linux")]
    pub selected_text_file: Option<&'a crate::text_file::SelectedTextFileResidence>,
    pub advertisement: &'a HostAdvertisement,
    pub playback: Option<&'a crate::hosted_audio::HostedPlaybackSelection>,
    pub midi_input: Option<&'a crate::hosted_midi::HostedRawMidiSelection>,
    pub midi_output: Option<&'a crate::hosted_midi::MidiOutputSelection>,
    pub keyboard: Option<&'keyboard mut dyn crate::hosted_keyboard::HostedKeyboardAdapter>,
    pub local_model:
        Option<&'model mut (dyn crate::hosted_local_model::HostedLocalModelAdapter + 'static)>,
    pub vector_search:
        Option<&'model mut (dyn crate::hosted_vector_search::HostedVectorSearchAdapter + 'static)>,
    pub model_work:
        Option<&'model mut (dyn crate::hosted_model_work::HostedModelWorkAdapter + 'static)>,
    pub calendar: Option<&'model mut (dyn crate::hosted_calendar::HostedCalendarAdapter + 'static)>,
    pub body_conversation_context: Option<&'a crate::BodyConversationContextSource>,
}

#[cfg(test)]
pub(crate) fn run_fragment<W: Write, T: TimerAdapter>(
    host: InstalledRunHost<'_, '_, '_>,
    fragment: &PlanFragment,
    play_sequence: u64,
    next_sign_sequence: &mut u64,
    output: &mut W,
    timer: &mut T,
    control: &RunControl,
) -> Result<StdRunReport, String> {
    super::run_fragment_retaining(
        host,
        fragment,
        play_sequence,
        next_sign_sequence,
        output,
        timer,
        RunLifecycle {
            control,
            retained: None,
            indicator: None,
            attach_live: false,
            speech_recognition: None,
            microphone: None,
            wav_artifact: None,
            speech_synthesis: None,
            vision: None,
            external_fore: None,
            spoken_mask: None,
            direct_spoken_mask: None,
            durable_state: None,
            hosted_frame: None,
            closed_numerical: None,
        },
    )
    .map(|run| run.report)
}

pub(super) fn finish(
    mut report: StdRunReport,
    scheduler: Box<InstalledScheduler>,
    state_count: usize,
    identity: conduit_plan_lowering::lowering::KernelIdentityMap,
) -> Result<RetainedStdRun, String> {
    let mut states = Vec::with_capacity(state_count);
    use conduit_kernel::{SignQuery, SignSink};
    let capture = scheduler.signs().routed_value_limit().is_some();
    if state_count != 0 || capture {
        let retired = scheduler.try_retire().map_err(|_| {
            if capture {
                "routed observation requires a terminal drained execution".to_string()
            } else {
                "State execution is not terminal and drained; continuity unavailable".to_string()
            }
        })?;
        if capture {
            let kernel = report
                .kernel
                .as_mut()
                .ok_or("missing installed execution report")?;
            kernel.routed_values = Some(crate::StdRoutedValues {
                play: kernel.active_play_id.clone(),
                identity,
                gap: retired.signs.retention_gap(),
                history: retired
                    .signs
                    .into_routed_history()
                    .ok_or("missing admitted route storage")?,
            });
        }
        for driver in retired.drivers.into_iter().take(retired.active_nodes) {
            if let InstalledBack::TypedState(operation) = driver {
                let state = operation
                    .try_retire()
                    .map_err(|failure| format!("retire typed State: {}", failure.reason))?;
                states.push(state);
            }
        }
        if states.len() != state_count {
            return Err("retired State ownership differs from the sealed count".into());
        }
    }
    Ok(RetainedStdRun { report, states })
}
