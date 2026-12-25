//! Bounded fallback for independent direct closed numerical consumer Cords.
//! This does not expand or duplicate an authored Gear, and never infers a cost
//! ordering from an algorithm name. A shared eligible ordinary Plan wins first.
use super::*;
use crate::{ConnectionEndpoints, ConnectionQueueLimits, PlacementChoice, PlacementChoices};
use alloc::boxed::Box;
use conduit_core::{
    BaseImplementationId, Plan, DEFAULT_CONNECTION_BYTE_CAPACITY, DEFAULT_CONNECTION_ITEM_CAPACITY,
};
use conduit_plot::ExpandedCanonicalPlot;

pub struct ClosedNumericalAlternatives {
    producer: GearId,
    demands: BTreeMap<ConnectionEndpoints, RoutedNumericalDemand>,
}
impl ClosedNumericalAlternatives {
    pub fn producer(&self) -> &GearId {
        &self.producer
    }
    pub fn demands(&self) -> impl Iterator<Item = (&ConnectionEndpoints, &RoutedNumericalDemand)> {
        self.demands.iter()
    }
}
fn marker(contract: &KindSemanticContract) -> bool {
    contract.laws.iter().any(|law|matches!(law,KindSemanticLaw::RealizationRequirement{property_profile,..} if *property_profile==conduit_core::numerical_consumer_demand_profile()))
}
/// Only a finite closed, pure inputless numerical producer whose every outgoing
/// direct Value Cord terminates in a checked consuming law. Unsupported graphs
/// retain the ordinary shared admission/refusal; no explicit demand is dropped.
pub fn closed_numerical_alternatives(
    plot: &ExpandedCanonicalPlot,
) -> Result<Option<ClosedNumericalAlternatives>, PlannerError> {
    if plot.gears.len() < 3
        || plot.gears.len() > MAXIMUM_CONSUMERS + 1
        || plot.connections.len() != plot.gears.len() - 1
        || !plot.activations.is_empty()
        || !plot.shared_pools.is_empty()
        || !plot.realization_backs.is_empty()
    {
        return Ok(None);
    }
    let mut sources = plot
        .gears
        .iter()
        .filter(|g| g.kind_id.as_str() == "math/realize");
    let Some(source) = sources.next() else {
        return Ok(None);
    };
    if sources.next().is_some()
        || !source.inputs.is_empty()
        || source.outputs.len() != 1
        || source.outputs[0].port_id.as_str() != "result"
        || source.outputs[0].temporal != PortTemporal::Value
        || !source.pool_references.is_empty()
        || !source.resource_ports.is_empty()
        || !source.terminal_transductions.is_empty()
    {
        return Ok(None);
    }
    if plot
        .gears
        .iter()
        .filter(|g| g.gear_id != source.gear_id)
        .any(|g| {
            !marker(&g.semantic_contract)
                || g.inputs.len() != 1
                || !g.outputs.is_empty()
                || !g.pool_references.is_empty()
                || !g.resource_ports.is_empty()
        })
    {
        return Ok(None);
    }
    plot.validate_expansion()
        .map_err(|why| PlannerError::InvalidPlotIdentity(why.to_string()))?;
    let mut demands = BTreeMap::new();
    for consumer in plot.gears.iter().filter(|g| g.gear_id != source.gear_id) {
        let input = &consumer.inputs[0];
        let mut routes = plot
            .connections
            .iter()
            .filter(|c| c.sink_gear_id == consumer.gear_id);
        let Some(c) = routes.next() else {
            return Ok(None);
        };
        if routes.next().is_some()
            || c.source_gear_id != source.gear_id
            || c.source_port_id != source.outputs[0].port_id
            || c.sink_port_id != input.port_id
            || c.track != ConnectionTrack::Payload
            || c.temporal != PortTemporal::Value
            || input.temporal != PortTemporal::Value
            || c.value_kind != input.value_kind
            || c.value_kind != source.outputs[0].value_kind
        {
            return Ok(None);
        }
        let policy = declared(
            &consumer.gear_id,
            &consumer.semantic_contract,
            &consumer.configuration,
        )?
        .unwrap_or(NumericalDemandPolicy::Inherited);
        let d = producer_policy(
            &source.gear_id,
            &source.semantic_contract,
            &source.configuration,
            &[(consumer.gear_id.clone(), policy)],
        )?;
        if demands.insert(crate::connection_endpoints(c), d).is_some() {
            return Err(invalid(
                &consumer.gear_id,
                "duplicate independent numerical Cord",
            ));
        }
    }
    Ok(Some(ClosedNumericalAlternatives {
        producer: source.gear_id.clone(),
        demands,
    }))
}

/// Internal exact admitted selection; no arbitrary caller can assert a split.
/// Additional physical placements are determined only by the selected checked Cords.
pub(crate) struct SplitNumericalChoices {
    pub producer: GearId,
    pub by_cord: BTreeMap<ConnectionEndpoints, PlacementChoice>,
}
impl SplitNumericalChoices {
    pub(crate) fn physical_choices(&self) -> impl Iterator<Item = &PlacementChoice> {
        self.by_cord.values().enumerate().filter_map(|(index, c)| {
            (!self.by_cord.values().take(index).any(|prior| prior == c)).then_some(c)
        })
    }
}
fn pure(offer: &CapabilityOffer) -> bool {
    offer.host_calls.is_empty()
        && offer.resource_requirements.is_empty()
        && offer.authority_requirements.is_empty()
        && offer.limits.max_active_instances > 0
        && offer.limits.max_queue_items > 0
        && offer.limits.max_queue_bytes > 0
}
/// This initial fallback is only entered after the ordinary shared selection has
/// actually refused. Hard eligibility first; stable deterministic tie order is
/// not a calibrated cost comparison. A later cost-evidence lane may select a
/// native alternative even when a common offer is admissible.
pub fn plan_closed_numerical_alternatives(
    plot: &ExpandedCanonicalPlot,
    hosts: &[HostAdvertisement],
    bases: &[BaseImplementationId],
) -> Result<Option<Plan>, PlannerError> {
    let Some(scope) = closed_numerical_alternatives(plot)? else {
        return Ok(None);
    };
    let [host] = hosts else { return Ok(None) };
    // Public callers cannot evade an already-admissible ordinary shared choice.
    if crate::default_expanded_placements(plot, hosts).is_ok() {
        return Ok(None);
    }

    let source = plot
        .gears
        .iter()
        .find(|g| g.gear_id == scope.producer)
        .ok_or_else(|| invalid(&scope.producer, "producer missing"))?;
    if host.capabilities.len() > 256 {
        return Err(invalid(
            &source.gear_id,
            "numerical alternative host offer bound",
        ));
    }
    // Verify every candidate witness once before applying each independent
    // consumer's requirement. This is planning admission, not hot execution.
    let mut prepared = Vec::new();
    for offer in host
        .capabilities
        .iter()
        .filter(|o| source.accepts_realization(o) && pure(o))
    {
        if prepared.len() >= 32 {
            return Err(invalid(
                &source.gear_id,
                "numerical alternative candidate bound",
            ));
        }
        let cert = if offer.realization_properties.len() == 1
            && conduit_core::valid_realization_properties(&offer.realization_properties)
        {
            PreparedNumericalRealization::from_property(
                &offer.realization_properties[0],
                &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
            )
            .map(Box::new)
        } else {
            Err(NumericalRealizationRefusal::InvalidCertificate)
        };
        prepared.push((offer, cert));
    }
    let mut by_gear = BTreeMap::new();
    let mut by_cord = BTreeMap::new();
    let mut limits = BTreeMap::new();
    for (endpoints, demand) in scope.demands() {
        let target = plot
            .gears
            .iter()
            .find(|g| g.gear_id == endpoints.2)
            .ok_or_else(|| invalid(&endpoints.2, "numeric consumer missing"))?;
        let mut sinks = host
            .capabilities
            .iter()
            .filter(|o| {
                target.accepts_realization(o)
                    && o.authority_requirements.is_empty()
                    && o.limits.max_active_instances > 0
                    && o.limits.max_queue_items > 0
                    && o.limits.max_queue_bytes > 0
                    && o.resource_requirements
                        .iter()
                        .all(|r| r.protected_role.is_none())
            })
            .collect::<Vec<_>>();
        sinks.sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
        let sink = sinks.first().ok_or_else(|| {
            invalid(
                &target.gear_id,
                "no installed direct consuming offer with ordinary bounded presentation resources",
            )
        })?;
        let mut eligible = Vec::new();
        let mut refusals = Vec::new();
        for (offer, certificate) in &prepared {
            match certificate.as_ref().map_err(|why| *why).and_then(|cert| {
                demand
                    .policy
                    .admits(
                        &demand.request,
                        cert,
                        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
                    )
                    .map_err(Into::into)
            }) {
                Ok(()) => eligible.push(*offer),
                Err(why) => refusals.push((offer.capability_id.clone(), why)),
            }
        }
        // No asserted speed preference; this is functional fallback after a
        // common offer was refused. Do not call lexical choice a cost result.
        eligible.sort_by(|a, b| a.capability_id.cmp(&b.capability_id));
        let chosen = eligible.first().ok_or_else(|| {
            PlannerError::HardRealizationRequirementUnsatisfied(format!(
                "numeric consumer '{}' has no eligible offered realization: {refusals:?}",
                target.gear_id.as_str()
            ))
        })?;
        let choice = |o: &CapabilityOffer| PlacementChoice {
            host_id: host.host_id.clone(),
            capability_id: o.capability_id.clone(),
        };
        by_gear.insert(target.gear_id.clone(), choice(sink));
        by_cord.insert(endpoints.clone(), choice(chosen));
        let bound = crate::checked_connection_value_bytes(
            &source.checked_front(),
            &endpoints.1,
            &target.checked_front(),
            &endpoints.3,
            ConnectionTrack::Payload,
        )
        .ok_or_else(|| {
            invalid(
                &target.gear_id,
                "numeric Cord requires checked byte envelope",
            )
        })?;
        limits.insert(
            endpoints.clone(),
            ConnectionQueueLimits {
                item_capacity: DEFAULT_CONNECTION_ITEM_CAPACITY
                    .min(chosen.limits.max_queue_items)
                    .min(sink.limits.max_queue_items),
                byte_capacity: DEFAULT_CONNECTION_BYTE_CAPACITY
                    .max(bound)
                    .min(chosen.limits.max_queue_bytes)
                    .min(sink.limits.max_queue_bytes),
            },
        );
    }
    let split = SplitNumericalChoices {
        producer: scope.producer,
        by_cord,
    };
    if split.physical_choices().count() > 2
        || plot.gears.len() - 1 + split.physical_choices().count() > 32
    {
        return Err(invalid(
            &split.producer,
            "bounded hosted split has at most two physical alternatives and 32 total placements",
        ));
    }
    if split.physical_choices().count() < 2 {
        return Err(invalid(
            &split.producer,
            "refused shared selection did not produce distinct alternatives",
        ));
    }
    by_gear.insert(
        split.producer.clone(),
        split
            .physical_choices()
            .next()
            .expect("bounded nonempty choices")
            .clone(),
    );
    let choices = PlacementChoices { by_gear };
    let mut plan = crate::validated_planning::plan_borrowed_plot_with_split_numerical(
        crate::planning_input::PlanningInput::from(plot),
        hosts,
        &choices,
        bases,
        crate::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: DEFAULT_CONNECTION_ITEM_CAPACITY,
            connection_byte_capacity: DEFAULT_CONNECTION_BYTE_CAPACITY,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
        Some(&split),
    )?;
    crate::canonical::attach_source_spans(plot, &mut plan)?;
    let plan = conduit_core::seal_plan_with_realization_backs_and_completion(
        conduit_core::PlotIdentity {
            source_document_id: plot.source_document_id.clone(),
            checked_plot_id: plot.checked_plot_id.clone(),
            expanded_plot_id: plot.expanded_plot_id.clone(),
        },
        crate::plan_completion_policy(plot.completion),
        plot.realization_backs.clone(),
        plan.fragments,
    );
    if !conduit_core::verify_plan(&plan) {
        return Err(invalid(
            &split.producer,
            "invalid sealed numerical split Plan",
        ));
    }
    for fragment in &plan.fragments {
        super::validate_numerical_consumer_fragment(fragment)?;
    }
    Ok(Some(plan))
}

/// Independent sealed-fragment checks for the only supported duplicate authored
/// Gear: two pure local physical realizations of the identical closed source.
/// Full Source-to-Cord coverage is separately checked by the route inspector.
pub fn validate_split_fragment(fragment: &PlanFragment) -> Result<bool, PlannerError> {
    let numerical = || {
        fragment
            .placements
            .iter()
            .filter(|g| g.kind_id.as_str() == "math/realize")
    };
    let count = numerical().take(33).count();
    if count < 2 {
        return Ok(false);
    }
    let Some(first) = numerical().take(33).find(|g| {
        numerical()
            .take(33)
            .filter(|candidate| candidate.gear_id == g.gear_id)
            .count()
            > 1
    }) else {
        return Ok(false);
    };
    if count > 32 {
        return Err(invalid(
            &first.gear_id,
            "numerical physical placement bound",
        ));
    }
    let producers = numerical().collect::<Vec<_>>();
    let second = producers
        .iter()
        .copied()
        .find(|g| g.gear_id == first.gear_id && !core::ptr::eq(*g, first))
        .ok_or_else(|| invalid(&first.gear_id, "missing duplicate numerical source"))?;
    let fail = |why| invalid(&first.gear_id, why);
    if fragment.placements.len() > 32
        || !fragment.fore_ports.is_empty()
        || !fragment.states.is_empty()
        || !fragment.shared_pools.is_empty()
        || !fragment.execution_regions.is_empty()
        || !fragment.execution_fusions.is_empty()
        || fragment.plan_fragments.len() != 1
    {
        return Err(fail("unsupported numerical split fragment scope"));
    }
    if producers.len() != 2
        || first.placement_id == second.placement_id
        || first.capability_id == second.capability_id
    {
        return Err(fail(
            "duplicate or unsupported physical numerical realization count",
        ));
    }
    for g in &producers {
        if g.gear_id != first.gear_id
            || g.configuration != first.configuration
            || g.semantic_contract != first.semantic_contract
            || g.kind_contract_revision != first.kind_contract_revision
            || g.source_span != first.source_span
            || g.terminal_transductions != first.terminal_transductions
            || !g.terminal_transductions.is_empty()
            || g.inputs != first.inputs
            || !g.inputs.is_empty()
            || g.outputs != first.outputs
            || g.outputs.len() != 1
            || g.outputs[0].port_id.as_str() != "result"
            || g.host_id != fragment.host_id
            || g.boot_id != fragment.boot_id
            || g.offer_generation != fragment.offer_generation
            || !g.host_calls.is_empty()
            || !g.resources.is_empty()
            || !g.authority.is_empty()
            || !g.pool_references.is_empty()
            || g.base.is_some()
        {
            return Err(fail(
                "physical numerical realizations do not preserve one unchanged pure source",
            ));
        }
        let expected = crate::checked_placement_identity(
            &fragment.checked_plot_id,
            &g.gear_id,
            &g.host_id,
            &g.capability_id,
        );
        if g.placement_id != expected
            || !fragment
                .connections
                .iter()
                .any(|c| c.source_placement_id == g.placement_id)
        {
            return Err(fail("orphan or noncanonical numerical physical placement"));
        }
    }
    let consumers = fragment
        .placements
        .iter()
        .filter(|g| g.kind_id.as_str() != "math/realize");
    if fragment.connections.len() != consumers.clone().count() {
        return Err(fail(
            "split numerical Cord count differs from consumer count",
        ));
    }
    for consumer in consumers {
        if !marker(&consumer.semantic_contract)
            || consumer.inputs.len() != 1
            || !consumer.outputs.is_empty()
            || !consumer.authority.is_empty()
            || !consumer.pool_references.is_empty()
            || consumer.host_id != fragment.host_id
            || consumer.boot_id != fragment.boot_id
            || consumer.offer_generation != fragment.offer_generation
            || consumer.placement_id
                != crate::checked_placement_identity(
                    &fragment.checked_plot_id,
                    &consumer.gear_id,
                    &consumer.host_id,
                    &consumer.capability_id,
                )
            || fragment
                .placements
                .iter()
                .filter(|g| g.gear_id == consumer.gear_id)
                .count()
                != 1
        {
            return Err(fail(
                "split consumer is not an exact unique local direct consuming law",
            ));
        }
        let mut cords = fragment
            .connections
            .iter()
            .filter(|c| c.sink_placement_id == consumer.placement_id);
        let Some(c) = cords.next() else {
            return Err(fail("split consumer Cord missing"));
        };
        let input = &consumer.inputs[0];
        if cords.next().is_some()
            || !producers
                .iter()
                .any(|g| g.placement_id == c.source_placement_id)
            || c.source_port_id != first.outputs[0].port_id
            || c.sink_port_id != input.port_id
            || c.track != ConnectionTrack::Payload
            || c.temporal != PortTemporal::Value
            || c.value_kind != input.value_kind
            || c.value_kind != first.outputs[0].value_kind
            || c.resource.is_some()
            || c.selected_line.is_some()
            || !c.admitted_lines.is_empty()
        {
            return Err(fail(
                "split consumer Cord differs from reviewed direct route",
            ));
        }
        let expected = crate::hash_string(&format!(
            "connection:{}:{}:{}:{}:{}:{}:{}:{}",
            fragment.checked_plot_id.as_str(),
            first.gear_id.as_str(),
            c.source_port_id.as_str(),
            consumer.gear_id.as_str(),
            c.sink_port_id.as_str(),
            c.value_kind.as_str(),
            c.track.as_str(),
            c.temporal.as_str()
        ));
        if c.connection_id.as_str() != expected {
            return Err(fail("split consumer Cord lost authored endpoint identity"));
        }
    }
    Ok(true)
}
