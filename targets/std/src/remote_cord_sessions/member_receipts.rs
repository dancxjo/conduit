//! Reconstruct a member Cord from the retained Plan and authenticated receipts.
use super::{MemberCordRefusal, PreparedMemberCord};
use crate::FragmentPreparationReceipt;
use conduit_body::{BodyPlan, BodyPlayIdentity, PreparedBodyFragment, Wake};
use conduit_core::ConnectionId;

impl PreparedMemberCord {
    /// Reconstruct the protected Cord from the authenticated retained Plan
    /// and exact prepared executions. A transport supplies its own binding.
    pub fn prepare_from_receipts(
        wake: &Wake,
        plan: &BodyPlan,
        play: &BodyPlayIdentity,
        source: &FragmentPreparationReceipt,
        sink: &FragmentPreparationReceipt,
        connection: &ConnectionId,
        transport_binding: String,
    ) -> Result<Self, MemberCordRefusal> {
        let scope = |receipt: &FragmentPreparationReceipt| {
            let mut fragments = plan
                .plots
                .iter()
                .map(|plot| &plot.plan)
                .chain(
                    plan.mask_topologies
                        .iter()
                        .flat_map(|topology| &topology.chains)
                        .map(|chain| &chain.plan),
                )
                .flat_map(|plan| &plan.fragments)
                .filter(|fragment| {
                    fragment.plan_id == receipt.play.plan_id
                        && fragment.fragment_id == receipt.fragment_id
                });
            let fragment = fragments.next().ok_or(MemberCordRefusal::Preparation)?;
            if fragments.next().is_some() {
                return Err(MemberCordRefusal::Preparation);
            }
            PreparedBodyFragment::prepare(wake, plan, play, fragment)
                .map_err(|_| MemberCordRefusal::Preparation)
        };
        Self::prepare(
            (scope(source)?, &source.play),
            (scope(sink)?, &sink.play),
            connection,
            transport_binding,
        )
    }
}
