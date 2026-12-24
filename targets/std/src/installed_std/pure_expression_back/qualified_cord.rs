//! Per-Play custody of a selected qualified producer's actual Host Call input.
use super::{program_from_placement, qualified};
use crate::numerical_fore::QualifiedRecordRefusal;
use conduit_core::{
    ConnectionTrack, ExactNumericRefusal, ExactNumericWork, NearQuantityEvidenceRefusal,
    PlanFragment, PortTemporal, RationalQuantity, RationalQuantityRefusal, ValueConstraint,
    ValueConstraintRefusal,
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

impl Custody {
    pub(in crate::installed_std) fn prepare(
        fragment: &PlanFragment,
        value_items: u16,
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
        let mut consumers = Vec::with_capacity(fragment.placements.len());
        let mut producers = vec![false; fragment.placements.len()];
        for placement in &fragment.placements {
            if placement.execution_profile_id.as_str() != qualified::CONSUMER_PROFILE {
                consumers.push(None);
                continue;
            }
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
            consumers.push(Some(Box::new(Consumer {
                producer,
                limit,
                replay,
            })));
            producers[producer] = true;
        }
        // One witness per admitted store slot, independent of scheduling
        // order. The generation catches a recycled slot with no fresh proof.
        let slots = vec![None; usize::from(value_items)];
        Ok(Self {
            consumers,
            producers,
            slots,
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
