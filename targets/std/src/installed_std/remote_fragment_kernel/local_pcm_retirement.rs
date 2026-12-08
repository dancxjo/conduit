//! Bounded admission and evidence retention for a checked local PCM Fore.
use super::*;
use conduit_core::{ConnectionTrack, PortDirection};
use conduit_kernel::{scheduler::SchedulerError, SignError};
use conduit_plan_lowering::lowering::LoweredForePort;

impl InstalledRemoteFragment {
    /// Admit a validated PCM block through the exact local Fore. Reclaim only
    /// settled admissions and only when their Sign storage fills.
    pub fn admit_rolling_local_pcm_fore(
        &mut self,
        port: &str,
        sequence: u64,
        bytes: &[u8],
    ) -> Result<RemoteIngressOutcome, String> {
        let fore = self.exact_local_pcm_fore(port)?;
        fore.validate_value(bytes)
            .map_err(|error| format!("validate local PCM: {error:?}"))?;
        let (endpoint, cord) = (fore.endpoint, fore.cord);
        let result = self
            .scheduler
            .admit_remote_input(endpoint, cord, sequence, bytes);
        let result = match result {
            Err(SchedulerError::Sign(
                SignError::ItemCapacityExceeded
                | SignError::ByteCapacityExceeded
                | SignError::RemoteItemCapacityExceeded
                | SignError::RemoteByteCapacityExceeded,
            )) if self.retire_settled_local_pcm_fore(port)? > 0 => self
                .scheduler
                .admit_remote_input(endpoint, cord, sequence, bytes),
            result => result,
        };
        result.map_err(|error| format!("admit local PCM: {error:?}"))
    }

    pub fn close_rolling_local_pcm_fore(&mut self, port: &str) -> Result<(), String> {
        let fore = self.exact_local_pcm_fore(port)?;
        if fore.temporal != (conduit_core::PortTemporal::Flow { closes: true }) {
            return Err("local PCM Fore is not a closing Flow".into());
        }
        let (endpoint, cord) = (fore.endpoint, fore.cord);
        self.retire_settled_local_pcm_fore(port)?;
        self.scheduler
            .close_remote_input(endpoint, cord)
            .map_err(|error| format!("close local PCM Fore: {error:?}"))
    }

    pub fn retire_settled_local_pcm_fore(&mut self, port: &str) -> Result<u16, String> {
        let fore = self.exact_local_pcm_fore(port)?;
        let (endpoint, cord) = (fore.endpoint, fore.cord);
        self.scheduler
            .retire_settled_local_ingress(endpoint, cord)
            .map_err(|error| format!("retire local PCM ingress: {error:?}"))
    }

    fn exact_local_pcm_fore(&self, port: &str) -> Result<&LoweredForePort, String> {
        let mut bindings = self.lowered.fore_ports.iter().filter(|fore| {
            fore.direction == PortDirection::Input
                && fore.track == ConnectionTrack::Payload
                && fore.front_port_id.as_str() == port
        });
        let fore = bindings.next().ok_or("local PCM Fore absent")?;
        if bindings.next().is_some()
            || fore.selected_line.is_some()
            || fore.value_kind.as_str() != conduit_audio::AUDIO_PCM_INFO_ID
        {
            return Err("rolling admission requires one exact local PCM Fore".into());
        }
        Ok(fore)
    }
}
