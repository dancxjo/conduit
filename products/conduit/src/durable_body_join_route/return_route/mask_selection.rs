//! Preserve the explicitly selected presentation through each finite return.
use super::{Grant, MaskSelection};
use conduit_core::HostAdvertisement;
use conduit_face::{Face, FaceBasis, FaceContentId, RemoteOwnerMaskRouteSeal};
use conduit_std_host::secure_websocket::SecureWebSocketListener;
use std::path::Path;

impl Grant {
    pub(in super::super) fn seal_snapshot_route(
        &self,
        listener: &SecureWebSocketListener,
        state_dir: &Path,
        snapshot: &Face,
        sequence: u8,
    ) -> Result<RemoteOwnerMaskRouteSeal, String> {
        let (_, offer) = crate::durable_host_control::local_face_snapshot(state_dir)?;
        let route = self.seal_mask_route(listener, state_dir, &offer, sequence)?;
        // The owner can publish a new Face while the route is being sealed.
        validate_snapshot_basis(
            snapshot,
            &route.face_id,
            route.face_revision,
            &route.face_basis,
        )?;
        Ok(route)
    }

    fn seal_mask_route(
        &self,
        listener: &SecureWebSocketListener,
        state_dir: &Path,
        owner: &HostAdvertisement,
        sequence: u8,
    ) -> Result<RemoteOwnerMaskRouteSeal, String> {
        let binding = super::super::native_lines::binding_reference(
            listener,
            &self.binding_reference(sequence),
        );
        if let Some(selection) = &self.spoken_selection {
            let (face, show, _) =
                super::super::native_lines::offer_terminal(owner, &self.member, &binding);
            return crate::durable_host_control::select_native_mask_route(
                state_dir,
                self.member.clone(),
                face,
                show,
                None,
                Some(selection.clone()),
                self.expires_at_millis,
            );
        }
        let (face, show, interaction) = match self.mask {
            MaskSelection::Native => {
                let (face, show) =
                    super::super::native_lines::offer_pair(owner, &self.member, &binding);
                (face, show, None)
            }
            MaskSelection::Terminal => {
                let (face, show, interaction) =
                    super::super::native_lines::offer_terminal(owner, &self.member, &binding);
                (face, show, Some(interaction))
            }
        };
        crate::durable_host_control::select_native_mask_route(
            state_dir,
            self.member.clone(),
            face,
            show,
            interaction,
            None,
            self.expires_at_millis,
        )
    }
}

fn validate_snapshot_basis(
    snapshot: &Face,
    identity: &FaceContentId,
    revision: u64,
    basis: &FaceBasis,
) -> Result<(), String> {
    if identity != &snapshot.identity || revision != snapshot.revision || basis != &snapshot.basis {
        return Err("face-route-basis-changed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_route_refuses_a_different_face_identity_revision_or_basis() {
        let face: Face = serde_json::from_value(serde_json::json!({
            "schema": "conduit.face@1", "identity": "face/clock", "revision": 7,
            "basis": { "sign_ids": [] },
            "subjects": [], "relationships": [], "composition": [],
            "properties": [], "text": [], "disclosures": [], "actions": []
        }))
        .unwrap();
        let other_id = serde_json::from_value(serde_json::json!("face/other")).unwrap();
        let mut next_basis = face.basis.clone();
        next_basis.sign_ids.push("sign/clock/new".into());
        assert!(validate_snapshot_basis(&face, &face.identity, 7, &face.basis).is_ok());
        for (id, revision, basis) in [
            (&other_id, 7, &face.basis),
            (&face.identity, 8, &face.basis),
            (&face.identity, 7, &next_basis),
        ] {
            assert_eq!(
                validate_snapshot_basis(&face, id, revision, basis).unwrap_err(),
                "face-route-basis-changed"
            );
        }
    }
}
