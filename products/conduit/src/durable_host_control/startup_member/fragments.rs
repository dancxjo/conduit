//! Authenticated custody of the complete local assignment before global start.
use super::*;
use conduit_std_host::body_execution::STARTUP_MEMBER_MAXIMUM_CHIME_RECEIPTS;

#[allow(dead_code)] // Carried by the native socket selection entrance.
pub(super) struct FragmentTcpCordScope<'a> {
    pub(super) source: &'a conduit_std_host::FragmentPreparationReceipt,
    pub(super) sink: &'a conduit_std_host::FragmentPreparationReceipt,
    pub(super) connection: &'a conduit_core::ConnectionId,
    pub(super) transport_binding: String,
}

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
        let mut verified_image = self.checked_drive_image;
        let (credential, owner) =
            crate::durable_host::current_joined_drive_custody(root, &mut verified_image)?;
        authentication::validate_custody(
            &self.session,
            authenticated,
            actual,
            &credential,
            &owner,
        )?;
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
        let prepared = if plan.body_time_requirement.is_some() {
            #[cfg(unix)]
            {
                super::selected_clock::prepare(
                    host,
                    root,
                    &wake,
                    &plan,
                    &global_play,
                    &self.session.member,
                    authenticated.federation.expires_at_millis,
                )?
            }
            #[cfg(not(unix))]
            return Err("installed member BodyTime selection requires a Unix Host".into());
        } else {
            host.prepare_member_fragments(
                &wake,
                &plan,
                &global_play,
                None,
                &mut conduit_std_host::ThreadTimer,
            )?
        };
        let receipt = Box::new(prepared.receipt().clone());
        self.scope = Some((wake, plan, global_play));
        self.fragments = Some(prepared);
        self.checked_drive_image = verified_image;
        Ok(Reply::FragmentsPrepared { receipt })
    }

    /// The locally selected transport hands over an already selected socket.
    /// Keep it in the same exact authenticated preparation until Commit.
    #[allow(dead_code)] // The native socket selection entrance is being connected.
    pub(super) fn retain_fragment_tcp_cord(
        &mut self,
        host: &StdHost,
        root: &Path,
        selection: FragmentTcpCordScope<'_>,
        connection: conduit_std_host::SelectedMemberTcpConnection,
    ) -> Result<(), String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_prepared_fragment(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            self.checked_drive_image,
        )?;
        if self.active_fragments.is_some() {
            return Err("member Cord requires the original uncommitted preparation".into());
        }
        let (wake, plan, play) = self.scope.as_ref().ok_or("startup scope is absent")?;
        let ticket = self
            .fragments
            .as_mut()
            .ok_or("startup fragment preparation is absent")?;
        let mut local = [selection.source, selection.sink]
            .into_iter()
            .filter(|receipt| ticket.receipt().fragments.contains(receipt));
        let fragment_id = local
            .next()
            .ok_or("selected Cord omits the original local fragment")?
            .fragment_id
            .clone();
        if local.next().is_some() {
            return Err("selected Cord repeats the original local member".into());
        }
        let cord =
            conduit_std_host::remote_cord_sessions::member::PreparedMemberCord::prepare_from_receipts(
                wake,
                plan,
                play,
                selection.source,
                selection.sink,
                selection.connection,
                selection.transport_binding,
            )
            .map_err(|error| format!("prepare installed member Cord: {error:?}"))?;
        host.retain_member_tcp_cord(ticket, &fragment_id, cord, connection)
    }

    pub(super) fn confirm_fragment_cords(
        &self,
        host: &StdHost,
        root: &Path,
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    ) -> Result<Reply, String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_prepared_fragment(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            self.checked_drive_image,
        )?;
        if self.scope.is_none() || self.active_fragments.is_some() {
            return Err("member Cord readiness requires an uncommitted preparation".into());
        }
        let prepared = self
            .fragments
            .as_ref()
            .ok_or("startup fragment preparation is absent")?;
        if prepared.receipt() != receipt.as_ref() {
            return Err(
                "member Cord readiness differs from the retained fragment preparation".into(),
            );
        }
        prepared.require_planned_cord_coverage()?;
        Ok(Reply::FragmentCordsReady { receipt })
    }

    pub(super) fn commit_fragments(
        &mut self,
        host: &StdHost,
        root: &Path,
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
        biography: &BodyBiographyEvidence,
        context: Option<&conduit_body::BodyConversationContext>,
    ) -> Result<Reply, String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_prepared_fragment(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            self.checked_drive_image,
        )?;
        let committed = self.committed_startup(biography)?;
        let (wake, plan, play) = self.scope.as_ref().ok_or("startup scope is absent")?;
        let prepared = self
            .fragments
            .as_mut()
            .ok_or("startup fragment preparation is absent")?;
        if prepared.receipt() != receipt.as_ref() {
            return Err("startup commit differs from actual fragment preparation".into());
        }
        prepared.require_planned_cord_coverage()?;
        super::conversation_context::install_for_commit(
            host, wake, plan, play, biography, context,
        )?;
        self.active_fragments =
            Some(host.commit_member_fragment_preparation(prepared, plan, &committed)?);
        self.scope.take();
        Ok(Reply::FragmentsCommitted { receipt })
    }

    pub(super) fn advance_fragment_cords(
        &mut self,
        host: &StdHost,
        root: &Path,
        receipt: Box<conduit_std_host::MemberFragmentPreparationReceipt>,
    ) -> Result<Reply, String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_prepared_fragment(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            self.checked_drive_image,
        )?;
        if self
            .fragments
            .as_ref()
            .is_none_or(|ticket| ticket.receipt() != receipt.as_ref())
        {
            return Err(
                "member Cord startup differs from the retained fragment preparation".into(),
            );
        }
        let active = self
            .active_fragments
            .as_mut()
            .ok_or("committed fragments are absent")?;
        let remaining = authenticated
            .federation
            .expires_at_millis
            .saturating_sub(crate::durable_host::current_time_millis()?);
        let timeout =
            u32::try_from(remaining).map_err(|_| "member Cord startup deadline invalid")?;
        if timeout == 0 {
            return Err("member Cord startup authentication expired".into());
        }
        #[cfg(unix)]
        {
            let ready = active.advance_retained_tcp_startup(timeout)?;
            Ok(Reply::FragmentCordProgress { receipt, ready })
        }
        #[cfg(not(unix))]
        {
            let _ = active;
            Err("retained native Cord startup is unsupported on this Host".into())
        }
    }

    /// Cancel each committed kernel before releasing any reservation.
    pub(super) fn cancel_fragments(
        &mut self,
        host: &mut StdHost,
        receipt: &conduit_std_host::MemberFragmentPreparationReceipt,
    ) -> Result<(), String> {
        let current = host.advertisement();
        if self
            .fragments
            .as_ref()
            .is_none_or(|ticket| ticket.receipt() != receipt)
            || receipt.host_id != current.host_id
            || receipt.boot_id != current.boot_id
            || receipt.offer_generation != current.offer_generation
        {
            return Err("startup cancellation differs from committed member fragments".into());
        }
        let active = self
            .active_fragments
            .as_mut()
            .ok_or("committed fragments are absent")?;
        for fragment in active.iter_mut() {
            fragment.runtime_mut().cancel()?;
        }
        host.release_committed_member_fragments(active)
    }

    pub(super) fn abort_fragments(
        &mut self,
        host: &mut StdHost,
        root: &Path,
        global_play: &BodyPlayIdentity,
    ) -> Result<(), String> {
        let Authentication::Authenticated(authenticated) = &self.authentication else {
            return Err("startup original owner is not authenticated".into());
        };
        authentication::validate_prepared_fragment(
            &self.session,
            authenticated,
            host.advertisement(),
            root,
            self.checked_drive_image,
        )?;
        if &authenticated.global_play != global_play {
            return Err("abort belongs to a different authenticated Body Play".into());
        }
        if self.prepared.is_some() || self.active_fragments.is_some() {
            return Err("startup abort requires uncommitted fragment custody".into());
        }
        match (&self.scope, &mut self.fragments) {
            (None, None) => Ok(()),
            (Some(_), Some(prepared)) if &prepared.receipt().global_play == global_play => {
                host.release_member_fragment_preparation(prepared)
            }
            _ => Err("abort differs from retained fragment custody".into()),
        }
    }
}
