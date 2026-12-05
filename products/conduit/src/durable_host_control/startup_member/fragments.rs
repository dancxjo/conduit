//! Authenticated custody of the complete local assignment before global start.
use super::*;
use conduit_std_host::body_execution::STARTUP_MEMBER_MAXIMUM_CHIME_RECEIPTS;

impl MemberRun {
    pub(super) fn prepare_fragments(
        &mut self,
        host: &mut StdHost,
        root: &Path,
        wake: Box<Wake>,
        plan: Box<BodyPlan>,
        global_play: BodyPlayIdentity,
    ) -> Result<Reply, String> {
        if self.has_preparation() {
            return Err("startup preparation is single attempt".into());
        }
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        if global_play != authenticated.global_play
            || plan.plan_id != authenticated.plan_id
            || wake.wake_id != authenticated.wake_id
            || wake.body_id != self.session.member.body_id
            || plan.body_id != self.session.member.body_id
        {
            return Err("fragment preparation differs from authenticated Body Play".into());
        }
        let actual = host.advertisement();
        authentication::validate_current(&self.session, authenticated, actual, root)?;
        let local_fragments = plan
            .plots
            .iter()
            .map(|plot| &plot.plan)
            .chain(
                plan.mask_topologies
                    .iter()
                    .flat_map(|topology| &topology.chains)
                    .map(|chain| &chain.plan),
            )
            .flat_map(|plot| &plot.fragments)
            .filter(|fragment| fragment.host_id == actual.host_id)
            .count();
        if local_fragments > STARTUP_MEMBER_MAXIMUM_CHIME_RECEIPTS {
            return Err("member fragment receipt exceeds the existing startup reply bound".into());
        }
        // Installed clock admission is independent of the owner's request.
        let prepared = host.prepare_member_fragments(
            &wake,
            &plan,
            &global_play,
            None,
            &mut conduit_std_host::ThreadTimer,
        )?;
        let receipt = Box::new(prepared.receipt().clone());
        self.scope = Some((wake, plan, global_play));
        self.fragments = Some(prepared);
        Ok(Reply::FragmentsPrepared { receipt })
    }

    pub(super) fn commit_fragments(
        &mut self,
        host: &StdHost,
        root: &Path,
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
        biography: &BodyBiographyEvidence,
    ) -> Result<Reply, String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_current(&self.session, authenticated, host.advertisement(), root)?;
        let committed = self.committed_startup(biography)?;
        let (_, plan, _) = self.scope.as_ref().ok_or("startup scope is absent")?;
        let prepared = self
            .fragments
            .as_mut()
            .ok_or("startup fragment preparation is absent")?;
        if prepared.receipt() != receipt.as_ref() {
            return Err("startup commit differs from actual fragment preparation".into());
        }
        self.active_fragments =
            host.commit_member_fragment_preparation(prepared, plan, &committed)?;
        self.fragments.take();
        self.scope.take();
        Ok(Reply::FragmentsCommitted { receipt })
    }

    pub(super) fn abort_fragments(
        &mut self,
        host: &mut StdHost,
        global_play: &BodyPlayIdentity,
    ) -> Result<(), String> {
        let prepared = self
            .fragments
            .as_mut()
            .ok_or("startup fragment preparation is absent")?;
        if &prepared.receipt().global_play != global_play {
            return Err("abort belongs to a different member fragment preparation".into());
        }
        host.release_member_fragment_preparation(prepared)
    }
}
