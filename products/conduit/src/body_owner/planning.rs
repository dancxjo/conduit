//! Exact planning for the installed owner's retained Source and live Host.
use super::{debug, Owner};
use conduit_body::{BodyPlotPlan, BodyState, BodyWorkset, ResidentPlot};
use conduit_core::{
    port_id, AuthorityGrant, BaseImplementationId, ConnectionTrack, HostAdvertisement,
    PortDirection,
};
use std::collections::BTreeMap;

#[path = "planning/chat.rs"]
pub(super) mod chat;
#[path = "planning/reading_output.rs"]
pub(super) mod reading_output;

impl Owner {
    pub(in super::super) fn set_foreground_plot_name(
        &mut self,
        checked: &conduit_plot::ExpandedAuthoringPlot,
    ) -> Result<(), String> {
        let resident = ResidentPlot::new(
            checked.expanded.source_document_id.clone(),
            checked.expanded.checked_plot_id.clone(),
        );
        if !self.session.evidence().body.workset.contains(&resident) {
            return Err("checked foreground Source is not retained".into());
        }
        if self.resident.as_ref() == Some(&resident) {
            self.set_resident_plot_name(checked)?;
        }
        Ok(())
    }

    #[cfg(test)] // Expanded-only assembly remains a fixture; production owns Source.
    pub(in super::super) fn plan(
        &mut self,
        plot: &conduit_plot::ExpandedAuthoringPlot,
    ) -> Result<(), String> {
        let resident = self.resident.as_ref().ok_or("Body has no resident Plot")?;
        let partition = self.plan_partition(plot, resident)?;
        let hosts = [self.host.advertisement().clone()];
        self.session
            .propose(vec![partition], &hosts[0].host_id, &hosts[0].boot_id)
            .map_err(debug)?;
        Ok(())
    }

    pub(in super::super) fn plan_with_source(
        &mut self,
        source: &crate::plot_source::CanonicalSource,
        plot: &conduit_plot::ExpandedAuthoringPlot,
    ) -> Result<(), String> {
        self.plan_workset_with_sources(&[(source, plot)])
    }

    /// Prepare the complete already-retained workset, never adopt a proposal.
    /// Source and checking context are owned locally; expanded inspection values
    /// cannot replace an independent check. All partitions prepare before a Wake
    /// is published.
    pub(super) fn plan_workset_with_sources(
        &mut self,
        sources: &[(
            &crate::plot_source::CanonicalSource,
            &conduit_plot::ExpandedAuthoringPlot,
        )],
    ) -> Result<(), String> {
        self.plan_workset_for_wake(sources, None)
    }

    pub(super) fn plan_workset_for_wake(
        &mut self,
        sources: &[(
            &crate::plot_source::CanonicalSource,
            &conduit_plot::ExpandedAuthoringPlot,
        )],
        chime: Option<&AuthorityGrant>,
    ) -> Result<(), String> {
        let partitions =
            self.prepare_partitions(&self.session.evidence().body.workset, sources, chime)?;
        let advertised = self.host.advertisement();
        self.session
            .propose(partitions, &advertised.host_id, &advertised.boot_id)
            .map_err(debug)?;
        Ok(())
    }

    pub(super) fn prepare_workset_partitions_for(
        &self,
        workset: &BodyWorkset,
        sources: &[(
            &crate::plot_source::CanonicalSource,
            &conduit_plot::ExpandedAuthoringPlot,
        )],
    ) -> Result<Vec<BodyPlotPlan>, String> {
        self.prepare_partitions(workset, sources, None)
    }

    fn prepare_partitions(
        &self,
        workset: &BodyWorkset,
        sources: &[(
            &crate::plot_source::CanonicalSource,
            &conduit_plot::ExpandedAuthoringPlot,
        )],
        chime: Option<&AuthorityGrant>,
    ) -> Result<Vec<BodyPlotPlan>, String> {
        self.require_workset_recovered()?;
        if self.session.evidence().body.state != BodyState::Lulled
            || self.session.realization().is_some()
        {
            return Err("workset planning requires an idle Lulled owner".into());
        }
        if sources.len() > conduit_body::MAX_BODY_PLOTS {
            return Err("workset Source count exceeds Body capacity".into());
        }
        let supplied = BodyWorkset::from_plots(sources.iter().map(|(_, plot)| {
            ResidentPlot::new(
                plot.expanded.source_document_id.clone(),
                plot.expanded.checked_plot_id.clone(),
            )
        }))
        .map_err(debug)?;
        if &supplied != workset {
            return Err("checked Sources must cover the exact retained Body workset".into());
        }
        let mut partitions = Vec::with_capacity(sources.len());
        for (source, expected) in sources {
            let checked = source.expand_named_for_authoring(&expected.expanded.name)?;
            if &checked != *expected {
                return Err("expanded inspection differs from independently checked Source".into());
            }
            let resident = ResidentPlot::new(
                checked.expanded.source_document_id.clone(),
                checked.expanded.checked_plot_id.clone(),
            );
            partitions.push(self.plan_partition_with_source(
                source,
                &checked,
                &resident,
                self.host.advertisement(),
                chime,
            )?);
        }
        Ok(partitions)
    }

    pub(super) fn plan_partition(
        &self,
        plot: &conduit_plot::ExpandedAuthoringPlot,
        resident: &ResidentPlot,
    ) -> Result<BodyPlotPlan, String> {
        self.plan_partition_for_wake(plot, resident, None)
    }

    fn plan_partition_for_wake(
        &self,
        plot: &conduit_plot::ExpandedAuthoringPlot,
        resident: &ResidentPlot,
        chime: Option<&AuthorityGrant>,
    ) -> Result<BodyPlotPlan, String> {
        let mut grants: Vec<_> = self.host.native_source_planning_grants().cloned().collect();
        if let Some(grant) = chime.filter(|_| {
            plot.expanded
                .gears
                .iter()
                .any(|gear| gear.kind_id.as_str() == conduit_semantic_catalog::STARTUP_CHIME_KIND)
        }) {
            grants.push(grant.clone());
        }
        let hosts = [self.host.advertisement().clone()];
        let mut placement_hosts = hosts.clone();
        let chime_implementation = if chime.is_some() {
            conduit_std_offers::STARTUP_CHIME_IMPLEMENTATION
        } else {
            conduit_std_offers::SILENT_STARTUP_CHIME_IMPLEMENTATION
        };
        placement_hosts[0].capabilities.retain(|offer| {
            offer.kind_id.as_str() != conduit_semantic_catalog::STARTUP_CHIME_KIND
                || offer.implementation.implementation_id.as_str() == chime_implementation
        });
        // Ordinary planning does not attach child Plans for scan/fold/make.
        // Refuse before sealing a deceptively runnable parent-only Body Plan.
        if !plot.expanded.activations.is_empty() {
            return Err("installed Body execution has no activation-aware Plan or Play".into());
        }
        let placements =
            conduit_planner::default_expanded_placements(&plot.expanded, &placement_hosts)
                .map_err(debug)?;
        let mut connection_queues =
            conduit_std_host::ambient_home_observation::ambient_home_connection_limits(
                &plot.expanded,
            );
        #[cfg(target_os = "linux")]
        connection_queues.extend(conduit_std_host::environment_recording_history::environment_recording_history_connection_limits(&plot.expanded)?);
        for connection in &plot.expanded.connections {
            let has_kind = |gear_id, kind| {
                plot.expanded
                    .gears
                    .iter()
                    .any(|gear| &gear.gear_id == gear_id && gear.kind_id.as_str() == kind)
            };
            if connection.source_port_id.as_str() == "pulse"
                && connection.sink_port_id.as_str() == "pulse"
                && has_kind(
                    &connection.source_gear_id,
                    conduit_semantic_catalog::BODY_WAKE_KIND,
                )
                && has_kind(
                    &connection.sink_gear_id,
                    conduit_semantic_catalog::STARTUP_CHIME_KIND,
                )
            {
                connection_queues.insert(
                    (
                        connection.source_gear_id.clone(),
                        connection.source_port_id.clone(),
                        connection.sink_gear_id.clone(),
                        connection.sink_port_id.clone(),
                    ),
                    conduit_planner::ConnectionQueueLimits {
                        item_capacity: 1,
                        byte_capacity: conduit_core::BOOL_ENCODED_LEN as u32,
                    },
                );
            }
        }
        let mut boundaries = BTreeMap::new();
        chat::admit(
            plot,
            &placements,
            &hosts,
            &mut connection_queues,
            &mut boundaries,
        )?;
        let reading =
            reading_output::admit(plot, &self.host, &mut connection_queues, &mut boundaries)?;
        if let Some(reading) = &reading {
            grants.extend(reading.grants.iter().cloned());
        }
        let has_patchbay_owner = match plot.input_bindings.as_slice() {
            [binding]
                if binding.front_port_id.as_str() == "interaction"
                    && binding.gear_port_id.as_str() == "interaction"
                    && binding.track == ConnectionTrack::Payload =>
            {
                plot.expanded.gears.iter().any(|gear| {
                    gear.gear_id == binding.gear_id
                        && gear.kind_id.as_str() == patchbay_application::PATCHBAY_INTERACTION_KIND
                        && gear.kind_contract_revision.as_str()
                            == patchbay_application::PATCHBAY_INTERACTION_REVISION
                })
            }
            _ => false,
        };
        if has_patchbay_owner
            && plot.front.inputs().iter().any(|port| {
                port.port_id.as_str() == "interaction"
                    && port.value_kind.as_str() == conduit_face::FACE_INTERACTION_VALUE_KIND
                    && port.temporal == (conduit_core::PortTemporal::Flow { closes: true })
            })
        {
            boundaries.insert(
                conduit_planner::ForeBoundaryKey {
                    direction: PortDirection::Input,
                    front_port_id: port_id("interaction"),
                    track: ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: conduit_face::MAX_FACE_INTERACTION_BYTES as u32,
                },
            );
        }
        if plot.expanded.source_document_id == super::continuing::alarm_output::reviewed_source_id()
        {
            boundaries.insert(
                conduit_planner::ForeBoundaryKey {
                    direction: PortDirection::Output,
                    front_port_id: port_id("elapsed"),
                    track: ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: conduit_time::TICK_ENCODED_LEN,
                },
            );
        }
        let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
            plot,
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            conduit_planner::PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: conduit_core::DEFAULT_CONNECTION_ITEM_CAPACITY,
                connection_byte_capacity: conduit_core::DEFAULT_CONNECTION_BYTE_CAPACITY,
                authority_grants: &grants,
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &connection_queues,
            &boundaries,
        )
        .map_err(debug)?;
        let plan = if let Some(reading) = reading {
            if !plan.realization_backs.is_empty() {
                return Err("selected spoken output may not discard Plot Back provenance".into());
            }
            conduit_planner::seal_exact_plan_with_selected_realizations(
                plan,
                &hosts,
                &[reading.realization],
                &[reading.resource],
            )
            .map_err(debug)?
        } else {
            plan
        };
        Ok(BodyPlotPlan {
            plot: resident.clone(),
            plan,
        })
    }

    /// Plan the exact retained source when its Host actually advertises an
    /// activation coordinator. The selected scan worker supplies its bounded
    /// ingress only after this exact parent and child Plan are sealed.
    pub(super) fn plan_partition_with_source(
        &self,
        source: &crate::plot_source::CanonicalSource,
        plot: &conduit_plot::ExpandedAuthoringPlot,
        resident: &ResidentPlot,
        advertisement: &HostAdvertisement,
        chime: Option<&AuthorityGrant>,
    ) -> Result<BodyPlotPlan, String> {
        if plot.expanded.activations.is_empty() {
            return self.plan_partition_for_wake(plot, resident, chime);
        }
        let (state_bytes, command_bytes) = match plot.expanded.name.as_str() {
            "todo/main" => {
                super::super::scoped_todo_initial(plot)?.ok_or("Todo scan is missing")?;
                (
                    conduit_todo_plot::STATE_MAX_BYTES,
                    conduit_todo_plot::COMMAND_MAX_BYTES,
                )
            }
            "thermostat/main" => {
                super::super::scoped_thermostat_initial(plot)?
                    .ok_or("Thermostat scan is missing")?;
                (
                    conduit_thermostat_plot::STATE_BYTES,
                    conduit_thermostat_plot::COMMAND_BYTES,
                )
            }
            _ => return Err("installed Body supports no other activation source".into()),
        };
        let expected = ResidentPlot::new(
            plot.expanded.source_document_id.clone(),
            plot.expanded.checked_plot_id.clone(),
        );
        if &expected != resident || self.resident.as_ref() != Some(resident) {
            return Err("checked source differs from the Body's resident Plot".into());
        }
        let document = source.check()?;
        let hosts = [advertisement.clone()];
        let placements =
            conduit_planner::default_expanded_placements(&plot.expanded, &hosts).map_err(debug)?;
        let queue_bytes = (2 * state_bytes + 2 * command_bytes) as u32;
        let boundaries = BTreeMap::from([
            (
                conduit_planner::ForeBoundaryKey {
                    direction: PortDirection::Input,
                    front_port_id: port_id("commands"),
                    track: ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: command_bytes as u32,
                },
            ),
            (
                conduit_planner::ForeBoundaryKey {
                    direction: PortDirection::Output,
                    front_port_id: port_id("states"),
                    track: ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: state_bytes as u32,
                },
            ),
        ]);
        let plan = conduit_planner::plan_expanded_authoring_with_activations(
            &document,
            plot,
            source.authoring_catalog(),
            &conduit_plot::CanonicalBackCatalog::new(),
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            conduit_planner::PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: queue_bytes,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
        .map_err(debug)?;
        Ok(BodyPlotPlan {
            plot: resident.clone(),
            plan,
        })
    }
}

#[cfg(test)]
#[path = "planning_tests.rs"]
mod tests;
