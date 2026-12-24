//! Read-only local MCP owner route. The exact current committed Todo count is
//! the only initial exposure. It is never an ambient selector or action grant.
use super::{local_carrier_witness::AttachedLocalRoute, Owner};
use conduit_face::{Face, FacePropertyValue, LocalOwnerMaskRouteSeal, MaskShow};

impl Owner {
    pub(crate) fn selected_mcp_resource_face(&self) -> Result<Face, String> {
        if self.host.is_playing() || !self.has_verified_todo() {
            return Err("MCP resource requires a lulled verified Todo owner".into());
        }
        let face = self.local_face_snapshot()?;
        let mut matching = face
            .properties
            .iter()
            .filter(|p| p.subject == "todo/list" && p.name == "remaining-count");
        if !matching
            .next()
            .is_some_and(|p| matches!(p.value, FacePropertyValue::Count(_)))
            || matching.next().is_some()
        {
            return Err("MCP selected Todo count absent or ambiguous".into());
        }
        Ok(face)
    }

    pub(crate) fn seal_attached_mcp_resource_route(
        &self,
        face: &Face,
    ) -> Result<LocalOwnerMaskRouteSeal, String> {
        if &self.selected_mcp_resource_face()? != face {
            return Err("stale selected MCP Face".into());
        }
        let planned = self.host.prepare_mcp_resource_mask_plan()?;
        LocalOwnerMaskRouteSeal::seal_lulled(
            &self.session,
            face,
            self.host.advertisement(),
            &planned,
        )
        .map_err(|error| format!("seal MCP resource route: {error:?}"))
    }

    pub(crate) fn acknowledge_attached_mcp_resource_show(
        &mut self,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        let face = self.selected_mcp_resource_face()?;
        seal.validate_available_show(&self.session, &face, self.host.advertisement(), show)
            .map_err(|error| format!("stale MCP resource route: {error:?}"))?;
        if show.show.target_subject != "mcp/resource"
            || show.show.presenter_implementation_id.as_str() != "face/renderer-mcp-resource@1"
        {
            return Err("MCP resource Show has another carrier".into());
        }
        let witness = AttachedLocalRoute::mcp_resource(&self.host, &self.session, &face, seal)?;
        self.acknowledge_attached_local_show(&face, seal, show, witness, true)
    }

    pub(crate) fn current_mcp_resource_show(
        &self,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        let face = self.selected_mcp_resource_face()?;
        let witness = self
            .attached_local_route
            .as_ref()
            .ok_or("MCP owner route unavailable")?;
        if !witness.matches_mcp_resource(seal)
            || witness.current(&self.host, &self.session, &face)? != Some(seal)
        {
            return Err("MCP owner route unavailable".into());
        }
        if !self.face_wardrobe.as_ref().is_some_and(|wardrobe| {
            wardrobe.is_acknowledged_selected_show(&seal.route_plan_id, show)
        }) {
            return Err("MCP owner Show no longer selected".into());
        }
        seal.validate_available_show(&self.session, &face, self.host.advertisement(), show)
            .map_err(|error| format!("stale MCP resource route: {error:?}"))
    }

    pub(crate) fn forget_attached_mcp_resource_show(&mut self, seal: &LocalOwnerMaskRouteSeal) {
        if self
            .attached_local_route
            .as_ref()
            .is_some_and(|witness| witness.matches_mcp_resource(seal))
        {
            self.attached_local_route = None;
        }
        if let Some(wardrobe) = &mut self.face_wardrobe {
            wardrobe.forget_show_for(&seal.route_plan_id);
        }
    }
}
