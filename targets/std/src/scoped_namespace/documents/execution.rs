//! Check the selected List and its complete Fore capacity before dispatch.
use super::*;
use crate::{ExternalForeInput, ExternalForeOutputAdapter, RunControl, StdRunReport, ThreadTimer};

impl InstalledListing {
    /// Execute one listing through the existing checked Fore and selected Source worker.
    pub fn run_checked(
        &self,
        host: &mut StdHost,
        plan: &Plan,
        sink: &mut dyn ExternalForeOutputAdapter,
        control: &RunControl,
    ) -> Result<StdRunReport, ListError> {
        let grant = host
            .native_source_planning_grant()
            .filter(|grant| grant.grant_id == self.grant_id)
            .ok_or(ListError::Unavailable)?;
        let [fragment] = plan.fragments.as_slice() else {
            return Err(ListError::InvalidPlan);
        };
        let [gear] = fragment.placements.as_slice() else {
            return Err(ListError::InvalidPlan);
        };
        if !verify_plan(plan)
            || fragment.host_id != grant.host_id
            || fragment.boot_id != grant.boot_id
            || gear.kind_id.as_str() != KIND
            || gear.capability_id != grant.capability_id
            || !matches!(gear.authority.as_slice(), [binding] if binding.grant_id == self.grant_id)
            || !fragment.connections.is_empty()
            || fragment.fore_ports.len() != 2
            || self.request.len() != self.input_bytes as usize
        {
            return Err(ListError::InvalidPlan);
        }
        for (direction, id, size) in [
            (PortDirection::Input, "request", self.input_bytes),
            (PortDirection::Output, "listing", self.output_bytes),
        ] {
            let port = fragment
                .fore_ports
                .iter()
                .find(|port| {
                    port.direction == direction
                        && port.track == ConnectionTrack::Payload
                        && port.front_port_id.as_str() == id
                        && port.gear_port_id.as_str() == id
                        && port.placement_id == gear.placement_id
                        && port.selected_line.is_none()
                })
                .ok_or(ListError::InvalidPlan)?;
            if port.item_capacity == 0 || port.byte_capacity < size {
                return Err(ListError::Pressure);
            }
        }
        host.run_external_plot_controlled_to(
            fragment.clone(),
            &[ExternalForeInput {
                front_port_id: "request".into(),
                track: ConnectionTrack::Payload,
                bytes: self.request.to_vec(),
            }],
            sink,
            &mut std::io::sink(),
            &mut ThreadTimer,
            control,
        )
        .map_err(ListError::Runtime)
    }
}
