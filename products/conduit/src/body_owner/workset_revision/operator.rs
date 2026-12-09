//! Recheck a local approval and apply it through the existing owner journal.
use super::*;
use crate::durable_host::workset_adoption::LocalWorksetApproval;
use conduit_body_make::CheckedWorksetCandidate;
use conduit_plot::{SourceCheckLimits, SourceCheckProjection, SourceCheckRequest};

#[derive(serde::Serialize)]
pub(crate) struct WorksetAdoptionReceipt {
    disposition: &'static str,
    body_id: conduit_body::BodyId,
    previous_revision: u64,
    workload_revision: u64,
    workset: BodyWorkset,
}

pub(in crate::durable_host) fn adopt_stopped_workset(
    root: &Path,
    host: conduit_std_host::StdHost,
    approval: LocalWorksetApproval,
) -> Result<WorksetAdoptionReceipt, String> {
    let before = state::load(root)?.ok_or("workset adoption requires a retained Body")?;
    let mut owner = Owner::resume(host, before.clone())?;
    owner.restore_execution(root)?;
    owner.adopt_approved_workset(root, before, approval)
}

impl Owner {
    pub(crate) fn adopt_current_workset(
        &mut self,
        root: &Path,
        approval: LocalWorksetApproval,
    ) -> Result<WorksetAdoptionReceipt, String> {
        let before = self.session.evidence().clone();
        self.adopt_approved_workset(root, before, approval)
    }

    fn adopt_approved_workset(
        &mut self,
        root: &Path,
        before: BodyBiographyEvidence,
        approval: LocalWorksetApproval,
    ) -> Result<WorksetAdoptionReceipt, String> {
        let (proposal, selected_source, cohort) = approval.into_parts();
        if before.body_id != proposal.expected_body_id
            || before.body.workload_revision != proposal.expected_workload_revision
            || before.body.state != BodyState::Lulled
        {
            return Err(
                "workset approval differs from the exact current Lulled Body revision".into(),
            );
        }
        let mut selected = super::super::super::retained_source::workset(root)?.unwrap_or_default();
        selected.retain(|entry| {
            proposal.proposed_workset.contains(&ResidentPlot::new(
                entry.plot.expanded.source_document_id.clone(),
                entry.plot.expanded.checked_plot_id.clone(),
            ))
        });
        let candidate = match (proposal.candidate_source.as_ref(), selected_source) {
            (Some(candidate), Some((owner, generation, source))) => {
                let context = conduit::source_check_worker::standard_context()?;
                let mut projection =
                    SourceCheckProjection::new(&owner, generation, &source, context)
                        .map_err(debug)?;
                let request = SourceCheckRequest {
                    snapshot: projection.snapshot().clone(),
                    context: projection.context().clone(),
                    entry: candidate.entry.clone(),
                    limits: SourceCheckLimits::default(),
                };
                let report = projection.project(&request).map_err(debug)?;
                let source = crate::plot_source::parse_owned(source)?;
                let plot = source.expand_named_for_authoring(&candidate.entry)?;
                selected.push(super::super::super::retained_source::RetainedPlotSource {
                    source,
                    plot,
                });
                Some(report)
            }
            (None, None) => None,
            _ => return Err("approval does not supply exactly the proposed Source".into()),
        };
        proposal
            .verify_current(
                &before.body,
                candidate.as_ref().map(|report| CheckedWorksetCandidate {
                    snapshot: &report.snapshot,
                    context: &report.context,
                    report,
                }),
            )
            .map_err(debug)?;
        let supplied = BodyWorkset::from_plots(selected.iter().map(|entry| {
            ResidentPlot::new(
                entry.plot.expanded.source_document_id.clone(),
                entry.plot.expanded.checked_plot_id.clone(),
            )
        }))
        .map_err(debug)?;
        if supplied != proposal.proposed_workset {
            return Err("rechecked Sources do not cover the exact approved workset".into());
        }
        let sources = selected
            .iter()
            .map(|entry| (&entry.source, &entry.plot))
            .collect::<Vec<_>>();
        if let Some(cohort) = cohort {
            let prepared =
                self.prepare_ready_workset_revision(root, &before, &sources, |owner, workset| {
                    owner
                        .prepare_cohort_workset(workset, &selected, &cohort)
                        .map(drop)
                })?;
            self.publish_workset_revision(root, &before, prepared)?;
        } else {
            self.commit_ready_workset_revision(root, &before, &sources)?;
        }
        Ok(WorksetAdoptionReceipt {
            disposition: "adopted-lulled",
            body_id: before.body_id,
            previous_revision: before.body.workload_revision,
            workload_revision: self.session.evidence().body.workload_revision,
            workset: self.session.evidence().body.workset.clone(),
        })
    }
}
