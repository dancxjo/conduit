//! Bounded review request for an installed owner's authenticated local control.
use super::{bounded_read, owner};
use clap::Args as ClapArgs;
use conduit_body_make::{BodyWorksetProposalInfoV1, MAX_WORKSET_PROPOSAL_BYTES};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

#[derive(Debug, ClapArgs)]
pub(crate) struct Args {
    #[arg(long)]
    state_dir: PathBuf,
    #[arg(long)]
    expected_boot: String,
    #[arg(long)]
    expected_offer_generation: u64,
    #[arg(long)]
    proposal: PathBuf,
    /// Exact protected cohort selection for the proposed workset.
    #[arg(long, requires = "approve_cohort_sha256")]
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
    pub(crate) fn into_approval(
        self,
        _authenticated: crate::durable_host_control::AuthenticatedWorksetRequest,
    ) -> Result<LocalWorksetApproval, String> {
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
                if selection.len() as u64 > owner::MAXIMUM_STARTUP_SELECTION_BYTES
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
            String::from_utf8(bounded_read(&path, owner::MAXIMUM_STARTUP_SELECTION_BYTES)?)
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
    crate::durable_host_control::adopt_running_workset(
        &root,
        args.expected_boot,
        args.expected_offer_generation,
        request,
    )
}
