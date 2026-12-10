use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    PortId,
};

pub(super) static EMPTY_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::EMPTY_FLOW_DRAIN_IMPLEMENTATION,
    budget,
    prepare,
};
pub(super) static PLAYBACK_FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::PLAYBACK_COMPLETION_DRAIN_IMPLEMENTATION,
    budget,
    prepare,
};

pub(super) struct FlowDrainBack;

impl<const PORTS: usize> StepBack<PORTS> for FlowDrainBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        if io.input(port).is_some() {
            io.consume(port).expect("present drain input");
            StepOutcome::Progress
        } else if io.input_closed(port) {
            io.consume_closed(port).expect("closed drain input");
            StepOutcome::Complete
        } else {
            StepOutcome::Await
        }
    }
}

fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    let offer = match gear.implementation_id.as_str() {
        conduit_std_offers::EMPTY_FLOW_DRAIN_IMPLEMENTATION => {
            conduit_std_offers::empty_flow_drain_offer()
        }
        conduit_std_offers::PLAYBACK_COMPLETION_DRAIN_IMPLEMENTATION => {
            conduit_std_offers::playback_completion_drain_offer()
        }
        _ => return Err("unknown finite Flow drain".into()),
    };
    if gear.kind_id != offer.kind_id
        || gear.kind_contract_revision != offer.kind_contract_revision
        || gear.capability_id != offer.capability_id
        || gear.execution_profile_id != offer.implementation.execution_profile_id
        || gear.artifact_id != offer.implementation.artifact_id
        || gear.inputs != offer.inputs
        || gear.outputs != offer.outputs
        || gear.semantic_contract != offer.semantic_contract
        || gear.limits != offer.limits
        || !gear.host_calls.is_empty()
        || !gear.configuration.is_empty()
        || gear.base.is_some()
        || !gear.resources.is_empty()
        || !gear.authority.is_empty()
        || !gear.pool_references.is_empty()
        || !gear.realization_characteristics.is_empty()
        || !gear.realization_properties.is_empty()
    {
        return Err("Flow drain differs from its selected realization".into());
    }
    Ok(BackBudget {
        value_items: 0,
        value_bytes: 0,
        host_requests: 0,
        sign_items: 8,
        maximum_value_bytes: offer.limits.max_queue_bytes,
    })
}

fn prepare(
    gear: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(gear)?;
    Ok(InstalledBack::FlowDrain(FlowDrainBack))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_kernel::ValueRef;

    #[test]
    fn drains_the_last_receipt_before_consuming_normal_close() {
        let value = ValueRef {
            slot: 0,
            generation: 1,
            byte_len: 9,
        };
        let mut back = FlowDrainBack;
        let bytes = StepInputBytes::test_frame([None], None);
        let mut pending = StepIo::test_frame([Some(value)], [false], [None], None, 2);
        assert_eq!(back.step(&mut pending, &bytes), StepOutcome::Progress);
        assert!(pending.test_consumed(PortId(0)));
        let mut end = StepIo::test_frame([None], [true], [None], None, 2);
        assert_eq!(back.step(&mut end, &bytes), StepOutcome::Complete);
        assert!(end.test_consumed_closed(PortId(0)));
    }
}
