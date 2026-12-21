//! Only a planned local context Source receives the authenticated startup snapshot.
use super::*;
use conduit_body::{BodyBiographyEvidence, BodyConversationContext};

fn selects_context(plan: &BodyPlan, host: &HostId) -> bool {
    plan.plots
        .iter()
        .map(|plot| &plot.plan)
        .chain(
            plan.mask_topologies
                .iter()
                .flat_map(|topology| &topology.chains)
                .map(|chain| &chain.plan),
        )
        .flat_map(|plot| &plot.fragments)
        .filter(|fragment| &fragment.host_id == host)
        .flat_map(|fragment| &fragment.placements)
        .any(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
        })
}

impl MemberFragmentPreparationReceipt {
    /// Check the projected owner transition before retaining Started.
    pub fn preflight_context(
        &self,
        plan: &BodyPlan,
        evidence: &BodyBiographyEvidence,
    ) -> Result<(), String> {
        if selects_context(plan, &self.host_id) {
            let value = self.startup_context(plan, evidence)?;
            let mut buffer = vec![0; conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES];
            conduit_chat::encode_body_conversation_context_slice(&value, &mut buffer)
                .map_err(|e| format!("member context preflight: {e:?}"))?;
        }
        Ok(())
    }

    fn startup_context(
        &self,
        plan: &BodyPlan,
        evidence: &BodyBiographyEvidence,
    ) -> Result<BodyConversationContext, String> {
        BodyConversationContext::from_retained_startup(evidence, plan, &self.global_play)
            .map_err(|e| format!("member startup context: {e:?}"))
    }

    pub(super) fn publish_context(
        &self,
        host: &StdHost,
        plan: &BodyPlan,
        evidence: Option<&BodyBiographyEvidence>,
    ) -> Result<(), String> {
        if !selects_context(plan, &self.host_id) {
            return Ok(());
        }
        let evidence =
            evidence.ok_or("planned member context requires retained startup evidence")?;
        let source = host
            .body_conversation_context_source()
            .ok_or("planned member context source is absent")?;
        let context = self.startup_context(plan, evidence)?;
        source
            .replace(&context)
            .map_err(|e| format!("member startup context publication: {e:?}"))?;
        Ok(())
    }
}

pub(super) fn require_source(host: &StdHost, plan: &BodyPlan) -> Result<(), String> {
    if selects_context(plan, &host.advertisement.host_id)
        && !host
            .body_conversation_context_source()
            .is_some_and(|source| source.belongs_to(&plan.body_id))
    {
        return Err("member context source is absent or belongs to another Body".into());
    }
    Ok(())
}
