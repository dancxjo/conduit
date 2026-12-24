//! Per-Play custody of a selected qualified producer's actual Host Call input.
use super::{program_from_placement, qualified, PureExpressionHost};
use crate::numerical_fore::QualifiedRecordRefusal;
use conduit_core::{
    ConnectionTrack, ExactNumericRefusal, ExactNumericWork, NearQuantityEvidenceRefusal,
    PlanFragment, PlannedGear, PortTemporal, RationalQuantity, RationalQuantityRefusal,
    ValueConstraint, ValueConstraintRefusal,
};
use conduit_kernel::ValueRef;
use conduit_plot::PortableExpressionEvaluationRefusal as Refusal;

struct Consumer {
    producer: usize,
    limit: RationalQuantity,
    replay: qualified::PreparedQualifiedReplay,
}

#[derive(Clone, Copy)]
struct Witness {
    value: ValueRef,
    producer: usize,
    incoming: [u8; 32],
}

pub(in crate::installed_std) struct Custody {
    consumers: Vec<Option<Box<Consumer>>>,
    producers: Vec<bool>,
    slots: Vec<Option<Witness>>,
}

// A dedicated process-local preparation profile funds two maximum-sized
// independent replay readers plus the bounded node/value-reference tables.
// Smaller actual checked producer preparations can admit more than two readers
// within the same byte ceiling. This is not the value store, the measurement
// pool, or an assertion of Planner-wide physical resource admission.
const CONSUMER_INLINE_BYTES: usize =
    core::mem::size_of::<Consumer>() - core::mem::size_of::<qualified::PreparedQualifiedReplay>();
const fn metadata_bytes(nodes: usize, value_items: usize) -> usize {
    core::mem::size_of::<Custody>()
        + nodes * (core::mem::size_of::<Option<Box<Consumer>>>() + core::mem::size_of::<bool>())
        + value_items * core::mem::size_of::<Option<Witness>>()
}
const PROFILE_REPLAY_BYTES: usize = 2
    * (qualified::PreparedQualifiedReplay::maximum_retained_backing_bytes()
        + CONSUMER_INLINE_BYTES)
    + metadata_bytes(super::super::MAX_NODES, u16::MAX as usize);

fn producer<'a>(
    fragment: &'a PlanFragment,
    placement: &PlannedGear,
) -> Result<(usize, &'a PlannedGear), String> {
    let [port] = placement.inputs.as_slice() else {
        return Err("qualified consumer must have one Value input".into());
    };
    let mut cords = fragment.connections.iter().filter(|cord| {
        cord.sink_placement_id == placement.placement_id
            && cord.sink_port_id == port.port_id
            && cord.track == ConnectionTrack::Payload
    });
    let cord = cords
        .next()
        .ok_or("qualified consumer needs a sealed local producer")?;
    if cords.next().is_some()
        || cord.selected_line.is_some()
        || cord.temporal != PortTemporal::Value
        || cord.value_kind != port.value_kind
        || fragment.fore_ports.iter().any(|fore| {
            fore.direction == conduit_core::PortDirection::Input
                && fore.placement_id == placement.placement_id
                && fore.gear_port_id == port.port_id
        })
    {
        return Err("qualified consumer requires one exact local Value Cord".into());
    }
    let (producer, source) = fragment
        .placements
        .iter()
        .enumerate()
        .find(|(_, candidate)| candidate.placement_id == cord.source_placement_id)
        .ok_or("qualified Cord producer is absent")?;
    let [output] = source.outputs.as_slice() else {
        return Err("qualified producer must have one Value output".into());
    };
    if output.port_id != cord.source_port_id || output.value_kind != cord.value_kind {
        return Err("qualified Cord differs from selected producer output".into());
    }
    Ok((producer, source))
}

fn replay_bytes(hosts: &[Option<PureExpressionHost<'_>>], index: usize) -> Result<usize, String> {
    let bytes = hosts
        .get(index)
        .and_then(Option::as_ref)
        .and_then(PureExpressionHost::qualified_replay_backing_bytes)
        .ok_or("qualified consumer has no independently prepared producer backing")?;
    if bytes > qualified::PreparedQualifiedReplay::maximum_retained_backing_bytes() {
        return Err("qualified replay exceeds selected per-consumer backing ceiling".into());
    }
    Ok(bytes)
}

impl Custody {
    pub(in crate::installed_std) fn prepare(
        fragment: &PlanFragment,
        value_items: u16,
        hosts: &[Option<PureExpressionHost<'_>>],
    ) -> Result<Self, String> {
        Self::prepare_with_budget(fragment, value_items, hosts, PROFILE_REPLAY_BYTES)
    }

    /// Calculate the complete selected retained requirement before allocating
    /// a single extra replay, using the exact already-prepared producer (not
    /// a size supplied by the artifact). Each fan-out receiver is charged.
    fn required(
        fragment: &PlanFragment,
        value_items: u16,
        hosts: &[Option<PureExpressionHost<'_>>],
    ) -> Result<usize, String> {
        let nodes = fragment.placements.len();
        if nodes > super::super::MAX_NODES || nodes != hosts.len() {
            return Err("qualified replay node extent differs from installed profile".into());
        }
        let mut bytes = metadata_bytes(nodes, usize::from(value_items));
        let expected = qualified::consumer_replay_memory_property()?;
        for placement in &fragment.placements {
            if placement.execution_profile_id.as_str() != qualified::CONSUMER_PROFILE {
                continue;
            }
            if placement
                .realization_properties
                .iter()
                .filter(|property| property.profile() == expected.profile())
                .count()
                != 1
                || !placement.realization_properties.contains(&expected)
            {
                return Err("qualified consumer replay backing differs from selected offer".into());
            }
            let (index, _) = producer(fragment, placement)?;
            let replay = replay_bytes(hosts, index)?;
            bytes = bytes
                .checked_add(CONSUMER_INLINE_BYTES)
                .and_then(|n| n.checked_add(replay))
                .ok_or("qualified replay backing overflow")?;
        }
        Ok(bytes)
    }

    fn prepare_with_budget(
        fragment: &PlanFragment,
        value_items: u16,
        hosts: &[Option<PureExpressionHost<'_>>],
        ceiling: usize,
    ) -> Result<Self, String> {
        if !fragment
            .placements
            .iter()
            .any(|placement| placement.execution_profile_id.as_str() == qualified::CONSUMER_PROFILE)
        {
            return Ok(Self {
                consumers: Vec::new(),
                producers: Vec::new(),
                slots: Vec::new(),
            });
        }
        let required = Self::required(fragment, value_items, hosts)?;
        if required > ceiling.min(PROFILE_REPLAY_BYTES) {
            return Err(format!(
                "qualified replay backing requires {required} bytes before Play"
            ));
        }
        let mut consumers = Vec::with_capacity(fragment.placements.len());
        let mut producers = vec![false; fragment.placements.len()];
        for placement in &fragment.placements {
            if placement.execution_profile_id.as_str() != qualified::CONSUMER_PROFILE {
                consumers.push(None);
                continue;
            }
            let (producer, source) = producer(fragment, placement)?;
            let program = program_from_placement(placement)?;
            let contract = qualified::consumer_contract(&program)
                .ok_or("qualified consumer has no independently checked v5 contract")?;
            let [ValueConstraint::NearQuantity { limit, .. }] = contract.constraints.as_slice()
            else {
                return Err("qualified consumer missing physical limit".into());
            };
            let limit = RationalQuantity::from_quantity(
                **limit,
                &mut ExactNumericWork::new(qualified::PreparedQualifiedReplay::work_per_record()),
            )
            .map_err(|error| format!("qualified consumer limit: {error:?}"))?;
            let replay = qualified::PreparedQualifiedReplay::for_placement(
                source,
                &program_from_placement(source)?,
            )?;
            // A changed allocator/preparation must never silently grow the
            // admitted replay. This is still before the ordinary Play starts.
            if replay.retained_backing_bytes() > replay_bytes(hosts, producer)? {
                return Err("qualified replay exceeds its reserved producer backing".into());
            }
            consumers.push(Some(Box::new(Consumer {
                producer,
                limit,
                replay,
            })));
            producers[producer] = true;
        }
        // One witness per admitted value store slot, independent of scheduling
        // order. The generation catches a recycled slot with no fresh proof.
        let slots = vec![None; usize::from(value_items)];
        let result = Self {
            consumers,
            producers,
            slots,
        };
        if result.retained_backing_bytes()? > required {
            return Err("qualified replay actual backing exceeds aggregate reservation".into());
        }
        Ok(result)
    }

    fn retained_backing_bytes(&self) -> Result<usize, String> {
        let bytes = core::mem::size_of::<Self>()
            + self.consumers.capacity() * core::mem::size_of::<Option<Box<Consumer>>>()
            + self.producers.capacity() * core::mem::size_of::<bool>()
            + self.slots.capacity() * core::mem::size_of::<Option<Witness>>();
        self.consumers
            .iter()
            .flatten()
            .try_fold(bytes, |sum, consumer| {
                sum.checked_add(CONSUMER_INLINE_BYTES)
                    .and_then(|n| n.checked_add(consumer.replay.retained_backing_bytes()))
                    .ok_or_else(|| "qualified replay retained backing overflow".into())
            })
    }

    pub(in crate::installed_std) fn incoming(&self, node: usize, bytes: &[u8]) -> Option<[u8; 32]> {
        self.producers
            .get(node)
            .copied()
            .unwrap_or(false)
            .then(|| qualified::incoming_digest(bytes))
    }

    pub(in crate::installed_std) fn record(
        &mut self,
        producer: usize,
        value: ValueRef,
        incoming: [u8; 32],
    ) -> Result<(), String> {
        let slot = self
            .slots
            .get_mut(usize::from(value.slot))
            .ok_or("qualified result is outside admitted value storage")?;
        *slot = Some(Witness {
            value,
            producer,
            incoming,
        });
        Ok(())
    }

    pub(in crate::installed_std) fn verify(
        &mut self,
        node: usize,
        value: ValueRef,
        bytes: &[u8],
    ) -> Result<bool, Refusal> {
        let Some(consumer) = self.consumers.get_mut(node).and_then(Option::as_mut) else {
            return Ok(false);
        };
        let witness = self
            .slots
            .get(usize::from(value.slot))
            .and_then(|slot| *slot)
            .filter(|witness| witness.value == value && witness.producer == consumer.producer)
            .ok_or_else(|| refusal(QualifiedRecordRefusal::IncomingMismatch))?;
        consumer
            .replay
            .verify_digest(bytes, witness.incoming, consumer.limit)
            .map_err(refusal)?;
        Ok(true)
    }
}

fn refusal(error: QualifiedRecordRefusal) -> Refusal {
    use NearQuantityEvidenceRefusal as N;
    let reason = match error {
        QualifiedRecordRefusal::InsufficientTolerance => N::InsufficientTolerance,
        QualifiedRecordRefusal::Extent => N::Extent,
        QualifiedRecordRefusal::Schema => N::Schema,
        QualifiedRecordRefusal::IncomingMismatch => N::SourceMismatch,
        QualifiedRecordRefusal::InvalidConsumerLimit => N::InvalidLimit,
        QualifiedRecordRefusal::ConsumerArithmetic(RationalQuantityRefusal::Numeric(
            ExactNumericRefusal::WorkLimit,
        )) => N::WorkLimit,
        QualifiedRecordRefusal::ConsumerArithmetic(RationalQuantityRefusal::Unit(_))
        | QualifiedRecordRefusal::ConsumerArithmetic(RationalQuantityRefusal::InvalidRole) => {
            N::Physical
        }
        QualifiedRecordRefusal::Computation(reason) => return qualified::refusal(reason),
        _ => N::InvalidClaim,
    };
    Refusal::InputValueConstraint(ValueConstraintRefusal::NearQuantity(reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_execution::scalar_tape_fixture::{NoTimer, Outputs};
    use crate::numerical_host::near_encoding::PreparedNearEncoding;
    use crate::{ExternalForeInput, StdHost};
    use conduit_core::{
        BaseImplementationId, Binary32Rounding, PortDirection, PreparedQuantityBinary32Projection,
        Quantity,
    };
    use conduit_plot::{
        check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
        ProfileCatalog, StartupCatalog,
    };
    use conduit_semantic_catalog::NearQuantityAlgorithm;
    use std::collections::BTreeMap;

    fn planned(second_limit: &str) -> (StdHost, conduit_core::Plan) {
        let source = format!(
            r#"plot fold (
 >> value: Frequency near 0.001Hz
 result: Frequency near 0.2Hz <= 32768B >>
) = ((. + 10000000000000000Hz) - 10000000000000000Hz)
plot broad (
 >> value: Frequency near computed 0.2Hz <= 32768B
 result: Text >>
) = (.maximum-error == 0 ? "exact" : "certified")
plot second (
 >> value: Frequency near computed {second_limit} <= 32768B
 result: Text >>
) = (.maximum-error == 0 ? "zero" : "verified")
plot main (
 >> value: Frequency near 0.001Hz
 left: Text >>
 right: Text >>
) {{
 computation: fold
 a: broad
 b: second
 value >> computation.value
 computation.result >> a.value
 computation.result >> b.value
 a.result >> left
 b.result >> right
}}."#
        );
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        conduit_semantic_catalog::install_numerical_catalogs(&mut startup, &mut profile).unwrap();
        startup
            .install_qualified_arithmetic_output(
                conduit_semantic_catalog::qualified_near_quantity_type(),
            )
            .unwrap();
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let authored = expand_canonical_plot_for_authoring(&checked, "main", &profile).unwrap();
        let mut host = StdHost::new();
        host.prepare_expression_realizations(&authored.expanded)
            .unwrap();
        let hosts = [host.advertisement().clone()];
        let placements =
            conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
        let boundaries = [
            (PortDirection::Input, "value"),
            (PortDirection::Output, "left"),
            (PortDirection::Output, "right"),
        ]
        .into_iter()
        .map(|(direction, port)| {
            (
                conduit_planner::ForeBoundaryKey {
                    direction,
                    front_port_id: port.into(),
                    track: ConnectionTrack::Payload,
                },
                conduit_planner::ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 32768,
                },
            )
        })
        .collect();
        let plan = conduit_planner::plan_expanded_authoring_with_options(
            &authored,
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            conduit_planner::PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 32768,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
        .unwrap();
        assert!(conduit_core::verify_plan(&plan));
        (host, plan)
    }

    fn incoming() -> Vec<u8> {
        let mut work = ExactNumericWork::new(qualified::PreparedQualifiedReplay::work_per_record());
        let value = Quantity::parse_plot_literal("0.1Hz").unwrap();
        let limit = Quantity::parse_plot_literal("0.001Hz").unwrap();
        let rational = RationalQuantity::from_quantity(value, &mut work).unwrap();
        let allowance = RationalQuantity::from_quantity(limit, &mut work).unwrap();
        let projected = PreparedQuantityBinary32Projection::prepare(
            rational,
            Binary32Rounding::NearestTiesEven,
            allowance,
            &mut work,
        )
        .unwrap();
        let mut encoding = PreparedNearEncoding::new().unwrap();
        encoding
            .encode(
                rational,
                &value.encode(),
                limit,
                allowance,
                NearQuantityAlgorithm::Binary32,
                Some(&projected),
            )
            .unwrap();
        encoding.encoded().to_vec()
    }

    #[test]
    fn two_selected_consumers_reserve_independent_backing_before_any_replay() {
        let (_, plan) = planned("0.01Hz");
        let fragment = &plan.fragments[0];
        let docs = super::super::documents(fragment).unwrap();
        let hosts = super::super::prepare_hosts(&docs, fragment).unwrap();
        let consumers: Vec<_> = fragment
            .placements
            .iter()
            .enumerate()
            .filter(|(_, p)| p.execution_profile_id.as_str() == qualified::CONSUMER_PROFILE)
            .collect();
        assert_eq!(consumers.len(), 2);
        let (index, source) = producer(fragment, consumers[0].1).unwrap();
        assert_eq!(producer(fragment, consumers[1].1).unwrap().0, index);
        let replay = replay_bytes(&hosts, index).unwrap();
        let required = Custody::required(fragment, 32, &hosts).unwrap();
        assert_eq!(
            required,
            metadata_bytes(fragment.placements.len(), 32) + 2 * (CONSUMER_INLINE_BYTES + replay)
        );
        let error = Custody::prepare_with_budget(fragment, 32, &hosts, required - 1)
            .err()
            .unwrap();
        assert!(
            error.contains(&format!("requires {required} bytes before Play")),
            "{error}"
        );
        let mut custody = Custody::prepare_with_budget(fragment, 32, &hosts, required).unwrap();
        let actual = custody.retained_backing_bytes().unwrap();
        assert!(actual <= required);
        let mut foreign = fragment.clone();
        foreign.placements[consumers[0].0]
            .realization_properties
            .retain(|property| property != &qualified::consumer_replay_memory_property().unwrap());
        assert!(Custody::prepare_with_budget(&foreign, 32, &hosts, required)
            .err()
            .unwrap()
            .contains("selected offer"));
        // Both independent readers receive the same actual producer result and
        // must apply their own selected tolerance, not their peer's policy.
        let input = incoming();
        let mut computation =
            qualified::Prepared::new(&program_from_placement(source).unwrap()).unwrap();
        let output = computation.execute(&input).unwrap();
        let value = ValueRef {
            slot: 1,
            generation: 1,
            byte_len: output.len() as u32,
        };
        let mut accepted = 0;
        let mut refused = 0;
        let guard = crate::allocation_probe::begin();
        custody
            .record(index, value, qualified::incoming_digest(&input))
            .unwrap();
        for (node, _) in consumers {
            match custody.verify(node, value, output) {
                Ok(true) => accepted += 1,
                Err(Refusal::InputValueConstraint(ValueConstraintRefusal::NearQuantity(
                    NearQuantityEvidenceRefusal::InsufficientTolerance,
                ))) => refused += 1,
                result => panic!("unexpected qualified fanout result: {result:?}"),
            }
        }
        assert_eq!(guard.finish(), 0);
        assert_eq!((accepted, refused), (1, 1));
        assert_eq!(custody.retained_backing_bytes().unwrap(), actual);
    }

    #[test]
    fn ordinary_kernel_fanout_uses_two_qualified_consumers_without_hot_allocations() {
        let (mut host, plan) = planned("0.15Hz");
        let mut outputs = Outputs(Vec::with_capacity(2));
        let report = host
            .run_external_plot_to(
                plan.fragments[0].clone(),
                &[ExternalForeInput {
                    front_port_id: "value".into(),
                    track: ConnectionTrack::Payload,
                    bytes: incoming(),
                }],
                &mut outputs,
                &mut Vec::new(),
                &mut NoTimer,
            )
            .unwrap();
        assert_eq!(outputs.0.len(), 2, "{report:?}");
        assert!(outputs
            .0
            .iter()
            .any(|value| value.as_slice() == b"certified"));
        assert!(outputs
            .0
            .iter()
            .any(|value| value.as_slice() == b"verified"));
        let kernel = report.kernel.unwrap();
        assert_eq!(kernel.post_play_start_allocations, 0);
        assert_eq!(
            kernel.value_allocation_capacity_before,
            kernel.value_allocation_capacity_after
        );
    }

    #[test]
    fn ordinary_kernel_fanout_does_not_let_broad_consumer_authorize_tighter_peer() {
        let (mut host, plan) = planned("0.01Hz");
        let mut outputs = Outputs(Vec::with_capacity(2));
        let refusal = host
            .run_external_plot_to(
                plan.fragments[0].clone(),
                &[ExternalForeInput {
                    front_port_id: "value".into(),
                    track: ConnectionTrack::Payload,
                    bytes: incoming(),
                }],
                &mut outputs,
                &mut Vec::new(),
                &mut NoTimer,
            )
            .unwrap_err();
        assert!(refusal.contains("114"), "{refusal}");
        assert!(outputs
            .0
            .iter()
            .all(|value| value.as_slice() != b"verified"));
    }
}
