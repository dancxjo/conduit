//! Checked direct Value consumer requirements constrain one upstream realization.
//! Bounded separate realizations are handled by the reviewed alternatives module.
use super::*;
use alloc::collections::BTreeMap;
use conduit_core::{
    ConfigurationEntry, ConfigurationValue, ConnectionTrack, GearId, KindConfigurationRule,
    KindSemanticContract, PlanFragment, PortDirection, PortTemporal, NUMERICAL_DEMAND_MAX_WORK,
};
use conduit_plot::CheckedConnection;
const MAXIMUM_CONSUMERS: usize = 32;
pub(crate) mod alternatives;

pub struct RoutedNumericalDemand {
    request: NumericalRealizationRequest,
    policy: NumericalDemandPolicy,
    consumers: Vec<GearId>,
}
impl RoutedNumericalDemand {
    pub fn policy(&self) -> &NumericalDemandPolicy {
        &self.policy
    }
}
pub type RoutedNumericalDemands = BTreeMap<GearId, RoutedNumericalDemand>;
fn invalid(id: &GearId, reason: impl core::fmt::Display) -> PlannerError {
    PlannerError::InvalidHardRealizationRequirement(format!(
        "gear '{}' numerical consumer demand: {reason}",
        id.as_str()
    ))
}
// An explicit law marker is mandatory. Arbitrary matching configuration names
// or structural Values do not make a consumer or imply a producer witness.
fn declared(
    id: &GearId,
    contract: &KindSemanticContract,
    configuration: &[ConfigurationEntry],
) -> Result<Option<NumericalDemandPolicy>, PlannerError> {
    let marker = conduit_core::numerical_consumer_demand_profile();
    let mut laws = contract.laws.iter().filter_map(|law| match law {
        KindSemanticLaw::RealizationRequirement {
            property_profile,
            configuration_key,
        } if *property_profile == marker => Some(configuration_key),
        _ => None,
    });
    let Some(key) = laws.next() else {
        return Ok(None);
    };
    if laws.next().is_some() {
        return Err(invalid(id, "duplicate consuming requirement law"));
    }
    let field = contract
        .configuration
        .iter()
        .find(|f| f.key == *key)
        .ok_or_else(|| invalid(id, "missing checked requirement configuration"))?;
    let KindConfigurationRule::Structured { profile } = &field.rule else {
        return Err(invalid(
            id,
            "consumer policy must have a checked structured Type",
        ));
    };
    let mut entries = configuration.iter().filter(|e| e.key == *key);
    let Some(ConfigurationEntry {
        value: ConfigurationValue::Structured(value),
        ..
    }) = entries.next()
    else {
        return Err(invalid(id, "missing typed consuming policy"));
    };
    if entries.next().is_some() || value.profile() != profile {
        return Err(invalid(id, "ambiguous or foreign consumer policy"));
    }
    let policy = NumericalDemandPolicy::from_configuration(
        value,
        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
    )
    .map_err(|why| invalid(id, format!("{why:?}")))?;
    if policy == NumericalDemandPolicy::Inherited {
        return Ok(None);
    }
    Ok(Some(policy))
}
fn producer_policy(
    id: &GearId,
    contract: &KindSemanticContract,
    configuration: &[ConfigurationEntry],
    consumers: &[(GearId, NumericalDemandPolicy)],
) -> Result<RoutedNumericalDemand, PlannerError> {
    let set = parse_requests(id, contract, configuration)?;
    let [request] = set.legacy.as_slice() else {
        return Err(invalid(
            id,
            "upstream requires exactly one authored numerical source",
        ));
    };
    let own = set.demand.unwrap_or(NumericalDemandPolicy::Inherited);
    let policy = NumericalDemandPolicy::cumulative(
        request,
        core::iter::once(&own).chain(consumers.iter().map(|(_, d)| d)),
        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
    )
    .map_err(|why| {
        invalid(
            id,
            format!("empty or unsupported cumulative consumer requirement: {why:?}"),
        )
    })?;
    Ok(RoutedNumericalDemand {
        request: request.clone(),
        policy,
        consumers: consumers.iter().map(|(id, _)| id.clone()).collect(),
    })
}
/// Derive the requirement from validated checked Cords, not from candidate cost
/// or a guessed source path. A distinct producer or indirect/remote route needs
/// a later reviewed realization arrangement. No demand is dropped silently.
pub fn resolve_numerical_consumers(
    gears: &[CheckedGear],
    connections: &[CheckedConnection],
) -> Result<RoutedNumericalDemands, PlannerError> {
    let mut grouped: BTreeMap<GearId, Vec<(GearId, NumericalDemandPolicy)>> = BTreeMap::new();
    let mut count = 0;
    for consumer in gears {
        let Some(policy) = declared(
            &consumer.gear_id,
            &consumer.semantic_contract,
            &consumer.configuration,
        )?
        else {
            continue;
        };
        count += 1;
        if count > MAXIMUM_CONSUMERS {
            return Err(invalid(&consumer.gear_id, "consumer requirement capacity"));
        }
        let [input] = consumer.inputs.as_slice() else {
            return Err(invalid(
                &consumer.gear_id,
                "requires one exact direct Value input",
            ));
        };
        if input.direction != PortDirection::Input || input.temporal != PortTemporal::Value {
            return Err(invalid(
                &consumer.gear_id,
                "requires one exact active Value input",
            ));
        }
        let mut routes = connections.iter().filter(|c| {
            c.sink_gear_id == consumer.gear_id
                && c.sink_port_id == input.port_id
                && c.track == ConnectionTrack::Payload
        });
        let route = routes
            .next()
            .ok_or_else(|| invalid(&consumer.gear_id, "unbound explicit consumer input"))?;
        if routes.next().is_some()
            || route.temporal != PortTemporal::Value
            || route.value_kind != input.value_kind
        {
            return Err(invalid(
                &consumer.gear_id,
                "ambiguous or unsupported consumer Cord",
            ));
        }
        let source = gears
            .iter()
            .find(|g| g.gear_id == route.source_gear_id)
            .ok_or_else(|| invalid(&consumer.gear_id, "consumer Cord missing producer"))?;
        if source.kind_id.as_str() != "math/realize"
            || route.source_port_id.as_str() != "result"
            || !source.outputs.iter().any(|p| {
                p.port_id == route.source_port_id
                    && p.value_kind == input.value_kind
                    && p.temporal == PortTemporal::Value
            })
        {
            return Err(invalid(
                &consumer.gear_id,
                "consumer requires direct checked math/realize.result",
            ));
        }
        grouped
            .entry(source.gear_id.clone())
            .or_default()
            .push((consumer.gear_id.clone(), policy));
    }
    grouped
        .into_iter()
        .map(|(id, consumers)| {
            let source = gears
                .iter()
                .find(|g| g.gear_id == id)
                .ok_or_else(|| invalid(&id, "producer missing"))?;
            let policy = producer_policy(
                &id,
                &source.semantic_contract,
                &source.configuration,
                &consumers,
            )?;
            Ok((id, policy))
        })
        .collect()
}
pub(crate) fn check_routed(
    offer: &CapabilityOffer,
    demand: Option<&RoutedNumericalDemand>,
) -> Result<(), NumericalRealizationRefusal> {
    let Some(demand) = demand else { return Ok(()) };
    if !conduit_core::valid_realization_properties(&offer.realization_properties) {
        return Err(NumericalRealizationRefusal::InvalidCertificate);
    }
    let property = offer
        .realization_properties
        .iter()
        .find(|p| is_profile(p.profile()))
        .ok_or(NumericalRealizationRefusal::InvalidCertificate)?;
    let mut work = ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK);
    let prepared = PreparedNumericalRealization::from_property(property, &mut work)?;
    demand
        .policy
        .admits(&demand.request, &prepared, &mut work)
        .map_err(Into::into)
}
pub(crate) fn filter_routed<T, F>(
    gear: &CheckedGear,
    candidates: Vec<T>,
    fields: F,
    demands: &RoutedNumericalDemands,
) -> Result<Vec<T>, PlannerError>
where
    F: for<'a> Fn(&'a T) -> (&'a HostAdvertisement, &'a CapabilityOffer),
{
    let Some(demand) = demands.get(&gear.gear_id) else {
        return Ok(candidates);
    };
    if candidates.len() > MAXIMUM_REALIZATION_DECISION_RECORDS {
        return Err(PlannerError::PlannerLimitExceeded(
            "routed numerical candidate capacity".into(),
        ));
    }
    let mut admitted = Vec::new();
    let mut refused = Vec::new();
    for candidate in candidates {
        let (_, offer) = fields(&candidate);
        match check_routed(offer, Some(demand)) {
            Ok(()) => admitted.push(candidate),
            Err(why) => refused.push((offer.capability_id.clone(), why)),
        }
    }
    if admitted.is_empty() {
        return Err(PlannerError::HardRealizationRequirementUnsatisfied(
            format!(
                "gear '{}' has no cumulative numerical realization for consumers {:?}: {refused:?}",
                gear.gear_id.as_str(),
                demand.consumers
            ),
        ));
    }
    Ok(admitted)
}
pub(crate) fn validate_routed_placements(
    gears: &[CheckedGear],
    connections: &[CheckedConnection],
    hosts: &[HostAdvertisement],
    placements: &crate::PlacementChoices,
) -> Result<(), PlannerError> {
    for (producer, demand) in resolve_numerical_consumers(gears, connections)? {
        let choice = placements
            .by_gear
            .get(&producer)
            .ok_or_else(|| invalid(&producer, "producer placement missing"))?;
        for consumer in &demand.consumers {
            let target = placements
                .by_gear
                .get(consumer)
                .ok_or_else(|| invalid(consumer, "consumer placement missing"))?;
            if choice.host_id != target.host_id {
                return Err(invalid(
                    consumer,
                    "remote consumer realization demand unsupported",
                ));
            }
        }
        let offer = hosts
            .iter()
            .find(|h| h.host_id == choice.host_id)
            .and_then(|h| {
                h.capabilities
                    .iter()
                    .find(|o| o.capability_id == choice.capability_id)
            })
            .ok_or_else(|| invalid(&producer, "selected producer offer missing"))?;
        check_routed(offer, Some(&demand)).map_err(|why| {
            PlannerError::HardRealizationRequirementUnsatisfied(format!(
                "gear '{}' selected offer refuses routed numerical demand: {why:?}",
                producer.as_str()
            ))
        })?;
    }
    Ok(())
}

/// Independent pre-Play and inspection truth, from actual sealed placement
/// configuration and its local Cord. The producer certificate is replayed once
/// against the entire cumulative demand, never against a guessed downstream Face.
#[derive(Debug)]
pub struct VerifiedNumericalConsumer {
    pub consumer: GearId,
    pub producer: GearId,
    pub producer_placement: conduit_core::PlacementId,
    pub connection_id: conduit_core::ConnectionId,
    pub cumulative_error: conduit_core::ExactRational,
    pub certified_error: conduit_core::ExactRational,
    pub admitted_work: u64,
    pub admitted_backing: usize,
}
pub fn validate_numerical_consumer_fragment(
    fragment: &PlanFragment,
) -> Result<Vec<VerifiedNumericalConsumer>, PlannerError> {
    let split = alternatives::validate_split_fragment(fragment)?;
    type PlacementId = conduit_core::PlacementId;
    let mut grouped: BTreeMap<
        PlacementId,
        Vec<(GearId, NumericalDemandPolicy, conduit_core::ConnectionId)>,
    > = BTreeMap::new();
    let mut count = 0;
    for consumer in &fragment.placements {
        let policy = match declared(
            &consumer.gear_id,
            &consumer.semantic_contract,
            &consumer.configuration,
        )? {
            Some(policy) => policy,
            None if split && consumer.kind_id.as_str() != "math/realize" => {
                NumericalDemandPolicy::Inherited
            }
            None => continue,
        };
        count += 1;
        if count > MAXIMUM_CONSUMERS {
            return Err(invalid(&consumer.gear_id, "consumer requirement capacity"));
        }
        let [input] = consumer.inputs.as_slice() else {
            return Err(invalid(
                &consumer.gear_id,
                "consumer requires one exact Value input",
            ));
        };
        if input.direction != PortDirection::Input || input.temporal != PortTemporal::Value {
            return Err(invalid(
                &consumer.gear_id,
                "consumer requires direct Value input",
            ));
        }
        let mut routes = fragment.connections.iter().filter(|c| {
            c.sink_placement_id == consumer.placement_id
                && c.sink_port_id == input.port_id
                && c.track == ConnectionTrack::Payload
        });
        let route = routes
            .next()
            .ok_or_else(|| invalid(&consumer.gear_id, "consumer Cord missing"))?;
        if routes.next().is_some()
            || route.selected_line.is_some()
            || !route.admitted_lines.is_empty()
            || route.temporal != PortTemporal::Value
            || route.value_kind != input.value_kind
        {
            return Err(invalid(
                &consumer.gear_id,
                "ambiguous or nonlocal consumer Cord",
            ));
        }
        let source = fragment
            .placements
            .iter()
            .find(|g| g.placement_id == route.source_placement_id)
            .ok_or_else(|| invalid(&consumer.gear_id, "consumer Cord has no local producer"))?;
        if source.kind_id.as_str() != "math/realize"
            || route.source_port_id.as_str() != "result"
            || source.host_id != consumer.host_id
            || source.boot_id != consumer.boot_id
            || !source.outputs.iter().any(|p| {
                p.port_id == route.source_port_id
                    && p.value_kind == input.value_kind
                    && p.temporal == PortTemporal::Value
            })
        {
            return Err(invalid(
                &consumer.gear_id,
                "consumer Cord lacks exact local numerical producer",
            ));
        }
        grouped
            .entry(source.placement_id.clone())
            .or_default()
            .push((
                consumer.gear_id.clone(),
                policy,
                route.connection_id.clone(),
            ));
    }
    let mut verified = Vec::new();
    for (id, consumers) in grouped {
        let source = fragment
            .placements
            .iter()
            .find(|g| g.placement_id == id)
            .ok_or_else(|| invalid(&consumers[0].0, "producer missing"))?;
        let policies = consumers
            .iter()
            .map(|(g, p, _)| (g.clone(), p.clone()))
            .collect::<Vec<_>>();
        let demand = producer_policy(
            &source.gear_id,
            &source.semantic_contract,
            &source.configuration,
            &policies,
        )?;
        if !conduit_core::valid_realization_properties(&source.realization_properties) {
            return Err(invalid(
                &source.gear_id,
                "invalid producer realization properties",
            ));
        }
        let cert = source
            .realization_properties
            .iter()
            .find(|p| is_profile(p.profile()))
            .ok_or_else(|| invalid(&source.gear_id, "producer numerical certificate missing"))?;
        let mut work = ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK);
        let prepared = PreparedNumericalRealization::from_property(cert, &mut work)
            .map_err(|why| invalid(&source.gear_id, format!("producer certificate: {why:?}")))?;
        demand
            .policy
            .admits(&demand.request, &prepared, &mut work)
            .map_err(|why| {
                invalid(
                    &source.gear_id,
                    format!("cumulative selected certificate: {why:?}"),
                )
            })?;
        let limit = demand
            .policy
            .maximum_error(&demand.request, &mut work)
            .map_err(|why| invalid(&source.gear_id, format!("cumulative demand: {why:?}")))?;
        for (consumer, _, connection_id) in consumers {
            verified.push(VerifiedNumericalConsumer {
                consumer,
                producer: source.gear_id.clone(),
                producer_placement: source.placement_id.clone(),
                connection_id,
                cumulative_error: limit,
                certified_error: prepared.maximum_error(),
                admitted_work: demand.policy.admitted_work(),
                admitted_backing: demand.policy.admitted_backing(),
            });
        }
    }
    Ok(verified)
}
