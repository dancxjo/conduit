//! Stopped local operator entrance for one explicitly approved proposal.
use super::*;
use clap::Args as ClapArgs;
use conduit_body_make::{BodyWorksetProposalInfoV1, MAX_WORKSET_PROPOSAL_BYTES};
use conduit_core::OfferGeneration;
use conduit_std_host::StdHostConfig;
use std::path::PathBuf;

#[derive(Debug, ClapArgs)]
pub(crate) struct Args {
    #[arg(long)]
    state_dir: PathBuf,
    #[arg(long)]
    proposal: PathBuf,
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
/// Construction stays in the stopped operator entrance under both owner locks.
pub(in crate::durable_host) struct LocalWorksetApproval {
    proposal: BodyWorksetProposalInfoV1,
    source: Option<(String, u64, String)>,
}
impl LocalWorksetApproval {
    pub(in crate::durable_host) fn into_parts(
        self,
    ) -> (BodyWorksetProposalInfoV1, Option<(String, u64, String)>) {
        (self.proposal, self.source)
    }
}

pub(crate) fn run(args: Args) -> Result<(), String> {
    let root = args
        .state_dir
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let _host = owner_lock::acquire(&root)?;
    let _body = owner_lock::body(&root)?;
    let bytes = bounded_read(&args.proposal, MAX_WORKSET_PROPOSAL_BYTES as u64)?;
    if args.approve_sha256 != format!("{:x}", Sha256::digest(&bytes)) {
        return Err("proposal differs from the operator-approved SHA-256".into());
    }
    let proposal: BodyWorksetProposalInfoV1 =
        serde_json::from_slice(&bytes).map_err(|error| format!("workset proposal: {error}"))?;
    let source = match (args.source, args.source_owner, args.source_generation) {
        (None, None, None) if proposal.candidate_source.is_none() => None,
        (Some(path), Some(owner), Some(generation)) if proposal.candidate_source.is_some() => {
            let bytes = bounded_read(&path, conduit_plot::MAXIMUM_PLOT_SOURCE_BYTES as u64)?;
            let source = String::from_utf8(bytes).map_err(|_| "selected Source must be UTF-8")?;
            Some((owner, generation, source))
        }
        _ => {
            return Err(
                "proposal requires an independent selection for exactly its new Source".into(),
            )
        }
    };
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
    let receipt =
        owner::adopt_stopped_workset(&root, host, LocalWorksetApproval { proposal, source })?;
    println!(
        "{}",
        serde_json::to_string(&receipt).map_err(|error| error.to_string())?
    );
    Ok(())
}
