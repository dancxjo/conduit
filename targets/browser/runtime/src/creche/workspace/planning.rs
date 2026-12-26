//! Checked whole-workset planning and preparation-local exact Back selection.
use super::*;
#[cfg(all(test, not(target_arch = "wasm32")))]
use crate::owner_face_mask::full_profile_pool::allocation_probe::{workset_phase, WorksetPhase};

pub(crate) fn plan_workspace_plots(
    evidence: &BodyBiographyEvidence,
    source: &str,
    observed_hosts: &[conduit_core::HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
) -> Result<Vec<BodyPlotPlan>, String> {
    plan_workspace_plots_checked(
        evidence,
        source,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
    )
}

/// Plan a private retained Source record using the ordinary planner. The
/// prior and candidate inventories are independently checked with one
/// preparation-local installed catalog owner. They may contain different
/// exact checked/source IDs for the SAME selected entry name.
pub(crate) fn plan_reviewed_workspace_revision(
    original: Option<(&BodyBiographyEvidence, &str)>,
    candidate: (&BodyBiographyEvidence, &str),
    observed_hosts: &[conduit_core::HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
) -> Result<Vec<BodyPlotPlan>, String> {
    let mut catalogs = super::super::catalog_preparation::CatalogPreparation::default();
    if let Some((evidence, source)) = original {
        if evidence.body_id != candidate.0.body_id
            || evidence.body.workload_revision >= candidate.0.body.workload_revision
        {
            return Err("retained revision does not advance the same Body workload".into());
        }
        // Do not retain the old checked AST/registry during candidate
        // preparation. Exact old Source verification is not a grant.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let _phase = workset_phase(WorksetPhase::OldInventory);
        drop(exact_inventory(evidence, source, &mut catalogs)?);
    }
    plan_workspace_plots_with_catalogs(
        candidate.0,
        candidate.1,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
        catalogs,
        true,
    )
}

fn exact_inventory(
    evidence: &BodyBiographyEvidence,
    source: &str,
    catalogs: &mut super::super::catalog_preparation::CatalogPreparation,
) -> Result<Vec<super::super::initial_plots::CheckedInventoryEntry>, String> {
    if source.is_empty() {
        return if evidence.body.workset.plots().is_empty() {
            Ok(Vec::new())
        } else {
            Err("retained workset has no exact selected Source".into())
        };
    }
    let inventory = super::super::initial_plots::check_inventory_with_catalogs(source, catalogs)?;
    let mut count = 0;
    for entry in &inventory {
        for plot in entry.checked.plots.iter().filter(|plot| {
            entry
                .entry_name
                .as_ref()
                .is_none_or(|name| name == &plot.name)
        }) {
            count += 1;
            let resident = conduit_body::ResidentPlot::new(
                entry.checked.source_document_id.clone(),
                plot.checked_plot_id.clone(),
            );
            if !evidence.body.workset.contains(&resident) {
                return Err(
                    "retained workset Source contains an extra or substituted selected entry"
                        .into(),
                );
            }
        }
    }
    if count != evidence.body.workset.len()
        || !evidence.body.workset.plots().iter().all(|resident| {
            inventory.iter().any(|entry| {
                entry.checked.source_document_id == resident.source_document_id
                    && entry.checked.plots.iter().any(|plot| {
                        plot.checked_plot_id == resident.checked_plot_id
                            && entry
                                .entry_name
                                .as_ref()
                                .is_none_or(|name| name == &plot.name)
                    })
            })
        })
    {
        return Err("retained workset Source lacks an exact selected entry".into());
    }
    Ok(inventory)
}

fn plan_workspace_plots_checked(
    evidence: &BodyBiographyEvidence,
    source: &str,
    observed_hosts: &[conduit_core::HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
) -> Result<Vec<BodyPlotPlan>, String> {
    plan_workspace_plots_with_catalogs(
        evidence,
        source,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
        super::super::catalog_preparation::CatalogPreparation::default(),
        false,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(in crate::creche) fn plan_workspace_plots_full_reference(
    evidence: &BodyBiographyEvidence,
    source: &str,
    observed_hosts: &[HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
) -> Result<Vec<BodyPlotPlan>, String> {
    plan_workspace_plots_with_catalogs(
        evidence,
        source,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
        super::super::catalog_preparation::CatalogPreparation::with_full_backs_for_test(),
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn plan_workspace_plots_with_catalogs(
    evidence: &BodyBiographyEvidence,
    source: &str,
    observed_hosts: &[HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
    mut catalogs: super::super::catalog_preparation::CatalogPreparation,
    require_exact: bool,
) -> Result<Vec<BodyPlotPlan>, String> {
    #[cfg(all(test, not(target_arch = "wasm32")))]
    let inventory_phase = workset_phase(WorksetPhase::CandidateInventory);
    let inventory = if require_exact {
        exact_inventory(evidence, source, &mut catalogs)?
    } else {
        super::super::initial_plots::check_inventory_with_catalogs(source, &mut catalogs)?
    };
    #[cfg(all(test, not(target_arch = "wasm32")))]
    drop(inventory_phase);
    #[cfg(all(test, not(target_arch = "wasm32")))]
    let offer_phase = workset_phase(WorksetPhase::HostOffers);
    if !observed_hosts
        .iter()
        .any(|observed| &observed.host_id == host && &observed.boot_id == boot)
    {
        return Err("current browser Host offer was not freshly observed".into());
    }
    let local = super::super::initial_plots::reviewed_browser_host_with_inventory(
        &inventory,
        host.clone(),
        boot.clone(),
        &mut catalogs,
    )?;
    let mut hosts = vec![local];
    hosts.extend(
        observed_hosts
            .iter()
            .filter(|observed| &observed.host_id != host)
            .cloned(),
    );
    hosts.sort_by(|left, right| left.host_id.cmp(&right.host_id));
    let bases = crate::installed_browser::local_bases();
    #[cfg(all(test, not(target_arch = "wasm32")))]
    drop(offer_phase);
    let mut plans = Vec::with_capacity(evidence.body.workset.len());
    for resident in evidence.body.workset.plots() {
        let (document, plot, face) = inventory
            .iter()
            .find_map(|entry| {
                if entry.checked.source_document_id != resident.source_document_id {
                    return None;
                }
                entry
                    .checked
                    .plots
                    .iter()
                    .find(|plot| plot.checked_plot_id == resident.checked_plot_id)
                    .map(|plot| (&entry.checked, plot, entry.face))
            })
            .ok_or("Resident Plot has a stale or missing checked identity")?;
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let catalog_phase = workset_phase(WorksetPhase::PlotCatalog);
        let prepared = catalogs.get_for_document(face, document)?;
        #[cfg(all(test, not(target_arch = "wasm32")))]
        drop(catalog_phase);
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let expansion_phase = workset_phase(WorksetPhase::PlotExpansion);
        let profile = prepared.profile.as_ref();
        let backs = prepared.backs.as_ref();
        if !plot.checked_front().inputs().is_empty() || !plot.checked_front().outputs().is_empty() {
            let authoring = conduit_plot::expand_canonical_plot_for_authoring_with_backs(
                document, &plot.name, profile, backs,
            )
            .map_err(|error| format!("Workspace resident Fore expansion refused: {error:?}"))?;
            if authoring
                .expanded
                .gears
                .iter()
                .any(|gear| gear.kind_id.as_str() == conduit_body_make::stem_runtime::STEM_KIND)
            {
                super::super::review::resident_fore::require_resident_fore(&authoring)?;
            }
            #[cfg(all(test, not(target_arch = "wasm32")))]
            drop(expansion_phase);
            #[cfg(all(test, not(target_arch = "wasm32")))]
            let _phase = workset_phase(WorksetPhase::PlotPlanning);
            let placements =
                conduit_planner::default_expanded_placements(&authoring.expanded, &hosts)
                    .map_err(|error| error.to_string())?;
            let plan = conduit_planner::plan_expanded_authoring_with_activations(
                document,
                &authoring,
                profile,
                backs,
                &hosts,
                &placements,
                &bases,
                conduit_planner::PlanningOptions {
                    connection_bases: &BTreeMap::new(),
                    line_candidates: &BTreeMap::new(),
                    connection_item_capacity: 1,
                    connection_byte_capacity: 32,
                    authority_grants: &[],
                    protected_resource_grants: &[],
                    line_offers: &[],
                },
                &super::super::review::resident_fore::fore_bounds(&authoring),
            )
            .map_err(|error| format!("Workspace resident Fore Plan refused: {error:?}"))?;
            plans.push(BodyPlotPlan {
                plot: resident.clone(),
                plan,
            });
            continue;
        }
        let expanded =
            conduit_plot::expand_canonical_plot_with_backs(document, &plot.name, profile, backs)
                .map_err(|error| format!("Workspace expansion refused: {error:?}"))?;
        #[cfg(all(test, not(target_arch = "wasm32")))]
        drop(expansion_phase);
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let _phase = workset_phase(WorksetPhase::PlotPlanning);
        let placements = conduit_planner::default_expanded_placements(&expanded, &hosts)
            .map_err(|error| error.to_string())?;
        let plan = super::super::review::queue_plan::plan(
            &expanded,
            &hosts,
            &placements,
            &bases,
            joined_lines,
            authority,
        )?;
        plans.push(BodyPlotPlan {
            plot: resident.clone(),
            plan,
        });
    }
    Ok(plans)
}
