//! Local workset commands. Only the existing stopped Ambient migration
//! holds authority to change retained state. A proposal is descriptive Info.
use super::{ambient_owner_upgrade, bounded_read, installation_read};
use conduit_body::{Body, ResidentPlot};
use conduit_body_make::{
    propose_checked_workset, BodyWorksetProposalInfoV1, CheckedWorksetCandidate,
};
use conduit_plot::{
    SourceCheckInfoV1, SourceCheckLimits, SourceCheckProjection, SourceCheckRequest,
};
use std::path::PathBuf;

#[derive(Debug, clap::Subcommand)]
pub(crate) enum WorksetCommand {
    /// Replace the reviewed legacy Ambient workset on its stopped, Lulled owner.
    MigrateAmbientWorkset {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        expected_body: String,
        #[arg(long)]
        expected_workload_revision: u64,
        /// Admit reviewed Patchbay alongside the already retained Ambient Home.
        #[arg(long)]
        add_patchbay: bool,
        /// Verify private IMAGE preparation without changing the resident workset.
        #[arg(long)]
        prepare_only: bool,
    },
    /// Check a conditional workset change without adopting it or waking the Body.
    ProposeWorkset(Proposal),
}

#[derive(Debug, clap::Args)]
pub(crate) struct Proposal {
    #[arg(long)]
    state_dir: PathBuf,
    #[arg(long)]
    expected_body: String,
    #[arg(long)]
    expected_workload_revision: u64,
    /// Recheck every proposed entry against the complete retained Source inventory.
    /// This performs no journal recovery, equipment preparation, or adoption.
    #[arg(long)]
    check_complete_sources: bool,
    /// Check per-Plot default placement against captured HostAdvertisement JSON.
    /// Repeat in preference order. No live membership, authority or capacity proof.
    #[arg(long, requires = "check_complete_sources", value_name = "FILE")]
    placement_snapshot: Vec<PathBuf>,
    /// Remove one exact resident. Supply a Source as well to replace it.
    #[arg(long, required_unless_present = "source")]
    remove_checked_plot: Option<String>,
    #[arg(long, requires_all = ["source_owner", "source_generation", "entry"])]
    source: Option<PathBuf>,
    #[arg(long, requires = "source")]
    source_owner: Option<String>,
    #[arg(long, requires = "source")]
    source_generation: Option<u64>,
    #[arg(long, requires = "source")]
    entry: Option<String>,
}

impl WorksetCommand {
    pub(crate) fn run(self) -> Result<(), String> {
        match self {
            Self::MigrateAmbientWorkset {
                state_dir,
                expected_body,
                expected_workload_revision,
                prepare_only,
                add_patchbay,
            } => ambient_owner_upgrade::migrate(
                &state_dir,
                &expected_body,
                expected_workload_revision,
                prepare_only,
                add_patchbay,
            ),
            Self::ProposeWorkset(request) => {
                let body = installation_read::retained_body_for_review(&request.state_dir)?;
                let proposal = request.review(&body)?;
                println!(
                    "{}",
                    serde_json::to_string(&proposal).map_err(|e| e.to_string())?
                );
                Ok(())
            }
        }
    }
}

impl Proposal {
    fn review(&self, body: &Body) -> Result<BodyWorksetProposalInfoV1, String> {
        if body.body_id.as_str() != self.expected_body {
            return Err("workset review refused: WrongBody".into());
        }
        if body.workload_revision != self.expected_workload_revision {
            return Err("workset review refused: StaleWorkset".into());
        }
        let mut desired = body.workset.plots().to_vec();
        if let Some(id) = &self.remove_checked_plot {
            let mut matches = desired
                .iter()
                .enumerate()
                .filter(|(_, plot)| plot.checked_plot_id.as_str() == id);
            let Some((index, _)) = matches.next() else {
                return Err("selected checked Plot is absent".into());
            };
            if matches.next().is_some() {
                return Err("selected checked Plot is ambiguous".into());
            }
            desired.remove(index);
        }
        let checked_source = self.check_source()?;
        let report = checked_source.as_ref().map(|(report, _)| report);
        if let Some(report) = report {
            let checked = report
                .candidate
                .checked_plot_id
                .as_deref()
                .ok_or("selected Source did not check")?;
            desired.push(ResidentPlot::new(
                report.snapshot.source_document_id.as_str().into(),
                checked.into(),
            ));
        }
        let proposal = propose_checked_workset(
            body,
            &body.body_id,
            self.expected_workload_revision,
            desired,
            report.map(|report| CheckedWorksetCandidate {
                snapshot: &report.snapshot,
                context: &report.context,
                report,
            }),
        )
        .map_err(|error| format!("workset review refused: {error:?}"))?;
        if self.check_complete_sources {
            let plots = super::owner::review_sources(
                &self.state_dir,
                &body.workset,
                &proposal.proposed_workset,
                self.remove_checked_plot.as_deref(),
                checked_source.map(|(report, source)| (source, report.requested_entry)),
            )?;
            if !self.placement_snapshot.is_empty() {
                check_snapshots(&self.placement_snapshot, &plots)?;
            }
            if installation_read::retained_body_for_review(&self.state_dir)? != *body {
                return Err("workset review refused: StaleWorkset".into());
            }
        }
        Ok(proposal)
    }

    fn check_source(&self) -> Result<Option<(SourceCheckInfoV1, String)>, String> {
        let Some(path) = &self.source else {
            return Ok(None);
        };
        let source = bounded_read(path, conduit_plot::MAXIMUM_PLOT_SOURCE_BYTES as u64)?;
        let source = String::from_utf8(source).map_err(|_| "Source must be UTF-8")?;
        let mut projection = SourceCheckProjection::new(
            self.source_owner.as_deref().ok_or("missing Source owner")?,
            self.source_generation.ok_or("missing Source generation")?,
            &source,
            conduit::source_check_worker::standard_context()?,
        )
        .map_err(|e| format!("Source preparation refused: {e:?}"))?;
        let request = SourceCheckRequest {
            snapshot: projection.snapshot().clone(),
            context: projection.context().clone(),
            entry: self.entry.clone().ok_or("missing Source entry")?,
            limits: SourceCheckLimits::default(),
        };
        projection
            .project(&request)
            .map(|report| Some((report, source)))
            .map_err(|e| format!("Source check refused: {e:?}"))
    }
}

#[cfg(test)]
mod tests;

// Snapshot evidence is local to review. Never include it in the proposal or
// carry choices across the owner's independent preparation boundary.
fn check_snapshots(
    paths: &[PathBuf],
    plots: &[conduit_plot::ExpandedCanonicalPlot],
) -> Result<(), String> {
    if !(1..=conduit_body::MAX_BODY_PARTS).contains(&paths.len()) {
        return Err("placement snapshot count outside Body bounds".into());
    }
    let mut hosts = Vec::<conduit_core::HostAdvertisement>::with_capacity(paths.len());
    for path in paths {
        let bytes = bounded_read(path, 1024 * 1024)?;
        let host: conduit_core::HostAdvertisement = serde_json::from_slice(&bytes)
            .map_err(|e| format!("invalid placement snapshot: {e}"))?;
        if hosts.iter().any(|other| other.host_id == host.host_id) {
            return Err("duplicate Host in placement snapshots".into());
        }
        hosts.push(host);
    }
    let mut refusals = Vec::new();
    for plot in plots {
        if !plot.activations.is_empty() {
            refusals.push(format!("{}: activation placement unsupported", plot.name));
        } else if let Err(error) = conduit_planner::default_expanded_placements(plot, &hosts) {
            refusals.push(format!("{}: {error:?}", plot.name));
        }
    }
    if refusals.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "snapshot placement refused: {}",
            refusals.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workset_snapshot_checks_each_plot_and_refuses_repeated_hosts() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("host.json");
        let paths = std::slice::from_ref(&path);
        let mut host = conduit_std_host::StdHost::new().advertisement().clone();
        let source = crate::plot_source::parse("plot first {\n show: face/text(\"First\")\n \"one\" >> show\n}\nplot second {\n show: face/text(\"Second\")\n \"two\" >> show\n}.").unwrap();
        let plots = ["first", "second"]
            .map(|name| source.expand_named_for_authoring(name).unwrap().expanded);
        std::fs::write(&path, serde_json::to_vec(&host).unwrap()).unwrap();
        check_snapshots(paths, &plots).unwrap();
        assert!(check_snapshots(&[path.clone(), path.clone()], &plots)
            .unwrap_err()
            .contains("duplicate Host"));
        host.capabilities.clear();
        std::fs::write(&path, serde_json::to_vec(&host).unwrap()).unwrap();
        let error = check_snapshots(paths, &plots).unwrap_err();
        assert!(
            error.contains("first")
                && error.contains("second")
                && error.contains("UnknownCapability"),
            "{error}"
        );
        std::fs::write(&path, b"{}").unwrap();
        assert!(check_snapshots(paths, &plots)
            .unwrap_err()
            .contains("invalid placement snapshot"));
        assert!(
            check_snapshots(&vec![path; conduit_body::MAX_BODY_PARTS + 1], &plots)
                .unwrap_err()
                .contains("count")
        );
    }
}
