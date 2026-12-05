//! Fund the complete local assignment of one installed member before global start.
use crate::body_execution::CommittedBodyStartup;
use crate::{AdmittedRemoteFragment, StdHost, TimerAdapter};
use conduit_body::{BodyPlan, BodyPlanTimeAdmission, BodyPlayIdentity, PreparedBodyFragment, Wake};
use conduit_core::{ActivePlayIdentity, BootId, FragmentId, HostId, OfferGeneration};
use serde::{Deserialize, Serialize};
mod owner;

/// Publish only after every fragment assigned to this Host has been funded.
/// The caller authenticates this receipt against the actual member carrier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberFragmentPreparationReceipt {
    pub global_play: BodyPlayIdentity,
    pub host_id: HostId,
    pub boot_id: BootId,
    pub offer_generation: OfferGeneration,
    pub fragments: Vec<FragmentPreparationReceipt>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FragmentPreparationReceipt {
    pub fragment_id: FragmentId,
    pub play: ActivePlayIdentity,
}

#[must_use = "the original Host must commit or release the preparation"]
pub struct PreparedMemberFragments {
    receipt: MemberFragmentPreparationReceipt,
    fragments: Vec<AdmittedRemoteFragment>,
}

impl PreparedMemberFragments {
    pub fn receipt(&self) -> &MemberFragmentPreparationReceipt {
        &self.receipt
    }

    /// A channel may inspect this prepared fragment before global start.
    pub fn fragment(&self, id: &FragmentId) -> Option<&AdmittedRemoteFragment> {
        let index = self
            .receipt
            .fragments
            .iter()
            .position(|receipt| &receipt.fragment_id == id)?;
        self.fragments.get(index)
    }
}

impl StdHost {
    pub fn prepare_member_fragments<T: TimerAdapter>(
        &mut self,
        wake: &Wake,
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
        body_time: Option<&BodyPlanTimeAdmission>,
        timer: &mut T,
    ) -> Result<PreparedMemberFragments, String> {
        let scope = PreparedBodyFragment::prepare_for_host(wake, plan, play, &self.advertisement)
            .map_err(|_| "Body Plan has no exact assignment to this current member")?;
        if plan.body_time_requirement.is_some() != body_time.is_some() {
            return Err(
                "member fragments require the exact BodyTime admission when planned".into(),
            );
        }
        let local = scope
            .local_fragments()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "member fragment assignment is ambiguous")?;
        let mut ticket = PreparedMemberFragments {
            receipt: MemberFragmentPreparationReceipt {
                global_play: play.clone(),
                host_id: self.advertisement.host_id.clone(),
                boot_id: self.advertisement.boot_id.clone(),
                offer_generation: self.advertisement.offer_generation,
                fragments: Vec::with_capacity(local.len()),
            },
            fragments: Vec::with_capacity(local.len()),
        };
        for scope in local {
            let fragment = scope.fragment();
            let admitted = match body_time {
                Some(admission) => {
                    self.prepare_remote_fragment_with_body_time(plan, admission, fragment, timer)
                }
                None => self.prepare_remote_fragment(fragment),
            };
            match admitted {
                Ok(admitted) => {
                    ticket.receipt.fragments.push(FragmentPreparationReceipt {
                        fragment_id: fragment.fragment_id.clone(),
                        play: admitted.identity().clone(),
                    });
                    ticket.fragments.push(admitted);
                }
                Err(error) => {
                    return match self.release_member_fragment_preparation(&mut ticket) {
                        Ok(()) => Err(error),
                        Err(release) => Err(format!(
                            "{error}. Member preparation rollback failed: {release}"
                        )),
                    };
                }
            }
        }
        Ok(ticket)
    }

    /// Hand the original runtimes to the caller only after a retained owner
    /// commit for this exact Body Plan and global Play.
    pub fn commit_member_fragment_preparation(
        &self,
        ticket: &mut PreparedMemberFragments,
        plan: &BodyPlan,
        startup: &CommittedBodyStartup,
    ) -> Result<Vec<AdmittedRemoteFragment>, String> {
        self.require_member_fragment_owner(ticket)?;
        startup.for_play(plan, &ticket.receipt.global_play)?;
        if ticket.fragments.is_empty() {
            return Err("member fragment preparation was already consumed".into());
        }
        Ok(std::mem::take(&mut ticket.fragments))
    }

    pub fn release_member_fragment_preparation(
        &mut self,
        ticket: &mut PreparedMemberFragments,
    ) -> Result<(), String> {
        self.require_member_fragment_owner(ticket)?;
        let mut first_error = None;
        while let Some(fragment) = ticket.fragments.pop() {
            if let Err(error) = self.release_remote_fragment(fragment) {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn require_member_fragment_owner(
        &self,
        ticket: &PreparedMemberFragments,
    ) -> Result<(), String> {
        let receipt = &ticket.receipt;
        if receipt.host_id != self.advertisement.host_id
            || receipt.boot_id != self.advertisement.boot_id
            || receipt.offer_generation != self.advertisement.offer_generation
        {
            return Err(
                "member fragment preparation belongs to a different Host incarnation".into(),
            );
        }
        Ok(())
    }
}
