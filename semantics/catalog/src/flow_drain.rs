//! Consume a typed closing Flow without producing another value.
use alloc::vec;
use conduit_core::{
    kind_id, port_id, CapabilityLimits, CheckedValueContract, FrontValueContract,
    FrontValueLocation, Kind, KindSemanticLaw, PortDescriptor, PortDirection, PortTemporal,
};

pub const EMPTY_FLOW_DRAIN_KIND: &str = "flow/drain-empty";
pub const PLAYBACK_COMPLETION_DRAIN_KIND: &str = "audio/drain-reply-playback-completions";

fn drain(kind: &str, value: CheckedValueContract) -> Kind {
    Kind {
        kind_id: kind_id(kind),
        kind_contract_revision: "conduit.flow/drain@1".into(),
        inputs: vec![PortDescriptor {
            port_id: port_id("values"),
            value_kind: value.value_kind.clone(),
            direction: PortDirection::Input,
            temporal: PortTemporal::Flow { closes: true },
            abnormal_kind: None,
        }],
        semantic_laws: vec![KindSemanticLaw::ValueContracts(vec![FrontValueContract {
            location: FrontValueLocation::Input(port_id("values")),
            contract: value.clone(),
        }])],
        limits: CapabilityLimits {
            max_active_instances: 8,
            max_queue_items: 1,
            max_queue_bytes: value.maximum_bytes.max(1),
        },
        startup_parameters: vec![],
        configuration: vec![],
        outputs: vec![],
        shorthand: None,
    }
}

pub fn empty_flow_drain_contract() -> Kind {
    drain(
        EMPTY_FLOW_DRAIN_KIND,
        CheckedValueContract::new(kind_id(conduit_core::EMPTY_INFO_ID), 0, vec![])
            .expect("Empty has a finite envelope"),
    )
}

pub fn playback_completion_drain_contract() -> Kind {
    drain(
        PLAYBACK_COMPLETION_DRAIN_KIND,
        CheckedValueContract::new(
            kind_id(conduit_audio::REPLY_PLAYBACK_COMPLETION_VALUE_KIND),
            conduit_audio::REPLY_PLAYBACK_COMPLETION_BYTES as u32,
            vec![],
        )
        .expect("playback completion has a finite envelope"),
    )
}

#[cfg(feature = "plot-catalog")]
pub fn install_flow_drain_kinds(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use alloc::string::ToString;
    for contract in [
        empty_flow_drain_contract(),
        playback_completion_drain_contract(),
    ] {
        startup.insert(conduit_plot::KindSignature {
            kind: contract.kind_id.as_str().into(),
            startup_parameters: vec![],
        })?;
        profile
            .insert_kind(contract)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
