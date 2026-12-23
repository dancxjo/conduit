//! One checked source edit places a play-local Frequency and its outgoing Cord.
use super::*;
use conduit_core::{
    ExpandedPlotId, PortTemporal, QuantityConfigurationValue, Unit, FREQUENCY_INFO_ID,
};

impl PlotEditor {
    pub fn available_frequency_inputs(&self, graph: &PatchbayGraph) -> Vec<String> {
        graph
            .gears
            .iter()
            .filter(|gear| direct_gear_name(&self.open_plot, gear.gear_id.as_str()).is_ok())
            .flat_map(|gear| &gear.inputs)
            .filter(|input| {
                input.descriptor.temporal == PortTemporal::Current
                    && input.descriptor.value_kind.as_str() == FREQUENCY_INFO_ID
                    && !graph
                        .cords
                        .iter()
                        .any(|cord| cord.sink_port == input.identity)
            })
            .map(|input| input.identity.clone())
            .collect()
    }

    pub(crate) fn keep_frequency(
        &mut self,
        revision: u64,
        expanded: &ExpandedPlotId,
        sink: &str,
        frequency: &QuantityConfigurationValue,
    ) -> Result<(), PlotEditorError> {
        self.require_revision(revision)?;
        let graph = self.patchbay_graph_for_authoring(&self.open_plot)?;
        if &graph.expanded_plot_id != expanded {
            return Err(PlotEditorError::StaleGraphBasis);
        }
        if !self
            .available_frequency_inputs(&graph)
            .iter()
            .any(|id| id == sink)
        {
            return Err(PlotEditorError::IncompatiblePorts(
                "Select an unconnected current Frequency input".into(),
            ));
        }
        let invalid = || PlotEditorError::InvalidConfiguration("Enter a positive frequency".into());
        let hz = frequency
            .value()
            .convert(Unit::Hertz)
            .map_err(|_| invalid())?;
        if !hz
            .compare(conduit_core::Quantity::new(0, Unit::Hertz))
            .map_err(|_| invalid())?
            .is_gt()
        {
            return Err(invalid());
        }
        let literal = hz.canonical_literal().map_err(|_| invalid())?;
        let target = direct_port_reference(&self.open_plot, sink, "input")?;
        let plot = self.open_graph_plot()?;
        let identity = format!("plot/{}/gear/pitch", plot.name);
        let name = if plot.items.iter().any(|item| item.identity == identity) {
            unique_gear_name(plot, "pitch")?
        } else {
            "pitch".into()
        };
        let mut candidate = self.source.clone();
        let statement = format!(
            "    {name}: keep Frequency({literal}) for this play\n    {name}.current >> {target}\n"
        );
        candidate.insert_str(plot_close(&self.source, plot)?, &statement);
        // Re-expand both additions together before publishing either one.
        let mut next = self.clone();
        next.apply_candidate(candidate)?;
        next.patchbay_graph_for_authoring(&self.open_plot)?;
        *self = next;
        Ok(())
    }
}
