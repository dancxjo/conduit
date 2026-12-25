use conduit_core::{
    BaseImplementationId, HostAdvertisement, LineOffer, Observation, Plan, PlanFragment,
    DEFAULT_CONNECTION_BYTE_CAPACITY, DEFAULT_CONNECTION_ITEM_CAPACITY,
};
use conduit_planner::{ConnectionQueueLimits, PlacementChoices, PlanningOptions};
use conduit_plot::ExpandedCanonicalPlot;
use conduit_std_host::{load_placements, StdHost, ThreadTimer};
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io::Write;

mod artifact_identity;
mod numerical;

use artifact_identity::{from_std_report, RuntimeArtifactIdentity};

const MAXIMUM_PRODUCT_HOSTS: usize = 16;
const MAXIMUM_PRODUCT_CONNECTION_BASES: usize = 8;

pub(crate) struct ProductExecution {
    pub(crate) advertisements: Vec<HostAdvertisement>,
    pub(crate) line_offers: Vec<LineOffer>,
    pub(crate) plan: Plan,
    pub(crate) observations: Vec<Observation>,
    // The library entrance currently returns its older aggregate execution type;
    // the installed binary consumes these exact identities for artifact retention.
    #[allow(dead_code)]
    pub(crate) active_plays: Vec<conduit_core::ActivePlayIdentity>,
    #[allow(dead_code)]
    pub(crate) sign_identities: Vec<conduit_core::SignIdentity>,
    #[allow(dead_code)]
    pub(crate) routed: Option<Box<conduit_std_host::StdKernelExecutionReport>>,
}

pub(crate) enum ProductRuntime {
    Std(Box<StdHost>),
}

pub(crate) trait ProductLineRuntime {
    fn supports(&self, plan: &Plan) -> bool;
    fn execute(&mut self, plan: &Plan, output: &mut dyn Write) -> Result<Vec<Observation>, String>;
}

impl ProductRuntime {
    pub(crate) fn std(host: StdHost) -> Self {
        Self::Std(Box::new(host))
    }

    fn advertisement(&self) -> &HostAdvertisement {
        match self {
            Self::Std(host) => host.advertisement(),
        }
    }

    fn execute<W: Write>(
        &mut self,
        fragment: PlanFragment,
        output: &mut W,
        control: Option<&conduit_std_host::RunControl>,
    ) -> Result<RuntimeArtifactIdentity, String> {
        match self {
            Self::Std(host) => match control {
                Some(control) => host.run_fragment_attached_controlled_to(
                    fragment,
                    output,
                    &mut ThreadTimer,
                    control,
                ),
                None => host.run_fragment_to(fragment, output, &mut ThreadTimer),
            }
            .and_then(from_std_report),
        }
    }
}

/// The finite current product world used to plan and dispatch one installed run.
///
/// Advertisements are planning truth. Runtime handles are exact local execution
/// capabilities and need not exist for every advertised Host. Connection Bases
/// are admitted explicitly; no Base or Host is reconstructed from Plot meaning.
pub(crate) struct ProductExecutionContext {
    advertisements: Vec<HostAdvertisement>,
    runtimes: Vec<ProductRuntime>,
    connection_bases: Vec<BaseImplementationId>,
    line_offers: Vec<LineOffer>,
    line_runtimes: Vec<Box<dyn ProductLineRuntime>>,
}

impl ProductExecutionContext {
    // Used by the library entrance; the binary compiles this module independently.
    #[allow(dead_code)]
    pub(crate) fn advertisements(&self) -> &[HostAdvertisement] {
        &self.advertisements
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn line_offers(&self) -> &[LineOffer] {
        &self.line_offers
    }
    pub(crate) fn new(
        advertisements: Vec<HostAdvertisement>,
        runtimes: Vec<ProductRuntime>,
        connection_bases: Vec<BaseImplementationId>,
        line_offers: Vec<LineOffer>,
        line_runtimes: Vec<Box<dyn ProductLineRuntime>>,
    ) -> Result<Self, String> {
        if advertisements.is_empty() {
            return Err(
                "product execution context requires at least one host advertisement".into(),
            );
        }
        if advertisements.len() > MAXIMUM_PRODUCT_HOSTS {
            return Err(format!(
                "product execution context exceeds the {MAXIMUM_PRODUCT_HOSTS}-Host limit"
            ));
        }
        if connection_bases.is_empty() {
            return Err("product execution context requires an admitted connection Base".into());
        }
        if connection_bases.len() > MAXIMUM_PRODUCT_CONNECTION_BASES {
            return Err(format!(
                "product execution context exceeds the {MAXIMUM_PRODUCT_CONNECTION_BASES}-Base limit"
            ));
        }

        let mut host_ids = BTreeSet::new();
        for advertisement in &advertisements {
            if !host_ids.insert(advertisement.host_id.clone()) {
                return Err(format!(
                    "duplicate HostId '{}' in product execution context",
                    advertisement.host_id.as_str()
                ));
            }
        }

        let mut runtime_hosts = BTreeSet::new();
        for runtime in &runtimes {
            let runtime_advertisement = runtime.advertisement();
            if !runtime_hosts.insert(runtime_advertisement.host_id.clone()) {
                return Err(format!(
                    "duplicate runtime for HostId '{}'",
                    runtime_advertisement.host_id.as_str()
                ));
            }
            let advertised = advertisements
                .iter()
                .find(|candidate| candidate.host_id == runtime_advertisement.host_id)
                .ok_or_else(|| {
                    format!(
                        "runtime HostId '{}' has no current advertisement",
                        runtime_advertisement.host_id.as_str()
                    )
                })?;
            if advertised != runtime_advertisement {
                return Err(format!(
                    "runtime for HostId '{}' does not match its current advertisement",
                    runtime_advertisement.host_id.as_str()
                ));
            }
        }

        let mut bases = BTreeSet::new();
        for base in &connection_bases {
            if !bases.insert(base.as_str()) {
                return Err(format!("duplicate admitted connection Base '{base:?}'"));
            }
        }

        Ok(Self {
            advertisements,
            runtimes,
            connection_bases,
            line_offers,
            line_runtimes,
        })
    }

    pub(crate) fn plan(
        &self,
        plot: &ExpandedCanonicalPlot,
        placements_path: Option<&str>,
    ) -> Result<Plan, String> {
        let placements = load_placements(placements_path).map_err(|error| error.to_string())?;
        let placements = match placements {
            Some(placements) => placements,
            None => match self.default_placements(plot) {
                Ok(placements) => placements,
                Err(shared_refusal) => {
                    if self.advertisements.len() == 1 && self.line_offers.is_empty() {
                        if let Some(plan) = conduit_planner::plan_closed_numerical_alternatives(
                            plot,
                            &self.advertisements,
                            &self.connection_bases,
                        )
                        .map_err(|e| e.to_string())?
                        {
                            return Ok(plan);
                        }
                    }
                    return Err(shared_refusal);
                }
            },
        };
        self.plan_with_placements(plot, &placements)
    }

    pub(crate) fn default_placements(
        &self,
        plot: &ExpandedCanonicalPlot,
    ) -> Result<PlacementChoices, String> {
        conduit_planner::default_expanded_placements(plot, &self.advertisements)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn plan_with_placements(
        &self,
        plot: &ExpandedCanonicalPlot,
        placements: &PlacementChoices,
    ) -> Result<Plan, String> {
        let connection_limits = plot
            .connections
            .iter()
            .map(|connection| -> Result<_, String> {
                let source = placements
                    .by_gear
                    .get(&connection.source_gear_id)
                    .ok_or_else(|| {
                        format!(
                            "missing placement for '{}'",
                            connection.source_gear_id.as_str()
                        )
                    })?;
                let sink = placements
                    .by_gear
                    .get(&connection.sink_gear_id)
                    .ok_or_else(|| {
                        format!(
                            "missing placement for '{}'",
                            connection.sink_gear_id.as_str()
                        )
                    })?;
                let source_capability = self.capability(source)?;
                let sink_capability = self.capability(sink)?;
                let realization_item_capacity = self
                    .line_item_capacity(source, sink)
                    .unwrap_or(DEFAULT_CONNECTION_ITEM_CAPACITY);
                Ok((
                    (
                        connection.source_gear_id.clone(),
                        connection.source_port_id.clone(),
                        connection.sink_gear_id.clone(),
                        connection.sink_port_id.clone(),
                    ),
                    ConnectionQueueLimits {
                        item_capacity: DEFAULT_CONNECTION_ITEM_CAPACITY
                            .min(source_capability.limits.max_queue_items)
                            .min(sink_capability.limits.max_queue_items)
                            .min(realization_item_capacity),
                        byte_capacity: Self::directional_value_bytes(
                            source_capability,
                            conduit_core::FrontValueLocation::Output(
                                connection.source_port_id.clone(),
                            ),
                            |operation| operation.maximum_output_bytes,
                        )
                        .min(Self::directional_value_bytes(
                            sink_capability,
                            conduit_core::FrontValueLocation::Input(
                                connection.sink_port_id.clone(),
                            ),
                            |operation| operation.maximum_input_bytes,
                        )),
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        conduit_planner::plan_expanded_canonical_with_connection_limits(
            plot,
            &self.advertisements,
            placements,
            &self.connection_bases,
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: DEFAULT_CONNECTION_ITEM_CAPACITY,
                connection_byte_capacity: DEFAULT_CONNECTION_BYTE_CAPACITY,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &self.line_offers,
            },
            &connection_limits,
        )
        .map_err(|error| error.to_string())
    }

    fn capability(
        &self,
        placement: &conduit_planner::PlacementChoice,
    ) -> Result<&conduit_core::CapabilityOffer, String> {
        let host = self
            .advertisements
            .iter()
            .find(|host| host.host_id == placement.host_id)
            .ok_or_else(|| format!("unknown Host '{}'", placement.host_id.as_str()))?;
        host.capabilities
            .iter()
            .find(|capability| capability.capability_id == placement.capability_id)
            .ok_or_else(|| {
                format!(
                    "Host '{}' does not offer capability '{}'",
                    placement.host_id.as_str(),
                    placement.capability_id.as_str()
                )
            })
    }

    /// Exact checked port bounds avoid treating a total queue budget as
    /// equally sized item slots. Legacy ports without a checked value bound
    /// retain their existing finite share; Host Call bounds remain authoritative.
    fn directional_value_bytes(
        capability: &conduit_core::CapabilityOffer,
        location: conduit_core::FrontValueLocation,
        operation_bytes: impl Fn(&conduit_core::HostCallRequirement) -> u32,
    ) -> u32 {
        let directional = capability
            .host_calls
            .iter()
            .map(operation_bytes)
            .filter(|bytes| *bytes > 0)
            .max();
        let checked = capability
            .checked_front()
            .value_contracts()
            .iter()
            .find(|bound| bound.location == location)
            .map(|bound| bound.contract.maximum_bytes);
        directional
            .or(checked)
            .unwrap_or_else(|| {
                capability.limits.max_queue_bytes
                    / u32::from(capability.limits.max_queue_items.max(1))
            })
            .min(capability.limits.max_queue_bytes)
    }

    fn line_item_capacity(
        &self,
        source: &conduit_planner::PlacementChoice,
        sink: &conduit_planner::PlacementChoice,
    ) -> Option<u16> {
        if source.host_id == sink.host_id {
            return None;
        }
        let source_host = self
            .advertisements
            .iter()
            .find(|host| host.host_id == source.host_id)?;
        let sink_host = self
            .advertisements
            .iter()
            .find(|host| host.host_id == sink.host_id)?;
        self.line_offers
            .iter()
            .filter(|offer| {
                offer.binding.source.host_id == source_host.host_id
                    && offer.binding.source.boot_id == source_host.boot_id
                    && offer.binding.sink.host_id == sink_host.host_id
                    && offer.binding.sink.boot_id == sink_host.boot_id
                    && self.connection_bases.contains(&offer.binding.base)
            })
            .map(|offer| offer.binding.limits.maximum_in_flight_items)
            .min()
    }

    // Used by the library entrance; the binary compiles this module independently.
    #[allow(dead_code)]
    pub(crate) fn execute<W: Write>(
        &mut self,
        plan: Plan,
        output: &mut W,
    ) -> Result<ProductExecution, String> {
        self.execute_with_control(plan, output, None)
    }

    pub(crate) fn execute_attached<W: Write>(
        &mut self,
        plan: Plan,
        output: &mut W,
        control: &conduit_std_host::RunControl,
    ) -> Result<ProductExecution, String> {
        self.execute_with_control(plan, output, Some(control))
    }

    fn execute_with_control<W: Write>(
        &mut self,
        plan: Plan,
        output: &mut W,
        control: Option<&conduit_std_host::RunControl>,
    ) -> Result<ProductExecution, String> {
        self.validate_plan(&plan)?;
        let has_remote_line = plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.connections)
            .any(|connection| connection.selected_line.is_some());
        if has_remote_line {
            if control.is_some()
                && plan.completion_policy == conduit_core::PlanCompletionPolicy::Live
            {
                return Err(
                    "interactive quiescent control is not yet available for a remote Line Plan"
                        .into(),
                );
            }
            let mut matching = self
                .line_runtimes
                .iter_mut()
                .filter(|runtime| runtime.supports(&plan))
                .collect::<Vec<_>>();
            if matching.len() != 1 {
                return Err(format!(
                    "planned remote connections require one exact admitted Line runtime; found {}",
                    matching.len()
                ));
            }
            let observations = matching[0].execute(&plan, output)?;
            return Ok(ProductExecution {
                advertisements: self.advertisements.clone(),
                line_offers: self.line_offers.clone(),
                plan,
                observations,
                active_plays: Vec::new(),
                sign_identities: Vec::new(),
                routed: None,
            });
        }
        let mut observations = Vec::new();
        let mut active_plays = Vec::new();
        let mut sign_identities = Vec::new();
        let mut routed = None;
        for fragment in plan.fragments.iter().cloned() {
            let runtime = self
                .runtimes
                .iter_mut()
                .find(|runtime| runtime.advertisement().host_id == fragment.host_id)
                .expect("every runtime was admitted before execution");
            let execution = runtime.execute(fragment, output, control)?;
            if let Some(kernel) = execution.routed {
                if routed.replace(kernel).is_some() {
                    return Err("multiple routed fragment reports".into());
                }
            }
            observations.extend(execution.observations);
            active_plays.extend(execution.active_play);
            sign_identities.extend(execution.sign_identities);
        }
        Ok(ProductExecution {
            advertisements: self.advertisements.clone(),
            line_offers: self.line_offers.clone(),
            plan,
            observations,
            active_plays,
            sign_identities,
            routed,
        })
    }

    pub(crate) fn validate_plan(&self, plan: &Plan) -> Result<(), String> {
        if !conduit_core::verify_plan(plan) {
            return Err("product execution refused an invalid sealed Plan".into());
        }
        for line in plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.connections)
            .flat_map(|connection| &connection.admitted_lines)
        {
            if !self.connection_bases.contains(&line.binding.base) {
                return Err(format!(
                    "Plan selected connection Base '{:?}' outside the execution context",
                    line.binding.base
                ));
            }
        }
        for fragment in &plan.fragments {
            self.validate_fragment_runtime(fragment)?;
        }
        Ok(())
    }

    fn validate_fragment_runtime(&self, fragment: &PlanFragment) -> Result<(), String> {
        let runtime = self
            .runtimes
            .iter()
            .find(|runtime| runtime.advertisement().host_id == fragment.host_id)
            .ok_or_else(|| {
                format!(
                    "planned local fragment for HostId '{}' has no runtime handle",
                    fragment.host_id.as_str()
                )
            })?;
        let advertisement = runtime.advertisement();
        if advertisement.boot_id != fragment.boot_id
            || advertisement.offer_generation != fragment.offer_generation
        {
            return Err(format!(
                "planned fragment for HostId '{}' has stale Boot/offer identity",
                fragment.host_id.as_str()
            ));
        }
        Ok(())
    }
}
