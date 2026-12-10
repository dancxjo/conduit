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
    pub(super) connection_limits: &'a BTreeMap<ConnectionEndpoints, ConnectionQueueLimits>,
    pub(super) fore_limits: &'a BTreeMap<ForeBoundaryKey, ConnectionQueueLimits>,
    pub(super) realizations: &'a [conduit_core::RealizationAdvertisement],
    pub(super) resource_observations: &'a [conduit_core::ResourceObservation],
}

impl Owner {
    pub(super) fn current_owner_ambient_grant(
        &self,
    ) -> Result<&conduit_core::AuthorityGrant, String> {
        let host = self.host.advertisement();
        let mut grants = self.host.native_source_planning_grants().filter(|grant| {
            grant.host_id == host.host_id
                && grant.boot_id == host.boot_id
                && grant.contract_id.as_str() == conduit_std_offers::AMBIENT_HOME_SOURCE_AUTHORITY
                && grant.host_call_contract_id.as_str()
                    == conduit_std_offers::AMBIENT_HOME_SOURCE_CALL
        });
        let grant = grants
            .next()
            .ok_or("Owner has no selected Ambient Home source grant")?;
        if grants.next().is_some() {
            return Err("Owner Ambient Home source grant is ambiguous".into());
        }
        Ok(grant)
    }

    fn matches_owner_grant(&self, grant: &conduit_core::AuthorityGrant) -> bool {
        if self
            .current_owner_ambient_grant()
            .is_ok_and(|current| current == grant)
        {
            return true;
        }
        #[cfg(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu",
            feature = "native-model-backing",
        ))]
        if self
            .host
            .selected_ryan_body_grant()
            .is_ok_and(|current| current == *grant)
        {
            return true;
        }
        let id = grant.grant_id.as_str();
        if id.is_empty() || id.len() > 128 {
            return false;
        }
        let audio_grant = match self
            .host
            .advertisement()
            .capabilities
            .iter()
            .find(|capability| capability.capability_id == grant.capability_id)
            .map(|capability| capability.implementation.implementation_id.as_str())
        {
            Some(conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION) => {
                self.host.standing_microphone_authority_grant(id)
            }
            Some(conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION) => {
                self.host.stoppable_microphone_authority_grant(id)
            }
            Some(conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION) => {
                self.host.playback_authority_grant(id)
            }
            Some(conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION) => {
                self.host.continuous_playback_authority_grant(id)
            }
            Some(conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION) => {
                self.host.reply_playback_authority_grant(id)
            }
            Some(conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION) => {
                self.host.observed_reply_playback_authority_grant(id)
            }
            _ => return false,
        };
        audio_grant.is_ok_and(|current| current == *grant)
    }

    #[cfg(test)]
    pub(super) fn plan_fragment_workset(
        &mut self,
        members: &[&StartupMemberSelection],
        plots: &[FragmentPlotSelection<'_>],
        body_time: Option<conduit_core::BodyTimeRequirement>,
        now_millis: u64,
    ) -> Result<(), String> {
        let partitions = self.prepare_fragment_workset(
            &self.session.evidence().body.workset,
            members,
            plots,
            now_millis,
        )?;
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

    pub(super) fn prepare_fragment_workset(
        &self,
        workset: &BodyWorkset,
        members: &[&StartupMemberSelection],
        plots: &[FragmentPlotSelection<'_>],
        now_millis: u64,
    ) -> Result<Vec<BodyPlotPlan>, String> {
        self.require_workset_recovered()?;
        let owner = self.host.advertisement();
        let include_owner = plots.iter().any(|plot| {
            plot.placements
                .by_gear
                .values()
                .any(|placement| placement.host_id == owner.host_id)
        });
        let host_count = members.len() + usize::from(include_owner);
        if self.host.is_playing() || self.session.realization().is_some() || host_count < 2 {
            return Err(
                "multi-host planning requires an idle owner and multiple current members".into(),
            );
        }
        let mut selected_hosts = BTreeSet::<HostId>::new();
        let mut hosts = Vec::with_capacity(host_count);
        if include_owner {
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

        let supplied = BodyWorkset::from_plots(plots.iter().map(|plot| resident(plot.checked)))
            .map_err(debug)?;
        if &supplied != workset {
            return Err("multi-host Sources must cover the retained workset".into());
        }
        let mut planned_hosts = BTreeSet::new();
        let mut partitions = Vec::with_capacity(plots.len());
        for selected in plots {
            if selected.options.authority_grants.iter().any(|grant| {
                !((include_owner && self.matches_owner_grant(grant))
                    || members
                        .iter()
                        .any(|member| member.authority_grants.contains(grant)))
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
                    "multi-host Plan includes a grant outside the selected Owner or member scopes"
                        .into(),
                );
            }
            let checked = selected
                .source
                .expand_named_for_authoring(&selected.checked.expanded.name)?;
            if checked != *selected.checked {
                return Err("multi-host Source differs from the retained checked Plot".into());
            }
            if !selected.connection_limits.is_empty() {
                let endpoints = checked
                    .expanded
                    .connections
                    .iter()
                    .map(|connection| {
                        (
                            &connection.source_gear_id,
                            &connection.source_port_id,
                            &connection.sink_gear_id,
                            &connection.sink_port_id,
                        )
                    })
                    .collect::<BTreeSet<_>>();
                if selected
                    .connection_limits
                    .keys()
                    .any(|(source, output, sink, input)| {
                        !endpoints.contains(&(source, output, sink, input))
                    })
                {
                    return Err("startup member queue names no checked Cord".into());
                }
            }
            let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
                &checked,
                &hosts,
                selected.placements,
                selected.bases,
                selected.options,
                selected.connection_limits,
                selected.fore_limits,
            )
            .map_err(debug)?;
            let plan = conduit_planner::seal_exact_plan_with_selected_realizations(
                plan,
                &hosts,
                selected.realizations,
                selected.resource_observations,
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
            return Err("multi-host Plan does not use the exact selected Host set".into());
        }
        Ok(partitions)
    }
}

fn resident(plot: &conduit_plot::ExpandedAuthoringPlot) -> ResidentPlot {
    ResidentPlot::new(
        plot.expanded.source_document_id.clone(),
        plot.expanded.checked_plot_id.clone(),
    )
}
