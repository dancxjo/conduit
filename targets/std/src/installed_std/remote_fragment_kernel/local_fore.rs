//! The coordinating Host's local boundary on a split Plot.
use super::InstalledRemoteFragment;
use conduit_core::{ConnectionTrack, PortDirection, PortId};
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
        let planned = local_output(&self.lowered.fore_ports, port, track)?;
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
        Ok(true)
    }

    pub fn local_fore_terminal(
        &self,
        port: &PortId,
        track: ConnectionTrack,
    ) -> Result<Option<RemoteTerminalDisposition>, String> {
        let planned = local_output(&self.lowered.fore_ports, port, track)?;
        self.scheduler
            .remote_egress_terminal_disposition(planned.endpoint, planned.cord)
            .map_err(|error| format!("local fragment Fore terminal: {error:?}"))
    }
}

fn local_output<'a>(
    ports: &'a [LoweredForePort],
    port: &PortId,
    track: ConnectionTrack,
) -> Result<&'a LoweredForePort, String> {
    let mut selected = ports.iter().filter(|planned| {
        planned.front_port_id == *port
            && planned.track == track
            && planned.direction == PortDirection::Output
            && planned.selected_line.is_none()
    });
    match (selected.next(), selected.next()) {
        (Some(planned), None) => Ok(planned),
        _ => Err("local output Fore has no exact selected fragment port".into()),
    }
}
