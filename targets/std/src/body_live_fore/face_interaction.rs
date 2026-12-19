//! One staging slot for the exact local resident interaction Fore.
use super::*;

impl BodyLiveForeQueue {
    /// Prepare the sealed Fore for an acknowledged Show producer. The caller
    /// binds the owner placement and funds this slot before starting the Play.
    pub fn for_face_interaction_plan(
        plan: &Plan,
        owner: &conduit_core::PlacementId,
        control: RunControl,
        maximum_items: u16,
    ) -> Result<Self, String> {
        let [fragment] = plan.fragments.as_slice() else {
            return Err("FaceInteraction ingress requires one local fragment".into());
        };
        let mut inputs = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input);
        let (Some(port), None) = (inputs.next(), inputs.next()) else {
            return Err("FaceInteraction ingress requires one exact input Fore".into());
        };
        Self::for_resident_face_interaction_plan(plan, owner, port, control, maximum_items)
    }

    /// Fund one explicit interaction Fore in a resident Plan with other inputs.
    pub(crate) fn for_resident_face_interaction_plan(
        plan: &Plan,
        owner: &conduit_core::PlacementId,
        port: &PlannedForePort,
        control: RunControl,
        maximum_items: u16,
    ) -> Result<Self, String> {
        if port.gear_port_id.as_str() != "interaction"
            || &port.placement_id != owner
            || port.item_capacity != 1
            || port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND
            || port.byte_capacity as usize != conduit_face::MAX_FACE_INTERACTION_BYTES
        {
            return Err("FaceInteraction ingress differs from the sealed local owner Fore".into());
        }
        Self::for_resident_flow_plan(plan, port, control, maximum_items)
    }

    /// The owner supplies its current Face and Show and the selected interaction
    /// queue. Commit ledger custody before the queue can expose the interaction.
    pub fn submit_face_interaction(
        &self,
        ledger: &mut conduit_face::FaceInteractionLedger,
        face: &conduit_face::Face,
        show: &conduit_face::MaskShow,
        interaction: conduit_face::FaceInteraction,
    ) -> Result<BodyLiveForeAdmission, String> {
        if self.port.value_kind.as_str() != conduit_face::FACE_INTERACTION_VALUE_KIND {
            return Err("FaceInteraction requires its selected live Fore kind".into());
        }
        interaction
            .validate_against(face, show)
            .map_err(|refusal| format!("live Fore FaceInteraction: {refusal:?}"))?;
        match ledger.check_admit(&interaction) {
            Ok(()) => {}
            Err(conduit_face::FaceInteractionRefusal::QueuePressure) => {
                return Ok(BodyLiveForeAdmission::Full);
            }
            Err(refusal) => return Err(format!("live Fore FaceInteraction ledger: {refusal:?}")),
        }
        self.submit_with_admission(&interaction.encode(), || {
            ledger
                .admit(interaction)
                .map_err(|refusal| format!("live Fore FaceInteraction ledger: {refusal:?}"))
        })
    }
}

#[cfg(test)]
mod tests;
