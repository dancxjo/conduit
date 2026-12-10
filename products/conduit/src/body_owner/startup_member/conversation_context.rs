//! Publish context from the Owner's retained committed Body Plan.
use super::Owner;

impl Owner {
    #[cfg(unix)]
    pub(super) fn reserve_owner_cohort_conversation_context(
        &mut self,
        root: &std::path::Path,
    ) -> Result<(), String> {
        let retained = super::super::super::retained_source::workset(root)?;
        let needs_context = retained.as_ref().is_some_and(|sources| {
            sources.iter().any(|source| {
                source
                    .plot
                    .expanded
                    .gears
                    .iter()
                    .any(|gear| is_context_kind(gear.kind_id.as_str()))
            })
        });
        if needs_context {
            self.host
                .reserve_body_conversation_context(&self.session.evidence().body_id)?;
        }
        Ok(())
    }

    pub(super) fn publish_owner_cohort_conversation_context(&mut self) -> Result<(), String> {
        let realization = self
            .session
            .realization()
            .ok_or("cohort context requires a retained realization")?;
        let owner = &self.host.advertisement().host_id;
        let selected = realization.plan.plots.iter().any(|partition| {
            partition.plan.fragments.iter().any(|fragment| {
                &fragment.host_id == owner
                    && fragment
                        .placements
                        .iter()
                        .any(|gear| is_context_kind(gear.kind_id.as_str()))
            })
        });
        if !selected {
            return Ok(());
        }
        let play = realization
            .play
            .as_ref()
            .ok_or("cohort context requires the committed Body Play")?;
        let evidence = self.session.evidence();
        let context = conduit_body::BodyConversationContext::from_active_workset(
            &evidence.friendly_name,
            &evidence.body,
            &realization.wake,
            None,
            (&realization.plan, play),
            &[],
            0,
        )
        .map_err(|error| format!("project committed Body context: {error:?}"))?;
        let source = self
            .host
            .body_conversation_context_source()
            .ok_or("cohort context source was not reserved before planning")?;
        source
            .replace(&context)
            .map_err(|error| format!("publish committed Body context: {error:?}"))?;
        Ok(())
    }
}

fn is_context_kind(kind: &str) -> bool {
    matches!(
        kind,
        conduit_chat::BODY_CONVERSATION_CONTEXT_KIND
            | conduit_chat::BODY_CONVERSATION_CONTEXT_SNAPSHOT_KIND
    )
}
