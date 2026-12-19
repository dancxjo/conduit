//! The coordinating Host's local boundary on a split Plot.
use super::InstalledRemoteFragment;
use conduit_core::{ConnectionTrack, PortDirection, PortId, PortTemporal};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_kernel::RemoteTerminalDisposition;
use conduit_plan_lowering::lowering::LoweredForePort;

impl InstalledRemoteFragment {
    /// Offer one validated item from the exact local Fore. A consumer that
    /// returns false leaves the original item on its Cord under pressure.
    pub fn deliver_local_fore(
        &mut self,
        port: &PortId,
        track: ConnectionTrack,
        consume: impl FnOnce(&LoweredForePort, u64, &[u8]) -> bool,
    ) -> Result<bool, String> {
        let planned = local_port(&self.lowered.fore_ports, port, PortDirection::Output, track)?;
        let Some(offer) = self
            .scheduler
            .remote_egress_offer(planned.endpoint, planned.cord)
            .map_err(|error| format!("local fragment Fore offer: {error:?}"))?
        else {
            return Ok(false);
        };
        let bytes = self
            .scheduler
            .host_value(offer.value)
            .map_err(|error| format!("local fragment Fore value: {error:?}"))?;
        planned
            .validate_value(bytes)
            .map_err(|error| format!("local fragment Fore contract: {error:?}"))?;
        if !consume(planned, offer.sequence, bytes) {
            return Ok(false);
        }
        self.scheduler
            .remote_egress_accept(planned.endpoint, planned.cord, offer.sequence)
            .map_err(|error| format!("local fragment Fore acceptance: {error:?}"))?;
        self.scheduler
            .remote_egress_delivered(planned.endpoint, planned.cord, offer.sequence)
            .map_err(|error| format!("local fragment Fore delivery: {error:?}"))?;
        self.scheduler
            .retire_confirmed_egress_signs(planned.endpoint, planned.cord, offer.sequence)
            .map_err(|error| format!("retire local fragment Fore delivery Signs: {error:?}"))?;
        Ok(true)
    }

    pub fn local_fore_terminal(
        &self,
        port: &PortId,
        track: ConnectionTrack,
    ) -> Result<Option<RemoteTerminalDisposition>, String> {
        let planned = local_port(&self.lowered.fore_ports, port, PortDirection::Output, track)?;
        self.scheduler
            .remote_egress_terminal_disposition(planned.endpoint, planned.cord)
            .map_err(|error| format!("local fragment Fore terminal: {error:?}"))
    }
    /// The caller keeps the same sequence and value when the planned Cord
    /// reports Full. Only the kernel can accept the value into its queue.
    pub fn admit_local_fore_input(
        &mut self,
        port: &PortId,
        sequence: u64,
        bytes: &[u8],
    ) -> Result<RemoteIngressOutcome, String> {
        let planned = local_port(
            &self.lowered.fore_ports,
            port,
            PortDirection::Input,
            ConnectionTrack::Payload,
        )?;
        planned
            .validate_value(bytes)
            .map_err(|error| format!("local fragment Fore contract: {error:?}"))?;
        self.scheduler
            .retire_consumed_fore_ingress_signs(planned.endpoint, planned.cord)
            .map_err(|error| format!("retire consumed local Fore admission Signs: {error:?}"))?;
        self.scheduler
            .admit_remote_input(planned.endpoint, planned.cord, sequence, bytes)
            .map_err(|error| format!("local fragment Fore admission: {error:?}"))
    }

    pub fn close_local_fore_input(&mut self, port: &PortId) -> Result<(), String> {
        let planned = local_port(
            &self.lowered.fore_ports,
            port,
            PortDirection::Input,
            ConnectionTrack::Payload,
        )?;
        if planned.temporal != (PortTemporal::Flow { closes: true }) {
            return Err("local fragment Fore does not admit a closing Flow".into());
        }
        self.scheduler
            .close_remote_input_with_disposition(
                planned.endpoint,
                planned.cord,
                RemoteTerminalDisposition::NormalClose,
            )
            .map_err(|error| format!("close local fragment Fore: {error:?}"))
    }
}

fn local_port<'a>(
    ports: &'a [LoweredForePort],
    port: &PortId,
    direction: PortDirection,
    track: ConnectionTrack,
) -> Result<&'a LoweredForePort, String> {
    let mut selected = ports.iter().filter(|planned| {
        planned.front_port_id == *port
            && planned.track == track
            && planned.direction == direction
            && planned.selected_line.is_none()
    });
    match (selected.next(), selected.next()) {
        (Some(planned), None) => Ok(planned),
        _ => Err("local Fore has no exact selected fragment port".into()),
    }
}
