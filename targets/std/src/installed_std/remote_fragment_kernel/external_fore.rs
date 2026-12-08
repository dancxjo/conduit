//! Local I/O on exact Fore Cords of an already admitted fragment.
use super::{InstalledRemoteFragment, MAX_CORDS};
use crate::ExternalForeDelivery;
use conduit_core::{ConnectionTrack, PortDirection, PortTemporal};
use conduit_kernel::{scheduler::RemoteIngressOutcome, CordEndpoint, CordId, RemoteEndpointId};

impl InstalledRemoteFragment {
    pub fn admit_external_fore(
        &mut self,
        port: &str,
        track: ConnectionTrack,
        sequence: u64,
        bytes: &[u8],
    ) -> Result<RemoteIngressOutcome, String> {
        let mut targets = [(RemoteEndpointId(0), CordId(0)); MAX_CORDS];
        let mut count = 0;
        for fore in self.external_fore_bindings(port, track, PortDirection::Input) {
            if fore.selected_line.is_some() {
                return Err("external Fore input requires its selected Line".into());
            }
            fore.validate_value(bytes)
                .map_err(|error| format!("external Fore value: {error:?}"))?;
            targets[count] = (fore.endpoint, fore.cord);
            count += 1;
        }
        if count == 0 {
            return Err("external Fore input has no local binding".into());
        }
        self.scheduler
            .admit_remote_input_fanout(&targets[..count], sequence, bytes)
            .map_err(|error| format!("admit external Fore: {error:?}"))
    }

    pub fn close_external_fore(
        &mut self,
        port: &str,
        track: ConnectionTrack,
    ) -> Result<(), String> {
        let mut targets = [(RemoteEndpointId(0), CordId(0)); MAX_CORDS];
        let mut count = 0;
        for fore in self.external_fore_bindings(port, track, PortDirection::Input) {
            if fore.selected_line.is_some() {
                return Err("external Fore input requires its selected Line".into());
            }
            if fore.temporal != (PortTemporal::Flow { closes: true }) {
                return Err("external Fore input is not a closing Flow".into());
            }
            targets[count] = (fore.endpoint, fore.cord);
            count += 1;
        }
        if count == 0 {
            return Err("external Fore input has no local binding".into());
        }
        for &(endpoint, cord) in &targets[..count] {
            self.scheduler
                .close_remote_input(endpoint, cord)
                .map_err(|error| format!("close external Fore: {error:?}"))?;
        }
        Ok(())
    }

    pub fn take_external_fore(
        &mut self,
        port: &str,
        track: ConnectionTrack,
    ) -> Result<Option<ExternalForeDelivery>, String> {
        let (endpoint, cord, front, kind) = {
            let mut bindings = self.external_fore_bindings(port, track, PortDirection::Output);
            let binding = bindings
                .next()
                .ok_or("external Fore output has no local binding")?;
            if binding.selected_line.is_some() {
                return Err("external Fore output requires its selected Line".into());
            }
            if bindings.next().is_some() {
                return Err("external Fore output has multiple local bindings".into());
            }
            (
                binding.endpoint,
                binding.cord,
                binding.front_port_id.clone(),
                binding.value_kind.clone(),
            )
        };
        let is_standing_capture = kind.as_str() == conduit_audio::AUDIO_PCM_INFO_ID
            && matches!(
                super::exact_cord(&self.lowered, cord)?.source,
                CordEndpoint::Local { node, .. } if self.lowered.host_calls.iter().any(|call| {
                    call.node == node && call.contract_id.as_str() == conduit_std_offers::MICROPHONE_PCM_OPERATION
                })
            );
        if is_standing_capture {
            self.scheduler
                .retire_settled_local_egress(endpoint, cord)
                .map_err(|error| format!("retire delivered local PCM: {error:?}"))?;
        }
        let Some(offer) = self
            .scheduler
            .remote_egress_offer(endpoint, cord)
            .map_err(|error| format!("offer external Fore: {error:?}"))?
        else {
            return Ok(None);
        };
        let bytes = self
            .scheduler
            .host_value(offer.value)
            .map_err(|error| format!("read external Fore: {error:?}"))?
            .to_vec();
        self.scheduler
            .remote_egress_accept(endpoint, cord, offer.sequence)
            .map_err(|error| format!("accept external Fore: {error:?}"))?;
        self.scheduler
            .remote_egress_delivered(endpoint, cord, offer.sequence)
            .map_err(|error| format!("deliver external Fore: {error:?}"))?;
        Ok(Some(ExternalForeDelivery::new(
            front,
            track,
            kind,
            offer.sequence,
            bytes,
        )))
    }

    fn external_fore_bindings<'a>(
        &'a self,
        port: &'a str,
        track: ConnectionTrack,
        direction: PortDirection,
    ) -> impl Iterator<Item = &'a conduit_plan_lowering::lowering::LoweredForePort> + 'a {
        self.lowered.fore_ports.iter().filter(move |binding| {
            binding.front_port_id.as_str() == port
                && binding.track == track
                && binding.direction == direction
        })
    }
}
