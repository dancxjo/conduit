use super::{
    DirectArtifactAcknowledgedSpokenShow, Face, ManifestationLifecycle, MaskShow,
    SpokenMaskArtifactReceipt, SpokenMaskShowError, MAX_SPOKEN_MASK_ARTIFACT_IDENTITY_BYTES,
    SPOKEN_ARTIFACT_KIND,
};

impl DirectArtifactAcknowledgedSpokenShow {
    pub fn validate(&self, face: &Face) -> Result<(), SpokenMaskShowError> {
        self.artifact.validate_for(&self.show)?;
        self.validate_face(face)
    }

    /// Verify an artifact produced by a distinct, already admitted fragment Play.
    pub fn validate_with_artifact_play(
        &self,
        face: &Face,
        artifact_play: &conduit_core::ActivePlayIdentity,
    ) -> Result<(), SpokenMaskShowError> {
        self.artifact.validate_identity()?;
        if !artifact_play.has_canonical_id()
            || self.artifact.plan_id != artifact_play.plan_id
            || self.artifact.plan_id != self.show.planned_mask.plan.plan_id
            || self.artifact.active_play_id != artifact_play.active_play_id
            || !self
                .show
                .planned_mask
                .plan
                .fragments
                .iter()
                .any(|fragment| {
                    fragment.host_id == artifact_play.host_id
                        && fragment.boot_id == artifact_play.boot_id
                        && fragment.placements.iter().any(|placement| {
                            placement.placement_id == self.artifact.placement_id
                                && placement.kind_id.as_str() == SPOKEN_ARTIFACT_KIND
                        })
                })
        {
            return Err(SpokenMaskShowError::StalePlan);
        }
        self.validate_face(face)
    }

    fn validate_face(&self, face: &Face) -> Result<(), SpokenMaskShowError> {
        if let Some(template) = &self.checked_template {
            template
                .validate(face)
                .map_err(|_| SpokenMaskShowError::InvalidCheckedTemplate)?;
        }
        if self.show.show.lifecycle != ManifestationLifecycle::Available {
            return Err(SpokenMaskShowError::NotAvailable);
        }
        self.show
            .validate(face)
            .map_err(SpokenMaskShowError::InvalidShow)
    }
}

impl SpokenMaskArtifactReceipt {
    fn validate_identity(&self) -> Result<(), SpokenMaskShowError> {
        if self.artifact_identity.is_empty()
            || self.artifact_identity.len() > MAX_SPOKEN_MASK_ARTIFACT_IDENTITY_BYTES
            || self
                .artifact_locator
                .as_ref()
                .is_some_and(|locator| locator.is_empty() || locator.len() > 4096)
            || self.content_sha256.len() != 64
            || !self
                .content_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(SpokenMaskShowError::InvalidArtifactIdentity);
        }
        if self.pcm_bytes == 0 || self.frames == 0 || self.blocks == 0 {
            return Err(SpokenMaskShowError::EmptyArtifact);
        }
        Ok(())
    }

    pub(super) fn validate_for(&self, show: &MaskShow) -> Result<(), SpokenMaskShowError> {
        self.validate_identity()?;
        if self.plan_id != show.planned_mask.plan.plan_id
            || self.active_play_id != show.show.active_play_id
            || !show
                .planned_mask
                .plan
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.placements)
                .any(|placement| {
                    placement.placement_id == self.placement_id
                        && placement.kind_id.as_str() == SPOKEN_ARTIFACT_KIND
                })
        {
            return Err(SpokenMaskShowError::StalePlan);
        }
        Ok(())
    }
}
