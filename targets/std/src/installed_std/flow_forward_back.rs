//! Forward one exact Flow through the ordinary scheduler without buffering.
use crate::installed_std::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::PlannedGear;
use conduit_kernel::{
    scheduler::{
        AssignedAbnormalTransduction, AssignedCancellationTransduction,
        AssignedNormalCloseTransduction, AssignedTerminalTransduction, StepBack, StepInputBytes,
        StepIo, StepOutcome,
    },
    Failure, FailureCode, PortId,
};
use conduit_std_offers::{
    playback_receipt_forward_offer, spoken_segment_forward_offer,
    PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION, SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION,
};

pub(in crate::installed_std) struct FlowForwardBack;

impl<const PORTS: usize> StepBack<PORTS> for FlowForwardBack {
    fn terminal_transductions(&self) -> [Option<AssignedTerminalTransduction>; PORTS] {
        let mut contracts = [None; PORTS];
        if let Some(contract) = contracts.first_mut() {
            *contract = Some(AssignedTerminalTransduction {
                input: PortId(0),
                output: PortId(0),
                normal_close: AssignedNormalCloseTransduction::PropagateWhenAllClose,
                abnormal: AssignedAbnormalTransduction::NotAccepted,
                cancellation: AssignedCancellationTransduction::NotCancellable,
            });
        }
        contracts
    }

    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        if io.input_abnormal(port).is_some() {
            return StepOutcome::Fail(Failure {
                code: FailureCode::InvalidInput,
                detail: 0,
            });
        }
        if let Some(value) = io.input(port) {
            if !io.output_ready_for(port, value.byte_len) {
                return StepOutcome::Await;
            }
            io.consume(port).expect("present Flow input");
            io.send(port, value).expect("ready Flow output");
            return StepOutcome::Progress;
        }
        if io.input_closed(port) {
            io.consume_closed(port).expect("present Flow close");
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }
}

pub(in crate::installed_std) static SPOKEN_SEGMENT_FORWARD_FACTORY: BackFactory = BackFactory {
    implementation_id: SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION,
    budget,
    prepare,
};

pub(in crate::installed_std) static PLAYBACK_RECEIPT_FORWARD_FACTORY: BackFactory = BackFactory {
    implementation_id: PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION,
    budget,
    prepare,
};

fn budget(p: &PlannedGear) -> Result<BackBudget, String> {
    let (offer, maximum) = match p.implementation_id.as_str() {
        SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION => (
            spoken_segment_forward_offer(),
            conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES as u32,
        ),
        PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION => (
            playback_receipt_forward_offer(),
            conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32,
        ),
        _ => return Err("unknown typed Flow forwarding Back".into()),
    };
    if p.kind_id != offer.kind_id
        || p.kind_contract_revision != offer.kind_contract_revision
        || p.capability_id != offer.capability_id
        || p.implementation_id != offer.implementation.implementation_id
        || p.execution_profile_id != offer.implementation.execution_profile_id
        || p.artifact_id != offer.implementation.artifact_id
        || p.inputs != offer.inputs
        || p.outputs != offer.outputs
        || p.semantic_contract != offer.semantic_contract
        || p.limits != offer.limits
        || !p.configuration.is_empty()
        || p.base.is_some()
        || !p.host_calls.is_empty()
        || !p.resources.is_empty()
        || !p.authority.is_empty()
        || !p.pool_references.is_empty()
        || !p.realization_characteristics.is_empty()
        || !p.realization_properties.is_empty()
    {
        return Err("planned Flow forwarding Gear differs from the exact hosted offer".into());
    }
    Ok(BackBudget {
        value_items: 2,
        value_bytes: maximum * 2,
        maximum_value_bytes: maximum,
        host_requests: 0,
        sign_items: 32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    budget(placement)?;
    Ok(InstalledBack::FlowForward(FlowForwardBack))
}
