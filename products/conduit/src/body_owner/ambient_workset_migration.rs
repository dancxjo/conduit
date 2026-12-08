//! Stopped migration of the reviewed ambient-resident predecessor to the
//! current combined Ambient Home. No caller-supplied Source becomes executable.
use super::*;
use crate::durable_host::read_installation;
use conduit_core::{BootId, HostId};
use conduit_std_host::StdHost;
use serde::Serialize;

const PREVIOUS_SOURCE: &str = "f04acd10043156eb48eefffd05227d90130578c1dd746ba850273cb4c66ceedf";
const PREVIOUS_CHECKED: &str = "7c51836bbe4e9a935cdbaa35f6a42564543f179fc4adda552746f64a3783ceb4";
const CURRENT_SOURCE: &str = include_str!("../../../../plots/ambient-home/main.conduit");
const ENTRY_NAME: &str = "ambient-resident";

#[derive(Debug, Serialize)]
pub(in crate::durable_host) struct AmbientWorksetMigrationReceipt {
    body_id: conduit_body::BodyId,
    host_id: HostId,
    preparation_boot_id: BootId,
    prior_workload_revision: u64,
    workload_revision: u64,
    prior_plot: ResidentPlot,
    current_plot: ResidentPlot,
    #[serde(skip_serializing_if = "Option::is_none")]
    patchbay: Option<ResidentPlot>,
}

/// Invoke only from the explicitly authorized stopped Root entrance while
/// holding both existing ownership locks. `host` must be the privately
/// prepared current IMAGE; this transaction starts no service, Wake or Play.
pub(in crate::durable_host) fn migrate_stopped_ambient_workset(
    root: &Path,
    host: StdHost,
    expected_body_id: &str,
    expected_workload_revision: u64,
    add_patchbay: bool,
) -> Result<AmbientWorksetMigrationReceipt, String> {
    state::recover(root)?;
    let before = state::load(root)?.ok_or("Ambient migration requires a retained owner Body")?;
    let prior_plot = prior_basis(&before, expected_body_id, expected_workload_revision)?;
    let prior_sources = state::capture_workset_sources(root, &before)?
        .ok_or("Ambient migration requires the complete retained Ambient Source")?;
    if !prior_sources.matches_single_source(&prior_plot.source_document_id, ENTRY_NAME) {
        return Err("retained Ambient Source or entry differs from the reviewed resident".into());
    }

    let installation = read_installation(&root.join("installation.json"))?;
    let manifest = &installation
        .selected_host_configuration
        .as_ref()
        .and_then(|selected| selected.host_image())
        .ok_or("Ambient migration requires the installed checked owner IMAGE")?
        .manifest;
    let image = host
        .image_identity()
        .ok_or("Ambient migration requires an initialized owner IMAGE")?;
    let ad = host.advertisement();
    if ad.host_id.as_str() != installation.host_id
        || image.host_id != ad.host_id
        || image.boot_id != ad.boot_id
        || image.offer_generation != ad.offer_generation
        || image.image_id != manifest.image_id
        || image.build_id != manifest.build_id
        || image.profile_id != manifest.profile_id
    {
        return Err("prepared Ambient migration Host differs from the installed IMAGE".into());
    }
    let host_id = ad.host_id.clone();
    let preparation_boot_id = ad.boot_id.clone();
    let source = crate::plot_source::parse(CURRENT_SOURCE)?;
    let checked = source.expand_named_for_authoring(ENTRY_NAME)?;
    let current_plot = ResidentPlot::new(
        checked.expanded.source_document_id.clone(),
        checked.expanded.checked_plot_id.clone(),
    );

    let patchbay = if add_patchbay {
        if prior_plot != current_plot {
            return Err(
                "Patchbay admission requires the reviewed current Ambient Home resident".into(),
            );
        }
        let source =
            crate::plot_source::parse(include_str!("../../../../plots/patchbay/main.conduit"))?;
        let checked = source.expand_named_for_authoring("patchbay")?;
        Some((source, checked))
    } else {
        if prior_plot.source_document_id.as_str() != PREVIOUS_SOURCE
            || prior_plot.checked_plot_id.as_str() != PREVIOUS_CHECKED
        {
            return Err(
                "Ambient migration predecessor does not match the reviewed installed Plot".into(),
            );
        }
        None
    };

    // Ordinary resume_service rechecks the obsolete Source unconditionally.
    // Resume only the exact retained lifecycle/receipt/admission custody here;
    // the reviewed workset transaction independently plans the new Source.
    let mut owner = Owner::resume(host, before.clone())?;
    owner.restore_execution(root)?;
    // The preparation Boot has its own recorded continuity observation. The
    // transaction still compares with the original retained biography under
    // the stopped Root locks; reentry grants no new membership.
    let mut desired = vec![(&source, &checked)];
    if let Some((source, checked)) = &patchbay {
        desired.push((source, checked));
    }
    owner.commit_ready_workset_revision(root, &before, &desired)?;
    Ok(AmbientWorksetMigrationReceipt {
        body_id: before.body_id,
        host_id,
        preparation_boot_id,
        prior_workload_revision: expected_workload_revision,
        workload_revision: owner.session.evidence().body.workload_revision,
        prior_plot,
        current_plot,
        patchbay: patchbay.map(|(_, checked)| {
            ResidentPlot::new(
                checked.expanded.source_document_id,
                checked.expanded.checked_plot_id,
            )
        }),
    })
}

fn prior_basis(
    before: &BodyBiographyEvidence,
    expected_body_id: &str,
    expected_workload_revision: u64,
) -> Result<ResidentPlot, String> {
    if before.body_id.as_str() != expected_body_id
        || before.body.workload_revision != expected_workload_revision
        || before.body.state != BodyState::Lulled
    {
        return Err(
            "Ambient migration requires the exact current Lulled Body and workload revision".into(),
        );
    }
    let [prior] = before.body.workset.plots() else {
        return Err("Ambient migration requires the one reviewed Ambient resident Plot".into());
    };
    Ok(prior.clone())
}
