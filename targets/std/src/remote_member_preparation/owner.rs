//! Owner lifecycle admission after complete authenticated member preparation.
use super::MemberFragmentPreparationReceipt;
use crate::StdHost;
use conduit_body::{BodyPlan, BodyPlayIdentity, Wake};
use conduit_core::{bind_active_play, bind_sign, FragmentId, HostAdvertisement, HostId};
use std::collections::{BTreeMap, BTreeSet};

impl StdHost {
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
                || prepared
                    != &bind_active_play(
                        &fragment.plan_id,
                        &fragment.host_id,
                        &fragment.boot_id,
                        prepared.play_sequence,
                    )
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
