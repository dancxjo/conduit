//! Permanent revocation is distinct from observing carrier loss.
use super::{state, Owner};
use crate::durable_host::member_review::release::Withdrawal;
use conduit_body::{BodyState, MembershipState};
use std::path::Path;

impl Owner {
    pub(crate) fn withdraw_member(
        &mut self,
        root: &Path,
        request: &Withdrawal,
        uncertain: &mut bool,
    ) -> Result<(bool, u64), String> {
        self.require_workset_recovered()?;
        let evidence = self.session.evidence();
        let authority = self.host.advertisement();
        let unsettled = [
            "body/owner-transaction.json",
            "body/admission-transaction.json",
        ]
        .iter()
        .any(|p| !matches!(root.join(p).symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound));
        if self.host.is_playing()
            || !self.host.member_resources_idle()
            || self.session.realization().is_some()
            || evidence.body.state != BodyState::Lulled
            || self.execution_persistence_pending
            || self.pending_browser.is_some()
            || self.pending_native_mask.is_some()
            || self.member_carrier.as_ref().is_some_and(|c| c.unsettled())
            || self.attached_local_route.is_some()
            || self.residence.is_some()
            || self
                .prepared_admission_route
                .as_ref()
                .is_some_and(|r| r.is_live())
            || self
                .pending_member_return
                .as_ref()
                .is_some_and(|p| p.unsettled())
            || unsettled
        {
            return Err("member-revoke-owner-custody-retained".into());
        }
        let manager = self
            .admissions
            .as_ref()
            .ok_or("member-revoke-missing-admission")?;
        let c = &request.credential;
        let m = &evidence.membership;
        let part = m
            .parts
            .iter()
            .find(|p| p.part_id == c.part_id)
            .ok_or("member-revoke-unknown-part")?;
        let revision = m.revision.0;
        let fingerprint = manager
            .retirement_fingerprint(c)
            .map_err(|_| "member-revoke-stale-credential")?;
        request.check(
            &authority.host_id,
            &evidence.body_id,
            fingerprint,
            part,
            revision,
        )?;
        if part.state == MembershipState::Revoked {
            return Ok((true, revision));
        }
        let mut next = self.session.clone();
        next.revoke_invited_member(
            manager,
            c,
            m.revision,
            &authority.host_id,
            &authority.boot_id,
        )
        .map_err(|e| format!("member-revoke: {e:?}"))?;
        if !request.commit {
            return Ok((false, revision));
        }
        // Once publication begins a failed write may have left a recoverable
        // transaction. Never serve the older in-memory session in that case.
        *uncertain = true;
        state::retain_session(
            root,
            &mut next,
            self.last_execution.as_ref(),
            Some(manager),
            None,
            None,
        )?;
        self.session = next;
        self.pending_member_return = None;
        self.invited_mask_offers.remove(&c.host_id);
        *uncertain = false;
        Ok((true, self.session.evidence().membership.revision.0))
    }
}
