//! Ordinary host reservation, execution and owned State result handling.
use super::*;
mod body_durable;
pub(crate) mod continuity;
#[cfg(target_os = "linux")]
mod json_snapshot;
mod reporting;
mod spoken_mask;
mod stream;
pub use stream::{ExternalForeStreamConfig, ExternalForeStreamStats};

/// Explicit acquired adapter inputs for one ordinary host execution.
#[derive(Default)]
pub struct HostedRunAdapters<'a> {
    pub keyboard: Option<&'a mut dyn hosted_keyboard::HostedKeyboardAdapter>,
    pub indicator: Option<&'a mut dyn hosted_indicator::HostedIndicatorAdapter>,
}

struct HostRunInputs<'a> {
    #[cfg(target_os = "linux")]
    json_snapshot: Option<&'a crate::json_snapshot_file::SelectedJsonSnapshotResidence>,
    keyboard: Option<&'a mut dyn hosted_keyboard::HostedKeyboardAdapter>,
    indicator: Option<&'a mut dyn hosted_indicator::HostedIndicatorAdapter>,
    retained: Option<&'a mut Vec<state_value::RetainedTypedState>>,
    attach_live: bool,
    external_fore: Option<ExternalForeRun<'a>>,
    spoken_mask: Option<crate::spoken_mask_runtime::SpokenMaskPreparation>,
    direct_spoken_mask: Option<crate::direct_spoken_mask_runtime::DirectSpokenMaskPreparation>,
    durable_state: Option<installed_std::DurableStateRun<'a>>,
}

pub struct ExternalForeRun<'a> {
    /// Total retained Current values per output port, independent of queue capacity.
    /// None preserves the ordinary streaming realization.
    pub current_output_capacity: Option<u16>,
    pub inputs: &'a [ExternalForeInput],
    pub output: &'a mut dyn ExternalForeOutputAdapter,
    pub sequential: bool,
    pub stream: Option<ExternalForeStreamConfig>,
    pub live: Option<&'a BodyLiveForeQueue>,
}

pub(crate) fn validate_current_output_capacity(capacity: u16) -> Result<(), String> {
    if !(1..=64).contains(&capacity) {
        return Err("finite Current output history requires 1 to 64 values per port".into());
    }
    Ok(())
}

impl StdHost {
    pub fn run_external_plot_live_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        queue: &BodyLiveForeQueue,
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
    ) -> Result<StdRunReport, String> {
        if !queue.matches_local_flow_fragment(&fragment, control) {
            return Err("live Fore queue differs from the sealed fragment or stop control".into());
        }
        let result = self.run_fragment_owned_with_keyboard_to(
            fragment,
            output,
            timer,
            control,
            HostRunInputs {
                #[cfg(target_os = "linux")]
                json_snapshot: None,
                keyboard: None,
                indicator: None,
                retained: None,
                attach_live: false,
                external_fore: Some(ExternalForeRun {
                    current_output_capacity: None,
                    inputs: &[],
                    output: output_adapter,
                    sequential: true,
                    stream: None,
                    live: Some(queue),
                }),
                spoken_mask: None,
                direct_spoken_mask: None,
                durable_state: None,
            },
        );
        queue.mark_play_terminal();
        result.map(|run| run.report)
    }

    pub fn run_fragment_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
    ) -> Result<StdRunReport, String> {
        self.run_fragment_controlled_to(fragment, output, timer, &RunControl::default())
    }

    pub fn run_fragment_controlled_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
    ) -> Result<StdRunReport, String> {
        self.run_fragment_controlled_with_keyboard_to(fragment, output, timer, control, None)
    }

    pub fn run_fragment_controlled_with_keyboard_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
        keyboard: Option<&mut dyn hosted_keyboard::HostedKeyboardAdapter>,
    ) -> Result<StdRunReport, String> {
        self.run_fragment_controlled_with_adapters_to(
            fragment,
            output,
            timer,
            control,
            HostedRunAdapters {
                keyboard,
                indicator: None,
            },
        )
    }

    pub fn run_fragment_controlled_with_adapters_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
        adapters: HostedRunAdapters<'_>,
    ) -> Result<StdRunReport, String> {
        self.run_fragment_owned_with_keyboard_to(
            fragment,
            output,
            timer,
            control,
            HostRunInputs {
                #[cfg(target_os = "linux")]
                json_snapshot: None,
                keyboard: adapters.keyboard,
                indicator: adapters.indicator,
                retained: None,
                attach_live: false,
                external_fore: None,
                spoken_mask: None,
                direct_spoken_mask: None,
                durable_state: None,
            },
        )
        .map(|run| run.report)
    }

    /// Retain typed State ownership after ordinary admitted execution ends.
    pub fn run_fragment_retaining_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
    ) -> Result<state_value::RetainedStdRun, String> {
        self.run_fragment_owned_with_keyboard_to(
            fragment,
            output,
            timer,
            control,
            HostRunInputs {
                #[cfg(target_os = "linux")]
                json_snapshot: None,
                keyboard: None,
                indicator: None,
                retained: None,
                attach_live: false,
                external_fore: None,
                spoken_mask: None,
                direct_spoken_mask: None,
                durable_state: None,
            },
        )
    }

    /// Execute one product Play without treating drained work as completion.
    pub fn run_fragment_attached_controlled_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
    ) -> Result<StdRunReport, String> {
        self.run_fragment_owned_with_keyboard_to(
            fragment,
            output,
            timer,
            control,
            HostRunInputs {
                #[cfg(target_os = "linux")]
                json_snapshot: None,
                keyboard: None,
                indicator: None,
                retained: None,
                attach_live: true,
                external_fore: None,
                spoken_mask: None,
                direct_spoken_mask: None,
                durable_state: None,
            },
        )
        .map(|run| run.report)
    }

    pub fn run_external_plot_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        inputs: &[ExternalForeInput],
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
    ) -> Result<StdRunReport, String> {
        self.run_external_plot_controlled_to(
            fragment,
            inputs,
            output_adapter,
            output,
            timer,
            &RunControl::default(),
        )
    }

    /// Execute exact input Values with ordinary operator cancellation custody.
    #[allow(clippy::too_many_arguments)]
    pub fn run_external_plot_controlled_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        inputs: &[ExternalForeInput],
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
    ) -> Result<StdRunReport, String> {
        self.run_external_plot_with_mode_to(
            fragment,
            inputs,
            output_adapter,
            output,
            timer,
            control,
            false,
        )
    }

    /// Feed at most 64 values through exact Plan-sealed closing input Flows.
    /// Each Flow retains independent sequence custody; close follows drained payloads.
    /// Pressure is handled by the installed kernel loop before the next value
    /// is admitted; this does not create synthetic per-value Fore ports.
    #[allow(clippy::too_many_arguments)]
    pub fn run_external_plot_sequence_controlled_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        inputs: &[ExternalForeInput],
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
    ) -> Result<StdRunReport, String> {
        self.run_external_plot_with_mode_to(
            fragment,
            inputs,
            output_adapter,
            output,
            timer,
            control,
            true,
        )
    }

    pub fn run_external_plot_sequence_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        inputs: &[ExternalForeInput],
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
    ) -> Result<StdRunReport, String> {
        self.run_external_plot_sequence_controlled_to(
            fragment,
            inputs,
            output_adapter,
            output,
            timer,
            &RunControl::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_external_plot_with_mode_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        inputs: &[ExternalForeInput],
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
        sequential: bool,
    ) -> Result<StdRunReport, String> {
        self.run_fragment_owned_with_keyboard_to(
            fragment,
            output,
            timer,
            control,
            HostRunInputs {
                #[cfg(target_os = "linux")]
                json_snapshot: None,
                keyboard: None,
                indicator: None,
                retained: None,
                attach_live: false,
                external_fore: Some(ExternalForeRun {
                    current_output_capacity: None,
                    inputs,
                    output: output_adapter,
                    sequential,
                    stream: None,
                    live: None,
                }),
                spoken_mask: None,
                direct_spoken_mask: None,
                durable_state: None,
            },
        )
        .map(|run| run.report)
    }

    fn run_fragment_owned_with_keyboard_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
        inputs: HostRunInputs<'_>,
    ) -> Result<state_value::RetainedStdRun, String> {
        let HostRunInputs {
            keyboard,
            indicator,
            retained,
            attach_live,
            external_fore,
            spoken_mask,
            direct_spoken_mask,
            durable_state,
            #[cfg(target_os = "linux")]
            json_snapshot,
        } = inputs;
        write_operator_report(output, self.advertisement(), &fragment.plan_id, &fragment)?;

        let installed_standard = installed_std::supports_with_adapters(
            &fragment,
            self.native_source.as_ref(),
            self.hosted_frame.as_ref(),
        );
        if !installed_standard && !is_installed_kernel_signal_profile(&fragment) {
            return Err("fragment does not match the installed std kernel profile".to_string());
        }

        let advertisement = self.advertisement().clone();
        if let Some(sources) = retained.as_deref() {
            let lowered = installed_std::lower_fragment_with_continuity(&fragment, true)?;
            let identity = conduit_core::bind_active_play(
                &fragment.plan_id,
                &fragment.host_id,
                &fragment.boot_id,
                self.next_kernel_play_sequence,
            );
            installed_std::validate_retained_inputs(&fragment, &lowered, &identity, sources)?;
        }
        let reservation = self.kernel_resources.prepare_and_reserve_with_continuity(
            &advertisement,
            &fragment,
            retained.is_some(),
        )?;
        let result = (|| {
            let play = self.issue_kernel_play(&fragment)?;
            let play_sequence = play.identity.play_sequence;
            if installed_standard {
                let mut speech_scope = self
                    .speech_recognition
                    .as_mut()
                    .map(crate::hosted_speech_recognition::WhisperSpeechAdapter::scope_run_receipt);
                let needs_model = fragment.placements.iter().any(|placement| {
                    placement
                        .host_calls
                        .iter()
                        .any(|call| call.contract_id.as_str() == conduit_ai::LOCAL_MODEL_OPERATION)
                });
                let local_model = if needs_model {
                    self.local_model.as_deref_mut()
                } else {
                    None
                };
                installed_std::run_fragment_retaining(
                    installed_std::InstalledRunHost {
                        native_source: self
                            .native_source
                            .as_mut()
                            .map(|source| (&self.base_registry, source)),
                        #[cfg(target_os = "linux")]
                        selected_text_file: self.selected_text_file.as_ref(),
                        #[cfg(target_os = "linux")]
                        selected_json_snapshot: json_snapshot,
                        advertisement: &advertisement,
                        playback: self.playback.as_ref(),
                        midi_input: self.midi_input.as_ref(),
                        midi_output: self.midi_output.as_ref(),
                        keyboard,
                        local_model,
                        vector_search: self.vector_search.as_deref_mut(),
                        model_work: self.model_work.as_deref_mut(),
                        calendar: self.calendar.as_deref_mut(),
                        body_conversation_context: self.body_conversation_context.as_ref(),
                    },
                    &fragment,
                    play_sequence,
                    &mut self.next_kernel_sign_sequence,
                    output,
                    timer,
                    installed_std::RunLifecycle {
                        control,
                        retained,
                        indicator,
                        attach_live,
                        speech_recognition: speech_scope.as_mut().map(|scope| scope.adapter()),
                        microphone: self.microphone.as_mut(),
                        wav_artifact: self.wav_artifact.as_ref(),
                        speech_synthesis: self.speech_synthesis.as_ref(),
                        vision: self.vision.as_mut(),
                        external_fore,
                        spoken_mask,
                        direct_spoken_mask,
                        durable_state,
                        hosted_frame: self.hosted_frame.as_ref(),
                    },
                )
            } else {
                if control.requested_stop().is_some() {
                    return Err("kernel-signal profile cannot accept generic Run control".into());
                }
                kernel_signal::run_signal_fragment(
                    &advertisement,
                    &fragment,
                    play_sequence,
                    &mut self.next_kernel_sign_sequence,
                    output,
                    timer,
                )
                .map(|report| state_value::RetainedStdRun {
                    report,
                    states: Vec::new(),
                })
            }
        })();
        let release = self.kernel_resources.release(reservation);
        let run = result?;
        release?;
        let report = &run.report;
        reporting::write_terminal(output, &fragment, report)?;
        if let (Some(first), Some(last)) = (report.receipts.first(), report.receipts.last()) {
            writeln!(
                output,
                "receipts {} first=({}, {}) last=({}, {})",
                report.receipts.len(),
                first.sequence,
                first.level,
                last.sequence,
                last.level
            )
            .map_err(|error| error.to_string())?;
        } else {
            writeln!(output, "receipts 0").map_err(|error| error.to_string())?;
        }
        Ok(run)
    }
}

#[cfg(test)]
mod scalar_tape_control_tests;

#[cfg(test)]
#[path = "installed_std/pure_expression_back/scalar_tape_fixture.rs"]
pub(crate) mod scalar_tape_fixture;
