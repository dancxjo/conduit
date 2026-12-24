//! Explicit owner-issued affine Todo action grant. No local control token,
//! MCP method or caller-supplied action name can create this grant.
use super::{local_carrier_witness::AttachedLocalRoute, Owner};
use conduit_core::HostAdvertisement;
use conduit_face::{Face, FaceAction, LocalOwnerMaskRouteSeal, MaskShow, UTF8_TEXT_VALUE_KIND};
use std::{
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

#[allow(dead_code)] // Private owner-selected checkpoint; issuance UI is intentionally absent.
pub(crate) struct SelectedMcpActionGrant {
    stream: UnixStream,
    face: Face,
    action: FaceAction,
    prior_host: HostAdvertisement,
    workload_revision: u64,
    expires: Instant,
}

#[allow(dead_code)]
impl SelectedMcpActionGrant {
    /// The grant owns its actual selected connection; its consumer cannot
    /// substitute another session's stream.
    pub(crate) fn clone_selected_stream(&self) -> Result<UnixStream, String> {
        self.stream
            .try_clone()
            .map_err(|_| "MCP selected grant stream unavailable".into())
    }
    pub(crate) fn face(&self) -> &Face {
        &self.face
    }
    pub(crate) fn action(&self) -> &FaceAction {
        &self.action
    }
    pub(crate) fn validate(&self, owner: &Owner, attached: bool) -> Result<(), String> {
        if Instant::now() >= self.expires {
            return Err("MCP action grant expired".into());
        }
        if owner.host.is_playing()
            || !owner.has_verified_todo()
            || owner.session.evidence().body.workload_revision != self.workload_revision
            || owner.local_face_snapshot()? != self.face
        {
            return Err("MCP action grant stale owner Face".into());
        }
        let host = owner.host.advertisement();
        if attached {
            if host.host_id != self.prior_host.host_id
                || host.boot_id != self.prior_host.boot_id
                || self.prior_host.offer_generation.0.checked_add(1)
                    != Some(host.offer_generation.0)
                || !owner.host.mcp_action_attachment_is_live()?
            {
                return Err("MCP action grant stale provider".into());
            }
        } else if host != &self.prior_host {
            return Err("MCP action grant stale owner Host".into());
        }
        Ok(())
    }
}

#[allow(dead_code)]
impl Owner {
    /// Trusted owner selection of the single available action on this exact
    /// verified, resting Todo Face. Not callable from generic control ingress.
    pub(crate) fn select_mcp_todo_add_grant(
        &self,
        stream: UnixStream,
    ) -> Result<SelectedMcpActionGrant, String> {
        if self.host.is_playing()
            || !self.has_verified_todo()
            || self.attached_local_route.is_some()
        {
            return Err("MCP action grant requires an idle verified Todo owner".into());
        }
        let face = self.local_face_snapshot()?;
        let mut matching = face
            .actions
            .iter()
            .filter(|action| action.identity == "todo.add");
        let action = matching.next().ok_or("MCP selected Todo action absent")?;
        if matching.next().is_some()
            || !action.availability.is_available()
            || action.intent != "todo/add@1"
            || action.target != "todo/list"
            || action.arguments.len() != 1
            || action.arguments[0].name != "text"
            || action.arguments[0].contract
                != conduit_face::FaceActionArgument::text(
                    "text".into(),
                    "Item text".into(),
                    1,
                    conduit_todo_plot::MAX_TODO_TEXT_BYTES as u32,
                )
                .map_err(|_| "MCP action text contract invalid")?
                .contract
            || action.arguments[0].contract.value_kind.as_str() != UTF8_TEXT_VALUE_KIND
        {
            return Err("MCP selected Todo action unavailable or differs".into());
        }
        let action = action.clone();
        Ok(SelectedMcpActionGrant {
            stream,
            face,
            action,
            prior_host: self.host.advertisement().clone(),
            workload_revision: self.session.evidence().body.workload_revision,
            expires: Instant::now() + Duration::from_secs(10),
        })
    }

    pub(crate) fn seal_attached_mcp_action_route(
        &self,
        grant: &SelectedMcpActionGrant,
    ) -> Result<LocalOwnerMaskRouteSeal, String> {
        grant.validate(self, true)?;
        LocalOwnerMaskRouteSeal::seal_lulled(
            &self.session,
            grant.face(),
            self.host.advertisement(),
            &self.host.prepare_mcp_action_mask_plan()?,
        )
        .map_err(|e| format!("seal MCP action route: {e:?}"))
    }
    pub(crate) fn acknowledge_attached_mcp_action_show(
        &mut self,
        grant: &SelectedMcpActionGrant,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        grant.validate(self, true)?;
        seal.validate_available_show(&self.session, grant.face(), self.host.advertisement(), show)
            .map_err(|e| format!("MCP action Show stale: {e:?}"))?;
        if show.show.target_subject != "mcp/action"
            || show.show.presenter_implementation_id.as_str() != "face/renderer-mcp-action@1"
        {
            return Err("MCP action Show differs from selected carrier".into());
        }
        let witness =
            AttachedLocalRoute::mcp_action(&self.host, &self.session, grant.face(), seal)?;
        self.acknowledge_attached_local_show(grant.face(), seal, show, witness, true)
    }
    pub(crate) fn current_mcp_action_show(
        &self,
        grant: &SelectedMcpActionGrant,
        seal: &LocalOwnerMaskRouteSeal,
        show: &MaskShow,
    ) -> Result<(), String> {
        grant.validate(self, true)?;
        let witness = self
            .attached_local_route
            .as_ref()
            .ok_or("MCP action owner route unavailable")?;
        if !witness.matches_mcp_action(seal)
            || witness.current(&self.host, &self.session, grant.face())? != Some(seal)
            || !self.face_wardrobe.as_ref().is_some_and(|wardrobe| {
                wardrobe.is_acknowledged_selected_show(&seal.route_plan_id, show)
            })
        {
            return Err("MCP action owner Show no longer selected".into());
        }
        seal.validate_available_show(&self.session, grant.face(), self.host.advertisement(), show)
            .map_err(|e| format!("MCP action Show stale: {e:?}"))
    }
    pub(crate) fn forget_attached_mcp_action_show(&mut self, seal: &LocalOwnerMaskRouteSeal) {
        if self
            .attached_local_route
            .as_ref()
            .is_some_and(|route| route.matches_mcp_action(seal))
        {
            self.attached_local_route = None;
        }
        if let Some(wardrobe) = &mut self.face_wardrobe {
            wardrobe.forget_show_for(&seal.route_plan_id);
        }
    }
}

#[cfg(test)]
#[test]
fn grant_expired_or_wrong_exact_owner_basis_refuses_before_exposure() {
    let (owner, root) = super::published_todo_test_fixture();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let expired = owner.select_mcp_todo_add_grant(stream).unwrap();
    // Actual finite grant expires while no service receives the connection.
    std::thread::sleep(
        expired.expires.saturating_duration_since(Instant::now()) + Duration::from_millis(5),
    );
    assert_eq!(
        expired.validate(&owner, false).unwrap_err(),
        "MCP action grant expired"
    );
    for fault in ["host", "boot", "face-revision", "body-revision"] {
        let (stream, _peer) = UnixStream::pair().unwrap();
        let mut grant = owner.select_mcp_todo_add_grant(stream).unwrap();
        match fault {
            "host" => grant.prior_host.host_id = "host/other".into(),
            "boot" => grant.prior_host.boot_id = "boot/other".into(),
            "face-revision" => grant.face.revision += 1,
            "body-revision" => grant.workload_revision += 1,
            _ => unreachable!(),
        }
        assert!(grant.validate(&owner, false).is_err(), "{fault}");
    }
    let (other, other_root) = super::published_todo_test_fixture();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let grant = owner.select_mcp_todo_add_grant(stream).unwrap();
    assert!(grant.validate(&other, false).is_err());
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(other_root).unwrap();
}
