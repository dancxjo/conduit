//! Resolve an explicit cohort selection for an exact checked workset.
use super::super::fragment_planning::{FragmentPlotSelection, PreparedCohortWorkset};
use super::{CohortSelection, Owner, PlotSelection};
use crate::durable_host::owner::retained_source::RetainedPlotSource;
use conduit_body::BodyWorkset;
use conduit_core::BaseImplementationId;
use conduit_planner::PlanningOptions;
use std::collections::BTreeMap;

impl Owner {
    pub(super) fn prepare_cohort_selection(
        &self,
        required_workset: &BodyWorkset,
        sources: &[RetainedPlotSource],
        selection: &CohortSelection,
    ) -> Result<PreparedCohortWorkset, String> {
        if sources.len() != selection.plots.len() {
            return Err("member cohort selections must cover the exact retained workset".into());
        }
        let members: Vec<_> = selection.members.iter().collect();
        let mask_sources = selection
            .masks
            .iter()
            .map(|mask| {
                let source = crate::plot_source::parse(&mask.source)?;
                let checked = source.expand_entry_for_authoring()?;
                if checked.expanded.checked_plot_id != mask.plot.checked_plot_id {
                    return Err(
                        "selected Mask source differs from its checked Plot identity".into(),
                    );
                }
                Ok::<_, String>((source, checked))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let prepared = selection
            .plots
            .iter()
            .chain(selection.masks.iter().map(|mask| &mask.plot))
            .map(PlotSelection::prepare)
            .collect::<Result<Vec<_>, _>>()?;
        let base = [
            BaseImplementationId::from("conduit.base/local@1"),
            BaseImplementationId::from(
                conduit_std_host::remote_cord_sessions::MEMBER_PROTECTED_TCP_BASE,
            ),
        ];
        let owner_is_selected = prepared.iter().any(|plot| {
            plot.placements
                .by_gear
                .values()
                .any(|placement| placement.host_id == self.host.advertisement().host_id)
        });
        let mask_grants = if owner_is_selected && !selection.masks.is_empty() {
            self.host.selected_mask_planning_grants()?
        } else {
            Vec::new()
        };
        let authority: Vec<_> = members
            .iter()
            .flat_map(|item| item.authority_grants.iter())
            .chain(
                self.host
                    .native_source_planning_grants()
                    .filter(|_| owner_is_selected),
            )
            .cloned()
            .chain(mask_grants)
            .collect();
        let protected: Vec<_> = members
            .iter()
            .flat_map(|item| item.protected_resource_grants.iter().cloned())
            .collect();
        let connection_bases = BTreeMap::new();
        let mut choices = Vec::with_capacity(prepared.len());
        let mut choices_iter = prepared.iter();
        let selected_plots = selection.plots.iter().map(|selected: &PlotSelection| {
            let retained = sources
                .iter()
                .find(|source| source.plot.expanded.checked_plot_id == selected.checked_plot_id)
                .ok_or("selected member Plot is absent from the retained workset")?;
            Ok::<_, &str>((selected, &retained.source, &retained.plot, false))
        });
        let selected_masks = selection
            .masks
            .iter()
            .zip(&mask_sources)
            .map(|(selected, (source, checked))| Ok((&selected.plot, source, checked, true)));
        for selected in selected_plots.chain(selected_masks) {
            let (selected, source, checked, mask) = selected?;
            let plan = choices_iter
                .next()
                .ok_or("member Plot choices are incomplete")?;
            choices.push(FragmentPlotSelection {
                mask,
                source,
                checked,
                placements: &plan.placements,
                bases: &base,
                fore_limits: &plan.fore_limits,
                realizations: &selected.realizations,
                resource_observations: &selected.resource_observations,
                connection_limits: &plan.connection_limits,
                options: PlanningOptions {
                    connection_bases: &connection_bases,
                    line_candidates: &plan.line_candidates,
                    connection_item_capacity: selected.queue_items,
                    connection_byte_capacity: selected.queue_bytes,
                    authority_grants: &authority,
                    protected_resource_grants: &protected,
                    line_offers: &plan.line_offers,
                },
            });
        }
        self.prepare_fragment_member_workset(
            required_workset,
            &members,
            &choices,
            selection.body_time.is_some(),
            crate::durable_host::current_time_millis()?,
        )
    }
}
