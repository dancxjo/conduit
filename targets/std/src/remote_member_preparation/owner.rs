//! Owner lifecycle admission after complete authenticated member preparation.
use super::{MemberFragmentPreparationReceipt, PreparedMemberFragments};
use crate::{body_execution::resident_kernel::PreparedResidentKernel, StdHost, TimerAdapter};
use conduit_body::{BodyPlan, BodyPlayIdentity, PreparedBodyFragment, Wake};
use conduit_core::{bind_sign, FragmentId, HostAdvertisement, HostId};
use std::collections::{BTreeMap, BTreeSet};

impl StdHost {
    /// Prepare the coordinating Host's untimed fragment assignment before
    /// authenticating remote participants. Fragment admission spends one
    /// local Play sequence per fragment. The returned receipt names the
    /// Body Play at the next sequence, which remains available for the
    /// ordinary exact-coverage acknowledgment.
    ///
    /// The caller must keep exclusive Host custody through acknowledgment
    /// and release the preparation if coordination fails.
    pub fn prepare_owner_fragments(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        timer: &mut impl TimerAdapter,
    ) -> Result<PreparedMemberFragments, String> {
        let provisional = self.prospective_body_play(wake, plan)?;
        let scope =
            PreparedBodyFragment::prepare_for_host(wake, plan, &provisional, self.advertisement())
                .map_err(|_| "Body Plan has no exact assignment to the coordinating Host")?;
        let count = u64::try_from(scope.local_fragments().count())
            .map_err(|_| "coordinating Host fragment count exceeds Play sequence range")?;
        let sequence = provisional
            .play_sequence
            .checked_add(count)
            .filter(|sequence| sequence.checked_add(1).is_some())
            .ok_or("coordinating Host Play sequence exhausted")?;
        let play = BodyPlayIdentity::bind(plan, sequence);
        let mut ticket = self.prepare_member_fragments(wake, plan, &play, None, timer)?;
        if self.next_kernel_play_sequence != sequence {
            self.release_member_fragment_preparation(&mut ticket)?;
            return Err("coordinating Host preparation spent unexpected Play sequences".into());
        }
        Ok(ticket)
    }

    /// Prepare only the owner fragments outside the resident kernel, deriving
    /// both assignments from the original sealed Plan. Residents use the one
    /// resulting Body Play without spending per-fragment member sequences.
    #[allow(dead_code)]
    pub(crate) fn prepare_owner_fragment_complement(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
    ) -> Result<(BodyPlayIdentity, Option<PreparedMemberFragments>), String> {
        if plan.body_time_requirement.is_some() || !self.kernel_resources.has_image_bounds() {
            return Err(
                "mixed resident preparation requires an untimed selected owner IMAGE".into(),
            );
        }
        let provisional = self.prospective_body_play(wake, plan)?;
        let scope =
            PreparedBodyFragment::prepare_for_host(wake, plan, &provisional, self.advertisement())
                .map_err(|_| "mixed Body Plan has no exact assignment to the owner")?;
        if scope.single_fragment_residents().next().is_none() {
            return Err("mixed resident preparation requires a local resident partition".into());
        }
        let remaining = scope
            .local_fragments()
            .flatten()
            .filter(|part| !is_resident(scope, part.fragment()))
            .count();
        if remaining == 0 {
            return Ok((provisional, None));
        }
        let count = u64::try_from(remaining)
            .map_err(|_| "owner fragment count exceeds Play sequence range")?;
        let sequence = provisional
            .play_sequence
            .checked_add(count)
            .filter(|sequence| sequence.checked_add(1).is_some())
            .ok_or("coordinating Host Play sequence exhausted")?;
        let play = BodyPlayIdentity::bind(plan, sequence);
        let scope = PreparedBodyFragment::prepare_for_host(wake, plan, &play, self.advertisement())
            .map_err(|_| "mixed Body Plan changed before owner preparation")?;
        let mut ticket = self.prepare_member_assignment(
            scope,
            |part| !is_resident(scope, part.fragment()),
            |host, part| host.prepare_funded_remote_fragment(part),
        )?;
        if self.next_kernel_play_sequence != sequence {
            self.release_member_fragment_preparation(&mut ticket)?;
            return Err("coordinating Host preparation spent unexpected Play sequences".into());
        }
        Ok((play, Some(ticket)))
    }

    /// The caller verifies current membership and that each receipt came from
    /// actual preparation over the authenticated member carrier. The caller
    /// durably retains the resulting Started before issuing member Commit.
    pub fn acknowledge_member_fragment_preparations(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        members: &[(&HostAdvertisement, &MemberFragmentPreparationReceipt)],
    ) -> Result<(BodyPlayIdentity, Wake), String> {
        self.acknowledge_fragment_and_resident_preparations(wake, plan, members, None)
    }

    /// Resident custody is an actual local preparation. It is never inferred
    /// from a remote receipt or from expected placements alone.
    pub(crate) fn acknowledge_fragment_and_resident_preparations(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        members: &[(&HostAdvertisement, &MemberFragmentPreparationReceipt)],
        resident: Option<&PreparedResidentKernel<'_>>,
    ) -> Result<(BodyPlayIdentity, Wake), String> {
        plan.validate_for_borrowed(wake)
            .map_err(|error| format!("member owner Body Plan: {error:?}"))?;
        let play = BodyPlayIdentity::bind(plan, self.next_kernel_play_sequence);
        let next = self
            .next_kernel_play_sequence
            .checked_add(1)
            .ok_or("owner Body Play sequence exhausted")?;
        let resident_scope = resident
            .map(|resident| {
                resident.require_prepared_for(self, plan, &play)?;
                PreparedBodyFragment::prepare_for_host(wake, plan, &play, self.advertisement())
                    .map_err(|_| "resident preparation has no current owner assignment".to_string())
            })
            .transpose()?;
        let expected = plan
            .plots
            .iter()
            .map(|plot| &plot.plan)
            .chain(
                plan.mask_topologies
                    .iter()
                    .flat_map(|topology| &topology.chains)
                    .map(|chain| &chain.plan),
            )
            .flat_map(|partition| &partition.fragments);
        let count = expected.clone().count();
        let mut covered = BTreeMap::<(&HostId, &FragmentId), _>::new();
        let mut hosts = BTreeSet::new();
        if members.is_empty() || members.len() > count {
            return Err("member preparation coverage does not match Body Plan".into());
        }
        for (current, receipt) in members {
            if !hosts.insert(&current.host_id)
                || receipt.host_id != current.host_id
                || receipt.boot_id != current.boot_id
                || receipt.offer_generation != current.offer_generation
                || receipt.global_play != play
                || receipt.fragments.is_empty()
                || receipt.fragments.len() > count - covered.len()
            {
                return Err("member preparation differs from current Host or Body Play".into());
            }
            for fragment in &receipt.fragments {
                if covered
                    .insert(
                        (&current.host_id, &fragment.fragment_id),
                        (*current, &fragment.play),
                    )
                    .is_some()
                {
                    return Err("member preparation repeats a fragment".into());
                }
            }
        }
        for fragment in expected {
            let key = (&fragment.host_id, &fragment.fragment_id);
            if resident_scope.is_some_and(|scope| is_resident(scope, fragment)) {
                if covered.contains_key(&key) {
                    return Err("resident and member preparations overlap on one fragment".into());
                }
                continue;
            }
            let (current, prepared) = covered
                .remove(&key)
                .ok_or("member preparations omit a planned fragment")?;
            if fragment.boot_id != current.boot_id
                || fragment.offer_generation != current.offer_generation
                || prepared.plan_id != fragment.plan_id
                || prepared.host_id != fragment.host_id
                || prepared.boot_id != fragment.boot_id
                || !prepared.has_canonical_id()
            {
                return Err(
                    "member fragment preparation differs from the exact Plan or current Host"
                        .into(),
                );
            }
        }
        if !covered.is_empty() {
            return Err("unplanned fragment in authenticated preparation".into());
        }
        let sign = |sequence| {
            bind_sign(
                &self.advertisement.host_id,
                &self.advertisement.boot_id,
                Some(&play.active_play_id),
                sequence,
            )
            .sign_id
        };
        let started = wake
            .body_plan_ready_borrowed(plan, sign(0))
            .and_then(|wake| wake.body_play_started_borrowed(plan, &play, sign(1)))
            .map_err(|error| format!("member owner lifecycle: {error:?}"))?;
        self.next_kernel_play_sequence = next;
        Ok((play, started))
    }
}

fn is_resident(scope: PreparedBodyFragment<'_>, fragment: &conduit_core::PlanFragment) -> bool {
    scope
        .single_fragment_residents()
        .any(|part| core::ptr::eq(&part.plan.fragments[0], fragment))
}
