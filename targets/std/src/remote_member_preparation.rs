//! Fund the complete local assignment of one installed member before global start.
use crate::{body_execution::CommittedBodyStartup, kernel_preparation::ImageMemoryLease};
use crate::{AdmittedRemoteFragment, StdHost, TimerAdapter};
use conduit_body::{
    BodyFragmentTimeAdmission, BodyPlan, BodyPlanTimeAdmission, BodyPlayIdentity,
    PreparedBodyFragment, Wake,
};
use conduit_core::{ActivePlayIdentity, BootId, FragmentId, HostId, OfferGeneration};
use serde::{Deserialize, Serialize};
mod kernel_turn;
mod owner;
pub use kernel_turn::MemberKernelTurn;
mod storage;
mod tcp;
pub use tcp::SelectedMemberTcpConnection;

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
    memory: Option<ImageMemoryLease>,
    tcp_cords: Option<tcp::MemberTcpCords>,
}

#[must_use = "the original Host must release the committed fragments"]
pub struct CommittedMemberFragments {
    fragments: Vec<AdmittedRemoteFragment>,
    memory: Option<ImageMemoryLease>,
    tcp_cords: Option<tcp::MemberTcpCords>,
}

#[cfg(test)]
impl CommittedMemberFragments {
    pub(crate) fn pop(&mut self) -> Option<AdmittedRemoteFragment> {
        self.fragments.pop()
    }
}

impl core::ops::Deref for CommittedMemberFragments {
    type Target = [AdmittedRemoteFragment];

    fn deref(&self) -> &Self::Target {
        &self.fragments
    }
}

impl core::ops::DerefMut for CommittedMemberFragments {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.fragments
    }
}

impl PreparedMemberFragments {
    pub fn receipt(&self) -> &MemberFragmentPreparationReceipt {
        &self.receipt
    }

    pub fn bind_prepared_standing_spoken_mask(
        &mut self,
        id: &FragmentId,
        plan: std::sync::Arc<conduit_face::PlannedMaskPlot>,
    ) -> Result<(), String> {
        let index = self
            .receipt
            .fragments
            .iter()
            .position(|receipt| &receipt.fragment_id == id)
            .ok_or("standing Mask requires its prepared fragment receipt")?;
        self.fragments[index].bind_standing_spoken_mask(plan, self.receipt.global_play.clone())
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
        let selected_image = self.kernel_resources.has_image_bounds();
        self.prepare_member_assignment(wake, scope, |host, fragment_scope| {
            let fragment = fragment_scope.fragment();
            match body_time {
                Some(admission) if selected_image => {
                    host.prepare_funded_remote_body_time(fragment_scope, admission, timer)
                }
                Some(admission) => {
                    host.prepare_remote_fragment_with_body_time(plan, admission, fragment, timer)
                }
                None if selected_image => host.prepare_funded_remote_fragment(fragment_scope),
                None => host.prepare_remote_fragment(fragment),
            }
        })
    }

    /// Prepare the complete selected IMAGE member assignment from local BodyTime evidence.
    pub fn prepare_member_fragments_with_local_body_time(
        &mut self,
        wake: &Wake,
        admission: &BodyFragmentTimeAdmission<'_>,
        timer: &mut impl TimerAdapter,
    ) -> Result<PreparedMemberFragments, String> {
        let clock = admission.host();
        if !self.kernel_resources.has_image_bounds()
            || clock.host_id() != &self.advertisement.host_id
            || clock.boot_id() != &self.advertisement.boot_id
        {
            return Err("local BodyTime admission requires this selected member IMAGE".into());
        }
        let scope = admission.scope();
        let scope = PreparedBodyFragment::prepare_for_host(
            wake,
            scope.plan(),
            scope.play(),
            &self.advertisement,
        )
        .map_err(|_| "Body Plan has no exact assignment to this current member")?;
        self.prepare_member_assignment(wake, scope, |host, fragment_scope| {
            host.prepare_funded_remote_clock(fragment_scope, clock, timer)
        })
    }

    fn prepare_member_assignment<'a>(
        &mut self,
        wake: &Wake,
        scope: PreparedBodyFragment<'a>,
        mut prepare_fragment: impl FnMut(
            &mut Self,
            PreparedBodyFragment<'a>,
        ) -> Result<AdmittedRemoteFragment, String>,
    ) -> Result<PreparedMemberFragments, String> {
        // The immutable witness already checked every local entry for ambiguity.
        let count = scope.local_fragments().flatten().count();
        let selected_image = self.kernel_resources.has_image_bounds();
        let memory = if selected_image {
            self.kernel_resources.preflight_image_shape(
                scope
                    .local_fragments()
                    .flatten()
                    .map(|part| part.fragment()),
            )?;
            let bytes = storage::member_preparation_bytes(scope, count)?;
            Some(self.kernel_resources.fund_tick_preparation(bytes)?)
        } else {
            None
        };
        let mut ticket = PreparedMemberFragments {
            receipt: MemberFragmentPreparationReceipt {
                global_play: scope.play().clone(),
                host_id: self.advertisement.host_id.clone(),
                boot_id: self.advertisement.boot_id.clone(),
                offer_generation: self.advertisement.offer_generation,
                fragments: Vec::with_capacity(count),
            },
            fragments: Vec::with_capacity(count),
            memory,
            tcp_cords: None,
        };
        for scope in scope.local_fragments().flatten() {
            let fragment = scope.fragment();
            let prepared = prepare_fragment(self, scope).and_then(|mut admitted| {
                if let Err(error) = admitted
                    .runtime_mut()
                    .bind_member_clock_face(
                        wake,
                        scope,
                        &self.advertisement,
                        ticket.memory.as_ref(),
                    )
                    .and_then(|()| admitted.runtime_mut().bind_native_clock(self, wake, scope))
                {
                    return match self.release_remote_fragment(admitted) {
                        Ok(()) => Err(error),
                        Err(release) => Err(format!(
                            "{error}. Clock preparation rollback failed: {release}"
                        )),
                    };
                }
                Ok(admitted)
            });
            match prepared {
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
    ) -> Result<CommittedMemberFragments, String> {
        self.require_member_fragment_owner(ticket)?;
        startup.for_play(plan, &ticket.receipt.global_play)?;
        if ticket.fragments.is_empty() {
            return Err("member fragment preparation was already consumed".into());
        }
        Ok(CommittedMemberFragments {
            fragments: std::mem::take(&mut ticket.fragments),
            memory: ticket.memory.clone(),
            tcp_cords: ticket.tcp_cords.take(),
        })
    }

    pub fn release_member_fragment_preparation(
        &mut self,
        ticket: &mut PreparedMemberFragments,
    ) -> Result<(), String> {
        self.require_member_fragment_owner(ticket)?;
        release_retained_fragments(self, &mut ticket.fragments)?;
        ticket.tcp_cords.take();
        Ok(())
    }

    /// Release normally completed custody only on the original current Host.
    /// Cancellation and its cleanup retain their separate release path.
    pub fn release_completed_member_fragments(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<(), String> {
        if committed.is_empty() {
            return Err("completed release requires an active member ticket".into());
        }
        for fragment in &committed.fragments {
            if !fragment.matches_current_host(self.advertisement())
                || !fragment.runtime().drained_for_member_terminal()?
            {
                return Err(
                    "completed release requires the original drained member kernels".into(),
                );
            }
        }
        committed.require_completed_retained_cords()?;
        self.release_committed_member_fragments(committed)
    }

    pub fn release_committed_member_fragments(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<(), String> {
        if committed.fragments.iter().any(|fragment| {
            fragment.identity().host_id != self.advertisement.host_id
                || fragment.identity().boot_id != self.advertisement.boot_id
        }) {
            return Err("committed member fragments belong to a different Host incarnation".into());
        }
        if let Some(memory) = &committed.memory {
            self.kernel_resources.require_input_memory_owner(memory)?;
        }
        release_retained_fragments(self, &mut committed.fragments)?;
        committed.tcp_cords.take();
        Ok(())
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
        if let Some(memory) = &ticket.memory {
            self.kernel_resources.require_input_memory_owner(memory)?;
        }
        Ok(())
    }
}

fn release_retained_fragments(
    host: &mut StdHost,
    fragments: &mut Vec<AdmittedRemoteFragment>,
) -> Result<(), String> {
    while let Some(fragment) = fragments.last_mut() {
        host.release_retained_remote_fragment(fragment)?;
        fragments.pop();
    }
    Ok(())
}
