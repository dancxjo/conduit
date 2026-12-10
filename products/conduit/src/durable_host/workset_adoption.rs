//! Stopped local operator entrance for one explicitly approved proposal.
use super::*;
use clap::Args as ClapArgs;
use conduit_body_make::{BodyWorksetProposalInfoV1, MAX_WORKSET_PROPOSAL_BYTES};
use conduit_core::OfferGeneration;
use conduit_std_host::StdHostConfig;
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
    let installation = read_installation(&args.state_dir.join("installation.json"))?;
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
        let checked = report
            .candidate
            .checked_plot_id
            .as_deref()
            .ok_or("selected Source did not check")?;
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

pub(crate) fn check_selected_source(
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

#[derive(Debug, ClapArgs)]
pub(crate) struct Args {
    #[arg(long)]
    state_dir: PathBuf,
    /// Apply through the running owner's local control session.
    #[arg(long, requires_all = ["expected_boot", "expected_offer_generation"])]
    running: bool,
    #[arg(long, requires = "running")]
    expected_boot: Option<String>,
    #[arg(long, requires = "running")]
    expected_offer_generation: Option<u64>,
    #[arg(long)]
    proposal: PathBuf,
    /// Exact protected cohort selection for the proposed workset.
    #[arg(long, requires_all = ["running", "approve_cohort_sha256"])]
    cohort: Option<PathBuf>,
    #[arg(long, requires = "cohort")]
    approve_cohort_sha256: Option<String>,
    /// SHA-256 of the exact proposal reviewed by the local operator.
    #[arg(long)]
    approve_sha256: String,
    /// Independently selected Source for the proposal's one new Plot.
    #[arg(long, requires_all = ["source_owner", "source_generation"])]
    source: Option<PathBuf>,
    #[arg(long, requires = "source")]
    source_owner: Option<String>,
    #[arg(long, requires = "source")]
    source_generation: Option<u64>,
}

/// Affine local approval. The proposal bytes themselves cannot mint this value.
/// Construction follows local control authentication or both stopped-owner locks.
pub(crate) struct LocalWorksetApproval {
    proposal: BodyWorksetProposalInfoV1,
    cohort: Option<owner::CohortSelection>,
    source: Option<(String, u64, String)>,
}
impl LocalWorksetApproval {
    pub(in crate::durable_host) fn into_parts(
        self,
    ) -> (
        BodyWorksetProposalInfoV1,
        Option<(String, u64, String)>,
        Option<owner::CohortSelection>,
    ) {
        (self.proposal, self.source, self.cohort)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorksetAdoptionRequest {
    pub proposal: String,
    pub approve_sha256: String,
    pub source: Option<(String, u64, String)>,
    pub cohort: Option<(String, String)>,
}

impl WorksetAdoptionRequest {
    pub(crate) fn into_approval(self) -> Result<LocalWorksetApproval, String> {
        if self.proposal.len() > MAX_WORKSET_PROPOSAL_BYTES
            || self.approve_sha256 != format!("{:x}", Sha256::digest(self.proposal.as_bytes()))
        {
            return Err(
                "proposal differs from the operator-approved SHA-256 or exceeds its bound".into(),
            );
        }
        let proposal: BodyWorksetProposalInfoV1 = serde_json::from_str(&self.proposal)
            .map_err(|error| format!("workset proposal: {error}"))?;
        match (&proposal.candidate_source, &self.source) {
            (None, None) => {}
            (Some(_), Some((owner, generation, source)))
                if !owner.is_empty()
                    && owner.len() <= conduit_plot::MAX_CHECK_LABEL_BYTES
                    && *generation > 0
                    && source.len() <= conduit_plot::MAXIMUM_PLOT_SOURCE_BYTES => {}
            _ => {
                return Err(
                    "proposal requires an independent selection for exactly its new Source".into(),
                )
            }
        }
        let cohort = self
            .cohort
            .map(|(selection, approved)| {
                if selection.len() > 512 * 1024
                    || approved != format!("{:x}", Sha256::digest(selection.as_bytes()))
                {
                    return Err(
                        "cohort differs from the operator-approved SHA-256 or exceeds its bound"
                            .into(),
                    );
                }
                serde_json::from_str::<owner::CohortSelection>(&selection)
                    .map_err(|error| format!("workset cohort: {error}"))
            })
            .transpose()?;
        Ok(LocalWorksetApproval {
            proposal,
            source: self.source,
            cohort,
        })
    }
}

pub(crate) fn run(args: Args) -> Result<(), String> {
    let root = args
        .state_dir
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let proposal = String::from_utf8(bounded_read(
        &args.proposal,
        MAX_WORKSET_PROPOSAL_BYTES as u64,
    )?)
    .map_err(|_| "workset proposal must be UTF-8")?;
    let source = match (args.source, args.source_owner, args.source_generation) {
        (None, None, None) => None,
        (Some(path), Some(owner), Some(generation)) => Some((
            owner,
            generation,
            String::from_utf8(bounded_read(
                &path,
                conduit_plot::MAXIMUM_PLOT_SOURCE_BYTES as u64,
            )?)
            .map_err(|_| "selected Source must be UTF-8")?,
        )),
        _ => return Err("incomplete independent Source selection".into()),
    };
    let cohort = match (args.cohort, args.approve_cohort_sha256) {
        (None, None) => None,
        (Some(path), Some(digest)) => Some((
            String::from_utf8(bounded_read(&path, 512 * 1024)?)
                .map_err(|_| "workset cohort must be UTF-8")?,
            digest,
        )),
        _ => return Err("incomplete cohort approval".into()),
    };
    let request = WorksetAdoptionRequest {
        proposal,
        approve_sha256: args.approve_sha256,
        source,
        cohort,
    };
    if args.running {
        return crate::durable_host_control::adopt_running_workset(
            &root,
            args.expected_boot.ok_or("missing expected owner Boot")?,
            args.expected_offer_generation
                .ok_or("missing expected owner offer generation")?,
            request,
        );
    }
    let _host = owner_lock::acquire(&root)?;
    let _body = owner_lock::body(&root)?;
    let approval = request.into_approval()?;
    let proposal = &approval.proposal;
    owner::recover_retained_state(&root)?;
    let installation = read_installation(&root.join("installation.json"))?;
    if installation
        .body_state
        .as_ref()
        .is_none_or(|binding| binding.body_id != proposal.expected_body_id.as_str())
        || installation.joined_body_state.is_some()
        || installation.selected_model.is_some()
        || installation.selected_speech.is_some()
        || installation.selected_todo_checkpoint.is_some()
    {
        return Err(
            "workset adoption requires the exact retained original owner and its checked IMAGE"
                .into(),
        );
    }
    let selected = installation
        .selected_host_configuration
        .as_ref()
        .ok_or("workset adoption requires checked installed construction")?;
    if selected.requires_scanout()? || selected.has_residence_source() {
        return Err("workset adoption requires the headless owner IMAGE".into());
    }
    let config = StdHostConfig {
        host_id: installation.host_id.as_str().into(),
        boot_id: fresh_identity("boot/workset-adoption", &installation.host_id)
            .as_str()
            .into(),
        offer_generation: OfferGeneration(1),
    };
    let host = selected.initialize_image(
        config,
        Some((&root, &installation)),
        #[cfg(feature = "native-display")]
        None,
        #[cfg(feature = "native-display")]
        None,
    )?;
    let receipt = owner::adopt_stopped_workset(&root, host, approval)?;
    println!(
        "{}",
        serde_json::to_string(&receipt).map_err(|error| error.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use conduit_body::{BodyBiographyEvidence, BodyState, ResidentPlot};
    use conduit_body_make::{propose_checked_workset, CheckedWorksetCandidate};
    use conduit_plot::{SourceCheckLimits, SourceCheckProjection, SourceCheckRequest};

    #[test]
    fn replacement_proposal_accepts_a_checked_removal_and_new_source() {
        let cli = crate::cli::Cli::try_parse_from([
            "conduit",
            "body",
            "propose-workset",
            "--state-dir",
            "state",
            "--remove-checked-plot",
            "previous-checked-plot",
            "--source",
            "replacement.conduit",
            "--source-owner",
            "operator",
            "--source-generation",
            "1",
            "--entry",
            "replacement",
        ])
        .unwrap();
        let Some(crate::cli::Command::Body {
            command: Some(crate::cli::BodyCommand::ProposeWorkset(args)),
        }) = cli.command
        else {
            panic!("expected a workset proposal")
        };
        assert_eq!(
            args.remove_checked_plot.as_deref(),
            Some("previous-checked-plot")
        );
        assert_eq!(
            args.source.as_deref(),
            Some(Path::new("replacement.conduit"))
        );
    }

    #[test]
    fn stopped_operator_adoption_refuses_substitution_and_reopens_same_body() {
        const SOURCE: &str =
            "plot gamma {\n show: face/text(\"Gamma\")\n \"third output\" >> show\n}";
        let (root, old_owner) = owner::service_workset_fixture();
        drop(old_owner);
        let read_state = || {
            let installation = read_installation(&root.join("installation.json")).unwrap();
            let binding = installation.body_state.as_ref().unwrap();
            let bytes = installation_read::read_checked_biography(binding).unwrap();
            let evidence: BodyBiographyEvidence = serde_json::from_slice(&bytes).unwrap();
            (installation, evidence)
        };
        let (installation, before) = read_state();
        let host = |boot: &str| {
            conduit_std_host::StdHost::new_with_config(StdHostConfig {
                host_id: installation.host_id.as_str().into(),
                boot_id: boot.into(),
                offer_generation: OfferGeneration(1),
            })
        };
        let mut compiler = SourceCheckProjection::new(
            "operator-fixture",
            1,
            SOURCE,
            conduit::source_check_worker::standard_context().unwrap(),
        )
        .unwrap();
        let report = compiler
            .project(&SourceCheckRequest {
                snapshot: compiler.snapshot().clone(),
                context: compiler.context().clone(),
                entry: "gamma".into(),
                limits: SourceCheckLimits::default(),
            })
            .unwrap();
        let gamma = ResidentPlot::new(
            report.snapshot.source_document_id.as_str().into(),
            report.candidate.checked_plot_id.as_deref().unwrap().into(),
        );
        let mut desired = before.body.workset.plots().to_vec();
        desired.push(gamma);
        let proposal = propose_checked_workset(
            &before.body,
            &before.body_id,
            before.body.workload_revision,
            desired,
            Some(CheckedWorksetCandidate {
                snapshot: &report.snapshot,
                context: &report.context,
                report: &report,
            }),
        )
        .unwrap();
        let approval = |source: &str| LocalWorksetApproval {
            proposal: proposal.clone(),
            cohort: None,
            source: Some(("operator-fixture".into(), 1, source.into())),
        };
        let substituted = SOURCE.replace("third output", "substituted output");
        assert!(owner::adopt_stopped_workset(
            &root,
            host("boot/refused-workset"),
            approval(&substituted)
        )
        .is_err());
        assert_eq!(read_state().1, before);
        owner::adopt_stopped_workset(&root, host("boot/approved-workset"), approval(SOURCE))
            .unwrap();
        let (_, adopted) = read_state();
        assert_eq!(adopted.body_id, before.body_id);
        assert_eq!(
            adopted.body.workload_revision,
            before.body.workload_revision + 1
        );
        assert_eq!(adopted.body.workset, proposal.proposed_workset);
        assert_eq!(adopted.body.state, BodyState::Lulled);
        assert!(owner::adopt_stopped_workset(
            &root,
            host("boot/replayed-workset"),
            approval(SOURCE)
        )
        .is_err());
        assert_eq!(read_state().1, adopted);
        let reopened = owner::resume_service(host("boot/reopened-workset"), &root).unwrap();
        drop(reopened);
        std::fs::remove_dir_all(root).unwrap();
    }
}
