//! Live input and explicitly funded output history for one sealed fragment.
use super::*;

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
        self.run_external_plot_live(
            fragment,
            queue,
            output_adapter,
            output,
            timer,
            control,
            None,
        )
    }

    /// Fund one exact Flow output's retained history before starting a live Play.
    #[allow(clippy::too_many_arguments)]
    pub fn run_external_plot_live_with_output_to<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        queue: &BodyLiveForeQueue,
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
        maximum_output_items: u16,
    ) -> Result<StdRunReport, String> {
        let mut outputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == conduit_core::PortDirection::Output);
        let permitted = outputs.next().is_some_and(|port| {
            matches!(port.temporal, conduit_core::PortTemporal::Flow { .. })
                && port.track == conduit_core::ConnectionTrack::Payload
                && port.selected_line.is_none()
                && port.byte_capacity <= 32_768
        }) && outputs.next().is_none();
        if !permitted || !(1..=4096).contains(&maximum_output_items) {
            return Err("live output history requires one local Flow and 1 to 4096 items".into());
        }
        self.run_external_plot_live(
            fragment,
            queue,
            output_adapter,
            output,
            timer,
            control,
            Some(maximum_output_items),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_external_plot_live<W: Write, T: TimerAdapter>(
        &mut self,
        fragment: PlanFragment,
        queue: &BodyLiveForeQueue,
        output_adapter: &mut dyn ExternalForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        control: &RunControl,
        flow_output_capacity: Option<u16>,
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
                    flow_output_capacity,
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
}
