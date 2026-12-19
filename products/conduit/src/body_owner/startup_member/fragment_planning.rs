//! Seal the retained workset against explicit current members and Line offers.
#![allow(dead_code)] // The installed multi-host selection entrance is being connected.

use super::{Owner, StartupMemberSelection, debug};
use conduit_body::{
    BodyFaceSelector, BodyMaskChainPlan, BodyMaskTopology, BodyPlotPlan, BodyWorkset, ResidentPlot,
};
use conduit_core::{BaseImplementationId, HostId, LineSecurity};
use conduit_planner::{
    ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey, PlacementChoices, PlanningOptions,
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "fragment_planning/recognition_queues.rs"]
mod recognition_queues;

pub(super) struct FragmentPlotSelection<'a> {
    pub(super) mask: bool,
    pub(super) source: &'a crate::plot_source::CanonicalSource,
    pub(super) checked: &'a conduit_plot::ExpandedAuthoringPlot,
    pub(super) placements: &'a PlacementChoices,
    pub(super) bases: &'a [BaseImplementationId],
    pub(super) options: PlanningOptions<'a>,
    pub(super) cord_limits: &'a BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    pub(super) fore_limits: &'a BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
}

pub(super) struct PreparedCohortWorkset {
    partitions: Vec<BodyPlotPlan>,
    masks: Vec<BodyMaskTopology>,
    pub(super) admitted_masks: Vec<conduit_face::PlannedMaskPlot>,
    pub(super) includes_coordinator: bool,
}

impl Owner {
    #[cfg(test)]
    pub(super) fn plan_fragment_member_workset(
        &mut self,
        members: &[&StartupMemberSelection],
        plots: &[FragmentPlotSelection<'_>],
        body_time: Option<conduit_core::BodyTimeRequirement>,
        now_millis: u64,
    ) -> Result<(), String> {
        let partitions = self.prepare_fragment_member_workset(
            &self.session.evidence().body.workset,
            members,
            plots,
            now_millis,
        )?;
        self.propose_fragment_member_plans(partitions, body_time)
    }

    pub(super) fn propose_fragment_member_plans(
        &mut self,
        prepared: PreparedCohortWorkset,
        body_time: Option<conduit_core::BodyTimeRequirement>,
    ) -> Result<(), String> {
        propose_cohort_plan(
            &mut self.session,
            self.host.advertisement(),
            prepared,
            body_time,
        )
    }

    /// Seal only the specified Workset. The caller owns any lifecycle transition.
    pub(super) fn prepare_fragment_member_workset(
        &self,
        required_workset: &BodyWorkset,
        members: &[&StartupMemberSelection],
        plots: &[FragmentPlotSelection<'_>],
        now_millis: u64,
    ) -> Result<PreparedCohortWorkset, String> {
        self.require_workset_recovered()?;
        let owner = self.host.advertisement();
        let includes_coordinator = plots.iter().any(|plot| {
            plot.placements
                .by_gear
                .values()
                .any(|placement| placement.host_id == owner.host_id)
        });
        let host_count = members.len() + usize::from(includes_coordinator);
        if self.host.is_playing() || self.session.realization().is_some() || host_count < 2 {
            return Err(
                "multi-host planning requires an idle owner and multiple current members".into(),
            );
        }
        let mut selected_hosts = BTreeSet::<HostId>::new();
        let mut hosts = Vec::with_capacity(host_count);
        if includes_coordinator {
            selected_hosts.insert(owner.host_id.clone());
            hosts.push(owner.clone());
        }
        for item in members {
            self.require_current_native_member(&item.member)?;
            let advertisement = &item.member.host_advertisement;
            item.validate(advertisement, now_millis)?;
            if advertisement.host_id == owner.host_id
                || !selected_hosts.insert(advertisement.host_id.clone())
            {
                return Err(
                    "multi-host selection repeats or includes the coordinating Host".into(),
                );
            }
            hosts.push(advertisement.clone());
        }

        let supplied = BodyWorkset::from_plots(
            plots
                .iter()
                .filter(|plot| !plot.mask)
                .map(|plot| resident(plot.checked)),
        )
        .map_err(debug)?;
        if &supplied != required_workset {
            return Err("multi-host Sources must cover the retained workset".into());
        }
        let mut planned_hosts = BTreeSet::new();
        let mut partitions = Vec::with_capacity(plots.len());
        let mut chains = Vec::new();
        let mut admitted_masks = Vec::new();
        for selected in plots {
            if selected.options.authority_grants.iter().any(|grant| {
                !(members
                    .iter()
                    .any(|member| member.authority_grants.contains(grant))
                    || (includes_coordinator
                        && self
                            .host
                            .native_source_planning_grants()
                            .any(|selected| selected == grant)))
            }) || selected
                .options
                .protected_resource_grants
                .iter()
                .any(|grant| {
                    !members
                        .iter()
                        .any(|member| member.protected_resource_grants.contains(grant))
                })
            {
                return Err(
                    "multi-host Plan includes a grant outside the selected owner or member scopes"
                        .into(),
                );
            }
            let checked = selected
                .source
                .expand_named_for_authoring(&selected.checked.expanded.name)?;
            if checked != *selected.checked {
                return Err("multi-host Source differs from the retained checked Plot".into());
            }
            let local_only = selected
                .placements
                .by_gear
                .values()
                .all(|placement| placement.host_id == owner.host_id);
            let mut cord_limits = selected.cord_limits.clone();
            let mut fore_limits = selected.fore_limits.clone();
            if !selected.mask {
                recognition_queues::admit(&checked, &mut cord_limits, &mut fore_limits)?;
                super::super::planning::chat::admit(
                    &checked,
                    selected.placements,
                    &hosts,
                    &mut cord_limits,
                    &mut fore_limits,
                )?;
            }
            let mut grants = selected.options.authority_grants.to_vec();
            let speaker = if selected.mask {
                None
            } else if local_only {
                super::super::planning::reading_output::admit(
                    &checked,
                    &self.host,
                    &mut cord_limits,
                    &mut fore_limits,
                )?
                .map(|reading| {
                    for grant in reading.grants {
                        if !grants.contains(&grant) {
                            grants.push(grant);
                        }
                    }
                    (reading.realization, reading.resource)
                })
            } else if super::super::planning::reading_output::admit_queues(
                &checked,
                &mut cord_limits,
                &mut fore_limits,
            )? {
                let placement_host = |kind: &str| {
                    checked
                        .expanded
                        .gears
                        .iter()
                        .find(|gear| gear.kind_id.as_str() == kind)
                        .and_then(|gear| selected.placements.by_gear.get(&gear.gear_id))
                        .map(|placement| &placement.host_id)
                        .ok_or_else(|| format!("spoken route does not select a Host for {kind}"))
                };
                if placement_host(conduit_tongues::SPEECH_SYNTHESIZE_REPLY_EVENTS_KIND)?
                    == &owner.host_id
                {
                    let grant = self.host.reply_streaming_speech_authority_grant()?;
                    if !grants.contains(&grant) {
                        grants.push(grant);
                    }
                }
                let speaker_host =
                    placement_host(conduit_semantic_catalog::AUDIO_OBSERVED_REPLY_PLAY_KIND)?;
                if speaker_host == &owner.host_id {
                    let (grant, realization, resource) =
                        self.host.selected_observed_speaker_for_reading()?;
                    if !grants.contains(&grant) {
                        grants.push(grant);
                    }
                    Some((realization, resource))
                } else {
                    let speaker = members
                        .iter()
                        .find(|member| &member.member.host_advertisement.host_id == speaker_host)
                        .and_then(|member| member.speaker.as_ref())
                        .ok_or("selected member has no current direct speaker observation")?;
                    Some((speaker.realization.clone(), speaker.resource.clone()))
                }
            } else {
                None
            };
            let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
                &checked,
                &hosts,
                selected.placements,
                selected.bases,
                PlanningOptions {
                    authority_grants: &grants,
                    ..selected.options
                },
                &cord_limits,
                &fore_limits,
            )
            .map_err(debug)?;
            let plan = if let Some((realization, resource)) = speaker {
                if !plan.realization_backs.is_empty() {
                    return Err("cohort spoken output may not discard Plot Back provenance".into());
                }
                conduit_planner::seal_exact_plan_with_selected_realizations(
                    plan,
                    &hosts,
                    &[realization],
                    &[resource],
                )
                .map_err(debug)?
            } else {
                plan
            };
            for fragment in &plan.fragments {
                planned_hosts.insert(fragment.host_id.clone());
                for cord in &fragment.connections {
                    if cord.selected_line.is_some()
                        && cord.admitted_lines.iter().any(|line| {
                            line.contract.security != LineSecurity::AuthenticatedEncrypted
                        })
                    {
                        return Err(
                            "multi-host Cord includes a Line without authenticated encryption"
                                .into(),
                        );
                    }
                }
            }
            if selected.mask {
                let standing = checked.front.inputs().iter().any(|port| {
                    port.port_id.as_str() == "face"
                        && port.temporal == (conduit_core::PortTemporal::Flow { closes: true })
                });
                let (mask, admitted) = if standing {
                    let mask = conduit_face::MaskPlot::admit_flow(&checked).map_err(debug)?;
                    let admitted =
                        conduit_face::PlannedMaskPlot::admit_flow(&mask, &plan).map_err(debug)?;
                    (mask, admitted)
                } else {
                    let mask = conduit_face::MaskPlot::admit(&checked).map_err(debug)?;
                    let admitted =
                        conduit_face::PlannedMaskPlot::admit(&mask, &plan).map_err(debug)?;
                    (mask, admitted)
                };
                let placement = admitted
                    .plan
                    .fragments
                    .iter()
                    .flat_map(|fragment| &fragment.placements)
                    .find(|placement| placement.gear_id == mask.face_input.gear_id)
                    .ok_or("selected cohort Mask has no Face placement")?;
                admitted_masks.push(admitted.clone());
                chains.push(BodyMaskChainPlan {
                    stage_placement_ids: vec![placement.placement_id.clone()],
                    plan,
                });
            } else {
                partitions.push(BodyPlotPlan {
                    plot: resident(&checked),
                    plan,
                });
            }
        }
        if planned_hosts != selected_hosts {
            return Err("multi-host Plan does not use the exact selected member set".into());
        }
        let masks = if chains.is_empty() {
            Vec::new()
        } else {
            vec![BodyMaskTopology {
                face: BodyFaceSelector {
                    plot: None,
                    source_placement_id: None,
                },
                chains,
            }]
        };
        Ok(PreparedCohortWorkset {
            partitions,
            masks,
            admitted_masks,
            includes_coordinator,
        })
    }
}

pub(super) fn propose_cohort_plan(
    session: &mut conduit_body::BodyLifecycleSession,
    owner: &conduit_core::HostAdvertisement,
    prepared: PreparedCohortWorkset,
    body_time: Option<conduit_core::BodyTimeRequirement>,
) -> Result<(), String> {
    let PreparedCohortWorkset {
        partitions,
        masks,
        admitted_masks: _,
        includes_coordinator,
    } = prepared;
    if body_time.is_some() && includes_coordinator {
        return Err("coordinator fragment preparation requires an untimed Body Plan".into());
    }
    match body_time {
        Some(_) if !masks.is_empty() => {
            return Err("selected cohort Masks require an untimed Body Plan".into());
        }
        Some(requirement) => {
            session.propose_with_body_time(partitions, requirement, &owner.host_id, &owner.boot_id)
        }
        None => session.propose_with_masks(partitions, masks, &owner.host_id, &owner.boot_id),
    }
    .map_err(debug)?;
    Ok(())
}

fn resident(plot: &conduit_plot::ExpandedAuthoringPlot) -> ResidentPlot {
    ResidentPlot::new(
        plot.expanded.source_document_id.clone(),
        plot.expanded.checked_plot_id.clone(),
    )
}
