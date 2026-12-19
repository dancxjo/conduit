//! The Fore of a bounded one-input Flow forwarder.
use alloc::vec;
use conduit_core::{
    kind_id, port_id, AbnormalTerminalTransduction, CancellationTransduction, CapabilityLimits,
    CheckedValueContract, FrontValueContract, FrontValueLocation, Kind, KindIdentity,
    KindSemanticLaw, NormalCloseTransduction, PortDescriptor, PortDirection, PortTemporal,
    TerminalTransductionProfile,
};

pub fn flow_forward_contract(
    identity: &str,
    value: &CheckedValueContract,
) -> Result<Kind, &'static str> {
    let maximum_bytes = value
        .maximum_bytes
        .checked_mul(2)
        .filter(|maximum| *maximum > 0)
        .ok_or("Flow forwarding requires a bounded payload")?;
    let port = |name, direction| PortDescriptor {
        port_id: port_id(name),
        value_kind: value.value_kind.clone(),
        direction,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    };
    Ok(Kind {
        kind_id: kind_id(identity),
        kind_contract_revision: KindIdentity::from("conduit.flow/forward@1"),
        startup_parameters: vec![],
        shorthand: None,
        inputs: vec![port("input", PortDirection::Input)],
        outputs: vec![port("output", PortDirection::Output)],
        configuration: vec![],
        semantic_laws: vec![
            KindSemanticLaw::ValueContracts(vec![
                FrontValueContract {
                    location: FrontValueLocation::Input(port_id("input")),
                    contract: value.clone(),
                },
                FrontValueContract {
                    location: FrontValueLocation::Output(port_id("output")),
                    contract: value.clone(),
                },
            ]),
            KindSemanticLaw::TerminalTransduction(TerminalTransductionProfile {
                input_port_id: port_id("input"),
                output_port_id: port_id("output"),
                normal_close: NormalCloseTransduction::PropagateWhenAllClose,
                abnormal: AbnormalTerminalTransduction::NotAccepted,
                cancellation: CancellationTransduction::NotCancellable,
            }),
        ],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 2,
            max_queue_bytes: maximum_bytes,
        },
    })
}
