//! Seal the retained workset against explicit current members and Line offers.
#![allow(dead_code)] // The installed multi-host selection entrance is being connected.

use super::{debug, Owner, StartupMemberSelection};
use conduit_body::{BodyPlotPlan, BodyWorkset, ResidentPlot};
use conduit_core::{BaseImplementationId, HostId, LineSecurity};
use conduit_planner::{
    ConnectionEndpoints, ConnectionQueueLimits, ForeBoundaryKey, PlacementChoices, PlanningOptions,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct FragmentPlotSelection<'a> {
    pub(super) source: &'a crate::plot_source::CanonicalSource,
    pub(super) checked: &'a conduit_plot::ExpandedAuthoringPlot,
    pub(super) placements: &'a PlacementChoices,
    pub(super) bases: &'a [BaseImplementationId],
    pub(super) options: PlanningOptions<'a>,
    pub(super) cord_limits: &'a BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    pub(super) fore_limits: &'a BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
}

impl Owner {
    pub(super) fn plan_fragment_member_workset(
        &mut self,
        members: &[&StartupMemberSelection],
        plots: &[FragmentPlotSelection<'_>],
        body_time: Option<conduit_core::BodyTimeRequirement>,
        now_millis: u64,
    ) -> Result<(), String> {
        self.require_workset_recovered()?;
        if self.host.is_playing() || self.session.realization().is_some() || members.len() < 2 {
            return Err(
                "multi-host planning requires an idle owner and multiple current members".into(),
            );
        }
        let mut selected_hosts = BTreeSet::<HostId>::new();
        let mut hosts = Vec::with_capacity(members.len());
        for item in members {
            self.require_current_native_member(&item.member)?;
            let advertisement = &item.member.host_advertisement;
            item.validate(advertisement, now_millis)?;
            if advertisement.host_id == self.host.advertisement().host_id
                || !selected_hosts.insert(advertisement.host_id.clone())
            {
                return Err(
                    "multi-host selection repeats or includes the coordinating Host".into(),
                );
            }
            hosts.push(advertisement.clone());
        }

        let supplied = BodyWorkset::from_plots(plots.iter().map(|plot| resident(plot.checked)))
            .map_err(debug)?;
        if supplied != self.session.evidence().body.workset {
            return Err("multi-host Sources must cover the retained workset".into());
        }
        let offers_kind = |kind: &str| {
            hosts.iter().any(|host| {
                host.capabilities
                    .iter()
                    .any(|offer| offer.kind_id.as_str() == kind)
            })
        };
        let streaming_recognition = conduit_tongues::STREAMING_SPEECH_RECOGNIZE_KIND;
        let can_refine_recognition = !offers_kind(streaming_recognition)
            && [
                conduit_tongues::SPEECH_WINDOW_TO_CLIP_KIND,
                conduit_tongues::SPEECH_RECOGNIZE_CLIP_KIND,
                conduit_tongues::SPEECH_RESULT_TO_EVENT_STREAM_KIND,
            ]
            .into_iter()
            .all(offers_kind);
        let mut planned_hosts = BTreeSet::new();
        let mut partitions = Vec::with_capacity(plots.len());
        for selected in plots {
            if selected.options.authority_grants.iter().any(|grant| {
                !members
                    .iter()
                    .any(|member| member.authority_grants.contains(grant))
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
                    "multi-host Plan includes a grant outside the selected member scopes".into(),
                );
            }
            let checked = selected
                .source
                .expand_named_for_authoring(&selected.checked.expanded.name)?;
            if checked != *selected.checked {
                return Err("multi-host Source differs from the retained checked Plot".into());
            }
            let checked = if can_refine_recognition
                && checked
                    .expanded
                    .gears
                    .iter()
                    .any(|gear| gear.kind_id.as_str() == streaming_recognition)
            {
                let realized = selected
                    .source
                    .expand_member_recognition_back(&checked.expanded.name)?;
                if resident(&realized) != resident(&checked) {
                    return Err("native recognition Back changed the retained Plot identity".into());
                }
                realized
            } else {
                checked
            };
            let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
                &checked,
                &hosts,
                selected.placements,
                selected.bases,
                selected.options,
                selected.cord_limits,
                selected.fore_limits,
            )
            .map_err(debug)?;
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
            partitions.push(BodyPlotPlan {
                plot: resident(&checked),
                plan,
            });
        }
        if planned_hosts != selected_hosts {
            return Err("multi-host Plan does not use the exact selected member set".into());
        }
        let owner = self.host.advertisement();
        match body_time {
            Some(requirement) => self.session.propose_with_body_time(
                partitions,
                requirement,
                &owner.host_id,
                &owner.boot_id,
            ),
            None => self
                .session
                .propose(partitions, &owner.host_id, &owner.boot_id),
        }
        .map_err(debug)?;
        Ok(())
    }
}

fn resident(plot: &conduit_plot::ExpandedAuthoringPlot) -> ResidentPlot {
    ResidentPlot::new(
        plot.expanded.source_document_id.clone(),
        plot.expanded.checked_plot_id.clone(),
    )
}
