//! Deterministic combined review of a proposed Body workload against Host offers.
pub(super) const STEM_AWAITING_BUILDER: &str = "checked-stem-awaiting-builder";

pub(super) mod browser;
mod patchbay;
#[cfg(test)]
mod patchbay_tests;
pub(super) mod queue_plan;
pub(super) mod resident_fore;

use super::initial_plots::InitialPlotSelection;
use conduit_core::{
    BaseImplementationId, CapabilityId, HostAdvertisement, HostId, ResourceClassId,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct InitialWorkloadReview {
    pub(super) schema: String,
    pub(super) disposition: String,
    pub(super) selected_plot_count: usize,
    pub(super) required_kinds: Vec<String>,
    pub(super) proposed_hosts: Vec<ProposedHost>,
    pub(super) reviewed_realization_count: usize,
    pub(super) body_plan_created: bool,
    pub(super) play_created: bool,
    pub(super) authority_acquired: bool,
    pub(super) resources_acquired: bool,
}

#[derive(Debug)]
pub(super) struct WorkloadReview {
    pub(super) review: InitialWorkloadReview,
    pub(super) required_resources: Vec<RequiredResource>,
    pub(super) required_capabilities: Vec<RequiredCapability>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RequiredResource {
    pub(super) host_id: String,
    pub(super) resource_class_id: String,
    pub(super) units: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RequiredCapability {
    pub(super) host_id: String,
    pub(super) capability_id: String,
    pub(super) active_instances: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ProposedHost {
    pub(super) host_id: String,
    pub(super) boot_id: String,
    pub(super) profile_id: String,
    pub(super) offer_generation: u64,
}

#[cfg(test)]
pub(super) fn review(
    source: &str,
    selection_json: &str,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
) -> Result<WorkloadReview, String> {
    let mut catalogs = super::catalog_preparation::CatalogPreparation::default();
    let checked = super::initial_plots::check_inventory_with_catalogs(source, &mut catalogs)?;
    let (selection, authority) = match hosts {
        [host] => super::pcm_selection::decode(selection_json, &host.host_id, &host.boot_id)?,
        _ => (
            std::borrow::Cow::Borrowed(selection_json),
            super::PlanningAuthority::default(),
        ),
    };
    review_from_inventory(&checked, &selection, hosts, bases, &mut catalogs, authority)
}

pub(super) fn review_from_inventory(
    checked_documents: &[super::initial_plots::CheckedInventoryEntry],
    selection_json: &str,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
    catalogs: &mut super::catalog_preparation::CatalogPreparation,
    authority: super::PlanningAuthority,
) -> Result<WorkloadReview, String> {
    let selected: Vec<InitialPlotSelection> = serde_json::from_str(selection_json)
        .map_err(|_| "initial Plot selection is not an exact identity list".to_string())?;
    if selected.len() > conduit_body::MAX_BODY_PLOTS {
        return Err("initial Plot selection exceeds Body capacity".into());
    }
    let mut required_kinds = BTreeSet::new();
    let mut stem_awaiting_builder = false;
    let mut resource_totals = BTreeMap::<(HostId, ResourceClassId), u32>::new();
    let mut capability_totals = BTreeMap::<(HostId, CapabilityId), u32>::new();

    for selected_plot in &selected {
        let (checked, plot, face) = checked_documents
            .iter()
            .find_map(|entry| {
                entry
                    .checked
                    .plots
                    .iter()
                    .find(|plot| plot.name == selected_plot.name)
                    .map(|plot| (&entry.checked, plot, entry.face))
            })
            .ok_or_else(|| {
                format!(
                    "selected initial Plot {:?} is absent from checked inventory",
                    selected_plot.name
                )
            })?;
        if selected_plot.source_document_id != checked.source_document_id.as_str()
            || selected_plot.checked_plot_id != plot.checked_plot_id.as_str()
        {
            return Err(format!(
                "selected initial Plot {:?} has a stale or substituted exact identity",
                selected_plot.name
            ));
        }
        let (startup, base_profile) = catalogs.get(face)?;
        let mut profile = base_profile.clone();
        crate::installed_browser::catalogs::install_checked_structured_selectors(
            checked,
            &mut profile,
        )?;
        let backs = crate::installed_browser::backs(startup, &profile)?;
        // Resident Patchbay owns an explicit typed Fore. Review the same
        // authored boundary used by Wake; do not erase it to make a closed root.
        let authoring = if !plot.checked_front().inputs().is_empty()
            || !plot.checked_front().outputs().is_empty()
        {
            let authored = conduit_plot::expand_canonical_plot_for_authoring_with_backs(
                checked, &plot.name, &profile, &backs,
            )
            .map_err(|error| format!("expand reviewed resident {:?}: {error:?}", plot.name))?;
            resident_fore::require_resident_fore(&authored)?;
            Some(authored)
        } else {
            None
        };
        let expanded = match &authoring {
            Some(authored) => std::borrow::Cow::Borrowed(&authored.expanded),
            None => std::borrow::Cow::Owned(
                conduit_plot::expand_canonical_plot_with_backs(
                    checked, &plot.name, &profile, &backs,
                )
                .map_err(|error| format!("expand reviewed plot {:?}: {error:?}", plot.name))?,
            ),
        };
        required_kinds.extend(
            expanded
                .gears
                .iter()
                .map(|gear| gear.kind_id.as_str().to_string()),
        );
        // The exact checked Stem Fore may be retained by a Lulled Body.
        // Preparation requires issuer possession from that Body and is planned at Wake.
        if plot.name == "stem/main"
            && expanded.gears.len() == 1
            && expanded.gears[0].kind_id.as_str() == conduit_body_make::stem_runtime::STEM_KIND
            && !hosts
                .iter()
                .flat_map(|host| &host.capabilities)
                .any(|offer| expanded.gears[0].accepts_realization(offer))
        {
            if std::mem::replace(&mut stem_awaiting_builder, true) {
                return Err("Stem was selected more than once".into());
            }
            continue;
        }
        let placements =
            conduit_planner::default_expanded_placements(&expanded, hosts).map_err(|error| {
                format!(
                    "initial workload is unrealizable for {:?}: {error}",
                    plot.name
                )
            })?;
        let admitted = match &authoring {
            Some(authored) => conduit_planner::plan_expanded_authoring_with_activations(
                checked,
                authored,
                &profile,
                &backs,
                hosts,
                &placements,
                bases,
                conduit_planner::PlanningOptions {
                    connection_bases: &BTreeMap::new(),
                    line_candidates: &BTreeMap::new(),
                    connection_item_capacity: 1,
                    connection_byte_capacity: 32,
                    authority_grants: &[],
                    protected_resource_grants: &[],
                    line_offers: &[],
                },
                &resident_fore::fore_bounds(authored),
            )
            .map_err(|error| error.to_string()),
            None => queue_plan::plan(&expanded, hosts, &placements, bases, &[], authority),
        }
        .map_err(|error| {
            format!(
                "initial workload is unrealizable for {:?}: {error}",
                plot.name
            )
        })?;
        if authoring.is_some() {
            resident_fore::require_planned_fore(&admitted)?;
        }
        accumulate_requirements(
            hosts,
            &placements,
            &mut resource_totals,
            &mut capability_totals,
        )?;
    }
    validate_combined_resources(hosts, &resource_totals)?;
    validate_combined_capabilities(hosts, &capability_totals)?;

    Ok(WorkloadReview {
        review: InitialWorkloadReview {
            schema: "conduit.creche/initial-workload-review@1".into(),
            disposition: if stem_awaiting_builder {
                STEM_AWAITING_BUILDER
            } else {
                "realizable"
            }
            .into(),
            selected_plot_count: selected.len(),
            required_kinds: required_kinds.into_iter().collect(),
            proposed_hosts: hosts
                .iter()
                .map(|host| ProposedHost {
                    host_id: host.host_id.as_str().into(),
                    boot_id: host.boot_id.as_str().into(),
                    profile_id: host.profile.as_str().into(),
                    offer_generation: host.offer_generation.0,
                })
                .collect(),
            reviewed_realization_count: selected.len() - usize::from(stem_awaiting_builder),
            body_plan_created: false,
            play_created: false,
            authority_acquired: false,
            resources_acquired: false,
        },
        required_resources: resource_totals
            .into_iter()
            .map(|((host_id, class_id), units)| RequiredResource {
                host_id: host_id.as_str().into(),
                resource_class_id: class_id.as_str().into(),
                units,
            })
            .collect(),
        required_capabilities: capability_totals
            .into_iter()
            .map(
                |((host_id, capability_id), active_instances)| RequiredCapability {
                    host_id: host_id.as_str().into(),
                    capability_id: capability_id.as_str().into(),
                    active_instances,
                },
            )
            .collect(),
    })
}

fn accumulate_requirements(
    hosts: &[HostAdvertisement],
    placements: &conduit_planner::PlacementChoices,
    resource_totals: &mut BTreeMap<(HostId, ResourceClassId), u32>,
    capability_totals: &mut BTreeMap<(HostId, CapabilityId), u32>,
) -> Result<(), String> {
    for placement in placements.by_gear.values() {
        let host = hosts
            .iter()
            .find(|host| host.host_id == placement.host_id)
            .ok_or_else(|| "planned host vanished during combined review".to_string())?;
        let capability = host
            .capabilities
            .iter()
            .find(|capability| capability.capability_id == placement.capability_id)
            .ok_or_else(|| "planned capability vanished during combined review".to_string())?;
        let instances = capability_totals
            .entry((host.host_id.clone(), capability.capability_id.clone()))
            .or_default();
        *instances = instances
            .checked_add(1)
            .ok_or_else(|| "combined capability instance count overflowed".to_string())?;
        for requirement in &capability.resource_requirements {
            let total = resource_totals
                .entry((host.host_id.clone(), requirement.class_id.clone()))
                .or_default();
            *total = total
                .checked_add(requirement.units)
                .ok_or_else(|| "combined resource requirement overflowed".to_string())?;
        }
    }
    Ok(())
}

fn validate_combined_capabilities(
    hosts: &[HostAdvertisement],
    totals: &BTreeMap<(HostId, CapabilityId), u32>,
) -> Result<(), String> {
    for ((host_id, capability_id), required) in totals {
        let host = hosts.iter().find(|host| &host.host_id == host_id).unwrap();
        let capability = host
            .capabilities
            .iter()
            .find(|capability| &capability.capability_id == capability_id)
            .unwrap();
        if *required > u32::from(capability.limits.max_active_instances) {
            return Err(format!(
                "combined initial workload requires {required} active instances of capability {:?} on Host {:?}, above offered limit {}",
                capability_id.as_str(),
                host_id.as_str(),
                capability.limits.max_active_instances,
            ));
        }
    }
    Ok(())
}

fn validate_combined_resources(
    hosts: &[HostAdvertisement],
    totals: &BTreeMap<(HostId, ResourceClassId), u32>,
) -> Result<(), String> {
    for ((host_id, class_id), required) in totals {
        let host = hosts.iter().find(|host| &host.host_id == host_id).unwrap();
        let available: u32 = host
            .resources
            .iter()
            .filter(|resource| &resource.class_id == class_id)
            .try_fold(0_u32, |sum, resource| {
                sum.checked_add(resource.capacity_units)
            })
            .ok_or_else(|| "Host resource capacity overflowed".to_string())?;
        if *required > available {
            return Err(format!(
                "combined initial workload requires {required} units of resource class {:?} on Host {:?}, above offered capacity {available}",
                class_id.as_str(), host_id.as_str()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{BootId, HostId};

    const THREE: &str = concat!(
        include_str!("../../../../../plots/morse-network/main.conduit"),
        "\n",
        include_str!("../../../../../plots/memory-lantern/keyboard-only.conduit"),
        "\n",
        include_str!("../../../../../plots/desk-telegraph/main.conduit"),
    );

    fn selection(source: &str, names: &[&str]) -> String {
        let inventory = crate::creche::initial_plots::reviewed_inventory(source).unwrap();
        serde_json::to_string(
            &names
                .iter()
                .map(|name| {
                    let plot = inventory
                        .plots
                        .iter()
                        .find(|plot| plot.name == *name)
                        .unwrap();
                    InitialPlotSelection {
                        name: plot.name.clone(),
                        source_document_id: plot.source_document_id.clone(),
                        checked_plot_id: plot.checked_plot_id.clone(),
                    }
                })
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    fn browser(host: &str) -> HostAdvertisement {
        crate::installed_browser::advertisement(
            HostId::from(host),
            BootId::from(format!("boot/{host}")),
        )
    }

    #[test]
    fn stem_review_retains_checked_selection_without_claiming_a_builder() {
        let source = include_str!("../../../../../plots/stem/main.conduit");
        let selected = selection(source, &["stem/main"]);
        let hosts = [browser("stem-review")];
        let bases = crate::installed_browser::local_bases();
        let result = review(source, &selected, &hosts, &bases).unwrap();
        assert_eq!(result.review.disposition, STEM_AWAITING_BUILDER);
        assert_eq!(result.review.selected_plot_count, 1);
        assert_eq!(result.review.reviewed_realization_count, 0);
        assert!(!result.review.authority_acquired);
        assert!(!result.review.body_plan_created);
        assert!(result.required_capabilities.is_empty());
        assert!(result.required_resources.is_empty());
        assert!(review(
            source,
            &selection(source, &["stem/main", "stem/main"]),
            &hosts,
            &bases
        )
        .is_err());
    }

    #[test]
    fn zero_and_three_plots_have_one_combined_honest_review() {
        for names in [
            Vec::<&str>::new(),
            vec!["morse_network", "memory_lantern", "desk_telegraph"],
        ] {
            let result = review(
                THREE,
                &selection(THREE, &names),
                &[browser("browser/one")],
                &crate::installed_browser::local_bases(),
            )
            .unwrap();
            assert_eq!(result.review.selected_plot_count, names.len());
            assert_eq!(result.review.reviewed_realization_count, names.len());
            assert!(!result.review.body_plan_created);
            assert!(!result.review.play_created);
            assert!(!result.review.authority_acquired);
            assert!(!result.review.resources_acquired);
            assert!(result.required_resources.iter().all(|item| item.units > 0));
            assert!(result
                .required_capabilities
                .iter()
                .all(|item| item.active_instances > 0));
            let retained = serde_json::to_value(&result.review).unwrap();
            assert!(retained.get("required_resources").is_none());
            assert!(retained.get("required_capabilities").is_none());
        }
    }

    #[test]
    fn reviewed_bundle_resolves_each_selection_against_its_own_checked_document() {
        let source = serde_json::to_string(&serde_json::json!({
            "schema": "conduit.creche/reviewed-plot-bundle@2",
            "plots": [
                { "slug": "morse-network", "source": include_str!("../../../../../plots/morse-network/main.conduit") },
                { "slug": "memory-lantern", "source": include_str!("../../../../../plots/memory-lantern/main.conduit") },
                { "slug": "desk-telegraph", "source": include_str!("../../../../../plots/desk-telegraph/main.conduit") },
            ],
        }))
        .unwrap();
        let selected = selection(
            &source,
            &["morse_network", "memory_lantern", "desk_telegraph"],
        );
        let bases = crate::installed_browser::local_bases();
        let host = super::super::initial_plots::reviewed_browser_host(
            &source,
            "browser/bundle".into(),
            "boot/browser/bundle".into(),
        )
        .unwrap();
        assert!(host.capabilities.iter().any(|offer| {
            offer.implementation.implementation_id.as_str()
                == crate::installed_browser::body_state::IMPLEMENTATION
                && offer.state_retention.is_some_and(|retention| {
                    retention.maximum_lifetime == conduit_core::StateLifetime::Body
                })
        }));
        let result = review(&source, &selected, &[host], &bases).unwrap();
        assert!(
            review(&source, &selected, &[browser("browser/bundle")], &bases)
                .unwrap_err()
                .contains("state/value")
        );
        assert_eq!(result.review.selected_plot_count, 3);
        assert_eq!(result.review.reviewed_realization_count, 3);
    }

    #[test]
    fn missing_capability_and_combined_resource_conflict_are_causal_refusals() {
        let selected = selection(THREE, &["morse_network"]);
        let mut missing = browser("browser/missing");
        missing.capabilities.clear();
        assert!(review(
            THREE,
            &selected,
            &[missing],
            &crate::installed_browser::local_bases(),
        )
        .unwrap_err()
        .contains("unrealizable"));

        let mut scarce = browser("browser/scarce");
        for resource in &mut scarce.resources {
            resource.capacity_units = 1;
        }
        assert!(review(
            THREE,
            &selection(
                THREE,
                &["morse_network", "memory_lantern", "desk_telegraph"],
            ),
            &[scarce],
            &crate::installed_browser::local_bases(),
        )
        .unwrap_err()
        .contains("combined initial workload"));

        let mut instance_limited = browser("browser/instance-limited");
        for capability in &mut instance_limited.capabilities {
            capability.limits.max_active_instances = 1;
        }
        assert!(review(
            THREE,
            &selection(
                THREE,
                &["morse_network", "memory_lantern", "desk_telegraph"],
            ),
            &[instance_limited],
            &crate::installed_browser::local_bases(),
        )
        .unwrap_err()
        .contains("active instances"));
    }

    #[test]
    fn one_body_review_can_select_realizations_across_several_hosts() {
        const DISTRIBUTED: &str = r#"plot clock {
    tick: time/every(1s)
}
plot note {
    value: text/literal("ready")
}"#;
        let mut clock_host = browser("host/clock");
        clock_host
            .capabilities
            .retain(|offer| offer.kind_id.as_str() == conduit_time::TIME_EVERY_KIND);
        let mut text_host = browser("host/text");
        text_host
            .capabilities
            .retain(|offer| offer.kind_id.as_str() == conduit_text::TEXT_LITERAL_KIND);
        let result = review(
            DISTRIBUTED,
            &selection(DISTRIBUTED, &["clock", "note"]),
            &[clock_host, text_host],
            &crate::installed_browser::local_bases(),
        )
        .unwrap();
        assert_eq!(result.review.proposed_hosts.len(), 2);
        assert_eq!(result.review.reviewed_realization_count, 2);
    }
}
