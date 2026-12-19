//! Owner lifecycle admission after complete authenticated member preparation.
use super::{MemberFragmentPreparationReceipt, PreparedMemberFragments};
use crate::{StdHost, TimerAdapter};
use conduit_body::{BodyPlan, BodyPlayIdentity, PreparedBodyFragment, Wake};
use conduit_core::{bind_sign, FragmentId, HostAdvertisement, HostId};
use std::collections::{BTreeMap, BTreeSet};

impl StdHost {
    /// Prepare the coordinating Host's untimed fragment assignment.
    /// Fragment admission spends one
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
        let play = self.prospective_owner_fragment_play(wake, plan)?;
        let mut ticket = self.prepare_member_fragments(wake, plan, &play, None, timer)?;
        if self.next_kernel_play_sequence != play.play_sequence {
            self.release_member_fragment_preparation(&mut ticket)?;
            return Err("coordinating Host preparation spent unexpected Play sequences".into());
        }
        Ok(ticket)
    }

    /// Exact prospective Body Play after preparing the selected local children.
    /// The caller must retain exclusive Host custody before admitting them.
    pub fn prospective_owner_fragment_play(
        &self,
        wake: &Wake,
        plan: &BodyPlan,
    ) -> Result<BodyPlayIdentity, String> {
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
        Ok(BodyPlayIdentity::bind(plan, sequence))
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
        plan.validate_for_borrowed(wake)
            .map_err(|error| format!("member owner Body Plan: {error:?}"))?;
        let play = BodyPlayIdentity::bind(plan, self.next_kernel_play_sequence);
        let next = self
            .next_kernel_play_sequence
            .checked_add(1)
            .ok_or("owner Body Play sequence exhausted")?;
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
            let (current, prepared) = covered
                .remove(&(&fragment.host_id, &fragment.fragment_id))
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

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_body::{Body, BodyPlotPlan, ResidentPlot};
    use conduit_core::BaseImplementationId;
    use conduit_planner::{default_placements, plan_with_options, PlanningOptions};

    #[test]
    fn coordinator_preparation_reserves_the_child_before_the_body_play() {
        let mut host = StdHost::new();
        let plot = conduit_plot::parse(
            "plot owner_tick {\n clock: time/tick(count = 1, period-ms = 0)\n}\n",
            &crate::installed_std::test_catalog(),
        )
        .unwrap();
        let offers = [host.advertisement().clone()];
        let placements = default_placements(&plot, &offers).unwrap();
        let plan = plan_with_options(
            &plot,
            &offers,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            PlanningOptions {
                connection_bases: &Default::default(),
                line_candidates: &Default::default(),
                connection_item_capacity: 1,
                connection_byte_capacity: 64,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
        )
        .unwrap();
        let resident = ResidentPlot::new(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
        );
        let body = Body::born(
            resident.source_document_id.clone(),
            resident.checked_plot_id.clone(),
            1,
            "sign/owner-tick-born".into(),
        )
        .unwrap();
        let (_, wake) = body.wake(2, "sign/owner-tick-wake".into()).unwrap();
        let plan = BodyPlan::seal(
            &wake,
            vec![BodyPlotPlan {
                plot: resident,
                plan,
            }],
        )
        .unwrap();

        let mut ticket = host
            .prepare_owner_fragments(&wake, &plan, &mut crate::ThreadTimer)
            .unwrap();
        let [child] = ticket.receipt().fragments.as_slice() else {
            panic!("the coordinator must prepare its exact local fragment");
        };
        let global = ticket.receipt().global_play.clone();
        assert_eq!(global.play_sequence, child.play.play_sequence + 1);
        assert_eq!(global, host.prospective_body_play(&wake, &plan).unwrap());
        let (started, _) = host
            .acknowledge_member_fragment_preparations(
                &wake,
                &plan,
                &[(&offers[0], ticket.receipt())],
            )
            .unwrap();
        assert_eq!(started, global);
        host.release_member_fragment_preparation(&mut ticket)
            .unwrap();
    }
}
