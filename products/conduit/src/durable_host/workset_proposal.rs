//! Check Source and describe a candidate workset from retained owner evidence.
use super::{bounded_read, installation_read};
use clap::Args as ClapArgs;
use std::path::PathBuf;

#[derive(Debug, ClapArgs)]
pub(crate) struct ProposeArgs {
    #[arg(long)]
    state_dir: PathBuf,
    #[arg(long, required_unless_present = "remove_checked_plot", requires_all = ["source_owner", "source_generation", "entry"])]
    source: Option<PathBuf>,
    #[arg(long, requires = "source")]
    source_owner: Option<String>,
    #[arg(long, requires = "source")]
    source_generation: Option<u64>,
    #[arg(long, requires = "source")]
    entry: Option<String>,
    /// Remove one resident Plot by checked identity, optionally while adding a Source.
    #[arg(long)]
    remove_checked_plot: Option<String>,
}

pub(crate) fn propose(args: ProposeArgs) -> Result<(), String> {
    let installation = installation_read::read_installation_for_workset_proposal(
        &args.state_dir.join("installation.json"),
    )?;
    let binding = installation
        .body_state
        .as_ref()
        .ok_or("workset proposal requires a retained owner Body")?;
    let evidence: conduit_body::BodyBiographyEvidence =
        serde_json::from_slice(&installation_read::read_checked_biography(binding)?)
            .map_err(|error| format!("retained workset basis: {error}"))?;
    evidence
        .validate()
        .map_err(|error| format!("retained workset basis: {error:?}"))?;
    if installation.joined_body_state.is_some() || evidence.body_id.as_str() != binding.body_id {
        return Err("proposal requires the original retained Body".into());
    }
    let mut proposed = evidence.body.workset.plots().to_vec();
    if let Some(checked) = args.remove_checked_plot {
        let prior_count = proposed.len();
        proposed.retain(|plot| plot.checked_plot_id.as_str() != checked);
        if prior_count - proposed.len() != 1 {
            return Err("removal must select exactly one retained checked Plot".into());
        }
    }
    let report = if let Some(path) = args.source {
        let source = String::from_utf8(bounded_read(
            &path,
            conduit_plot::MAXIMUM_PLOT_SOURCE_BYTES as u64,
        )?)
        .map_err(|_| "selected Source must be UTF-8")?;
        let report = check_selected_source(
            args.source_owner.as_deref().ok_or("missing Source owner")?,
            args.source_generation.ok_or("missing Source generation")?,
            &source,
            args.entry.as_deref().ok_or("missing Source entry")?,
        )?;
        let checked = report.candidate.checked_plot_id.as_deref().ok_or_else(|| {
            match report.diagnostics.first() {
                Some(diagnostic) => format!(
                    "selected Source did not check for entry {:?} ({}): {}",
                    report.requested_entry, diagnostic.code, diagnostic.summary,
                ),
                None => format!(
                    "selected Source has no checked Plot for entry {:?}: {:?}",
                    report.requested_entry, report.check,
                ),
            }
        })?;
        proposed.push(conduit_body::ResidentPlot::new(
            report.snapshot.source_document_id.as_str().into(),
            checked.into(),
        ));
        Some(report)
    } else {
        None
    };
    let proposal = conduit_body_make::propose_checked_workset(
        &evidence.body,
        &evidence.body_id,
        evidence.body.workload_revision,
        proposed,
        report
            .as_ref()
            .map(|report| conduit_body_make::CheckedWorksetCandidate {
                snapshot: &report.snapshot,
                context: &report.context,
                report,
            }),
    )
    .map_err(|error| format!("workset proposal refused: {error:?}"))?;
    println!(
        "{}",
        serde_json::to_string(&proposal).map_err(|error| error.to_string())?
    );
    Ok(())
}

pub(super) fn check_selected_source(
    owner: &str,
    generation: u64,
    source: &str,
    entry: &str,
) -> Result<conduit_plot::SourceCheckInfoV1, String> {
    use conduit_plot::{SourceCheckLimits, SourceCheckProjection, SourceCheckRequest};
    let context = conduit::source_check_worker::standard_context()?;
    let mut projection = SourceCheckProjection::new(owner, generation, source, context)
        .map_err(|error| format!("selected Source preparation: {error:?}"))?;
    let request = SourceCheckRequest {
        snapshot: projection.snapshot().clone(),
        context: projection.context().clone(),
        entry: entry.into(),
        limits: SourceCheckLimits::default(),
    };
    projection
        .project(&request)
        .map_err(|error| format!("selected Source check: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::check_selected_source;
    use conduit_body::{Body, ResidentPlot};
    use conduit_body_make::{propose_checked_workset, CheckedWorksetCandidate};

    #[test]
    fn resident_chat_replacement_preserves_body_and_clock_in_the_proposal() {
        let source = include_str!("../../../../plots/body-chat/committed-speech.conduit");
        let entry = "resident-body-chat";
        let report = check_selected_source("host/proposal-proof", 1, source, entry).unwrap();
        let checked = report
            .candidate
            .checked_plot_id
            .as_deref()
            .unwrap_or_else(|| panic!("resident Chat source refused: {:?}", report.diagnostics));
        let chat = ResidentPlot::new(
            report.snapshot.source_document_id.as_str().into(),
            checked.into(),
        );
        let clock = ResidentPlot::new("source/clock".into(), "checked/clock".into());
        let legacy = ResidentPlot::new("source/legacy".into(), "checked/legacy".into());
        let body = Body::born(
            clock.source_document_id.clone(),
            clock.checked_plot_id.clone(),
            1,
            "sign/born".into(),
        )
        .unwrap()
        .admit_plot(legacy.clone(), "sign/admit-legacy".into())
        .unwrap();

        let proposal = propose_checked_workset(
            &body,
            &body.body_id,
            body.workload_revision,
            vec![clock.clone(), chat.clone()],
            Some(CheckedWorksetCandidate {
                snapshot: &report.snapshot,
                context: &report.context,
                report: &report,
            }),
        )
        .unwrap();

        assert_eq!(proposal.expected_body_id, body.body_id);
        assert_eq!(proposal.expected_workload_revision, body.workload_revision);
        assert!(proposal.proposed_workset.contains(&clock));
        assert!(proposal.proposed_workset.contains(&chat));
        assert!(!proposal.proposed_workset.contains(&legacy));
        assert!(body.workset.contains(&legacy));
        let candidate = proposal.candidate_source.unwrap();
        assert_eq!(candidate.entry, entry);
        assert_eq!(candidate.plot, chat);
    }
    #[test]
    fn ordinary_spoken_output_can_join_the_original_clock_and_chat_workset() {
        check_spoken_output_workset("spoken-observed-output");
    }

    #[test]
    fn routed_spoken_output_can_join_the_original_clock_and_chat_workset() {
        check_spoken_output_workset("routed-spoken-output");
    }

    fn check_spoken_output_workset(entry: &str) {
        let source = include_str!("../../../../plots/spoken-reply-output/main.conduit");
        let report = check_selected_source("host/proposal-proof", 1, source, entry).unwrap();
        let checked = report
            .candidate
            .checked_plot_id
            .as_deref()
            .unwrap_or_else(|| panic!("ordinary spoken output refused: {:?}", report.diagnostics));
        let output = ResidentPlot::new(
            report.snapshot.source_document_id.as_str().into(),
            checked.into(),
        );
        let clock = ResidentPlot::new("source/clock".into(), "checked/clock".into());
        let chat = ResidentPlot::new("source/chat".into(), "checked/chat".into());
        let patchbay = ResidentPlot::new("source/patchbay".into(), "checked/patchbay".into());
        let body = Body::born(
            clock.source_document_id.clone(),
            clock.checked_plot_id.clone(),
            1,
            "sign/born".into(),
        )
        .unwrap()
        .admit_plot(chat.clone(), "sign/admit-chat".into())
        .unwrap()
        .admit_plot(patchbay.clone(), "sign/admit-patchbay".into())
        .unwrap();

        let proposal = propose_checked_workset(
            &body,
            &body.body_id,
            body.workload_revision,
            vec![clock.clone(), chat.clone(), patchbay.clone(), output.clone()],
            Some(CheckedWorksetCandidate {
                snapshot: &report.snapshot,
                context: &report.context,
                report: &report,
            }),
        )
        .unwrap();

        assert_eq!(proposal.expected_body_id, body.body_id);
        assert_eq!(proposal.expected_workload_revision, body.workload_revision);
        for retained in [&clock, &chat, &patchbay, &output] {
            assert!(proposal.proposed_workset.contains(retained));
        }
        assert!(!body.workset.contains(&output));
        let candidate = proposal.candidate_source.unwrap();
        assert_eq!(candidate.entry, entry);
        assert_eq!(candidate.plot, output);
    }
}
