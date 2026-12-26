//! Checked whole-workset planning and preparation-local exact Back selection.
use super::*;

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
        (evidence, None),
        source,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
    )
}

/// Conditional revision planning reuses the ordinary catalog and planner once.
/// Both the exact current and prospective worksets must belong to the reviewed
/// inventory's selected entries (not a hidden helper Plot in a bundle).
pub(crate) fn plan_reviewed_workspace_revision(
    current_and_candidate: (&BodyBiographyEvidence, &BodyBiographyEvidence),
    source: &str,
    observed_hosts: &[conduit_core::HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
) -> Result<Vec<BodyPlotPlan>, String> {
    plan_workspace_plots_checked(
        (current_and_candidate.1, Some(current_and_candidate.0)),
        source,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
    )
}

fn plan_workspace_plots_checked(
    evidence: (&BodyBiographyEvidence, Option<&BodyBiographyEvidence>),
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
        (evidence, None),
        source,
        observed_hosts,
        host,
        boot,
        joined_lines,
        authority,
        super::super::catalog_preparation::CatalogPreparation::with_full_backs_for_test(),
    )
}

#[allow(clippy::too_many_arguments)]
fn plan_workspace_plots_with_catalogs(
    evidence: (&BodyBiographyEvidence, Option<&BodyBiographyEvidence>),
    source: &str,
    observed_hosts: &[HostAdvertisement],
    host: &HostId,
    boot: &BootId,
    joined_lines: &[JoinedLineObservation],
    authority: PlanningAuthority,
    mut catalogs: super::super::catalog_preparation::CatalogPreparation,
) -> Result<Vec<BodyPlotPlan>, String> {
    let inventory =
        super::super::initial_plots::check_inventory_with_catalogs(source, &mut catalogs)?;
    let (evidence, original) = evidence;
    if let Some(original) = original {
        for resident in original
            .body
            .workset
            .plots()
            .iter()
            .chain(evidence.body.workset.plots())
        {
            if !inventory.iter().any(|entry| {
                entry.checked.source_document_id == resident.source_document_id
                    && entry.checked.plots.iter().any(|plot| {
                        plot.checked_plot_id == resident.checked_plot_id
                            && entry
                                .entry_name
                                .as_ref()
                                .is_none_or(|name| name == &plot.name)
                    })
            }) {
                return Err(
                    "reviewed revision lacks an exact current or prospective selected Source entry"
                        .into(),
                );
            }
        }
    }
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
        let prepared = catalogs.get_for_document(face, document)?;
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
