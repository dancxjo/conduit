//! Preparation-only correlation of a delivered S2 reply with an authorized
//! owner and an independently checked graph. Reply bytes never supply a graph.
use super::*;
use conduit_plot::{
    CheckOutcome, ExpandedAuthoringPlot, SourceCheckNativeSchema, SourceCheckProjection,
    SourceCheckRefusal, SourceCheckReply, SourceCheckRequest,
};

#[derive(Debug)]
pub enum SourceInspectionRefusal {
    Owner(SourceCheckRefusal),
    ReplyMismatch,
    NoExpandedCandidate,
    ForeignGraph,
    Application(PatchbayApplicationRefusal),
}

impl PatchbayApplicationPort {
    /// The caller admits Source access and supplies the original request and
    /// bounded reply. Recheck against the immutable owner in preparation only.
    /// This does not select, focus, install or run the inspected entry.
    pub fn append_checked_reply(
        &mut self,
        owner: &mut SourceCheckProjection,
        request: &SourceCheckRequest,
        delivered: &[u8],
        plot: &ExpandedAuthoringPlot,
        body_plan_id: &PlanId,
    ) -> Result<usize, SourceInspectionRefusal> {
        use SourceInspectionRefusal as Refusal;
        if delivered.is_empty()
            || delivered.len() > conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES
        {
            return Err(Refusal::ReplyMismatch);
        }
        let info = owner.project(request).map_err(Refusal::Owner)?;
        let expected = SourceCheckNativeSchema::prepare()
            .and_then(|schema| {
                schema.encode_reply(SourceCheckReply::Checked(&info), delivered.len())
            })
            .map_err(|_| Refusal::ReplyMismatch)?;
        if delivered != expected {
            return Err(Refusal::ReplyMismatch);
        }
        let (CheckOutcome::Accepted, Some(checked), Some(expanded)) = (
            info.check,
            info.candidate.checked_plot_id,
            info.candidate.expanded_plot_id,
        ) else {
            return Err(Refusal::NoExpandedCandidate);
        };
        let candidate = &plot.expanded;
        if candidate.source_document_id.as_str() != info.snapshot.source_document_id
            || candidate.checked_plot_id.as_str() != checked
            || candidate.expanded_plot_id.as_str() != expanded
            || candidate.name != info.requested_entry
            || candidate.validate_expansion().is_err()
        {
            return Err(Refusal::ForeignGraph);
        }
        let graph = PatchbayGraph::from_authoring(plot).map_err(|_| Refusal::ForeignGraph)?;
        self.append_prepared_source_graph(graph, body_plan_id)
            .map_err(Refusal::Application)
    }
}
