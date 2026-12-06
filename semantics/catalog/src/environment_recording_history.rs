//! Reported quantity channels from one original environment recording generation.
//! Canonical recording JSON is domain input, never generic Batch decoding.
//! Host selection supplies producer context and independently authorized capture;
//! the semantic Source names no storage, transport, implementation or authority.
use alloc::{format, string::String, vec};
use conduit_core::{
    kind_id, port_id, CapabilityLimits, CheckedValueContract, FrontValueContract,
    FrontValueLocation, Kind, KindSemanticLaw, KindTerminalBehavior, PortDescriptor, PortDirection,
    PortTemporal, StructuredInfoType,
};
pub const ENVIRONMENT_RECORDING_HISTORY_KIND: &str = "data/environment-recording-history";
pub const ENVIRONMENT_RECORDING_HISTORY_REVISION: &str = "data/environment-recording-history@2";

pub const ENVIRONMENT_RECORDING_PAIR_HISTORY_KIND: &str = "data/environment-recording-pair-history";
pub const ENVIRONMENT_RECORDING_PAIR_HISTORY_REVISION: &str =
    "data/environment-recording-pair-history@1";

pub fn environment_recording_history_kind() -> Result<Kind, String> {
    build_kind(
        ENVIRONMENT_RECORDING_HISTORY_KIND,
        ENVIRONMENT_RECORDING_HISTORY_REVISION,
        conduit_dht11_observation::reported_generation::value_type().map_err(debug)?,
        conduit_dht11_observation::reported_generation::maximum_canonical_bytes().map_err(debug)?,
    )
}

pub fn environment_recording_pair_history_kind() -> Result<Kind, String> {
    use conduit_dht11_observation::reported_generation::pair;
    build_kind(
        ENVIRONMENT_RECORDING_PAIR_HISTORY_KIND,
        ENVIRONMENT_RECORDING_PAIR_HISTORY_REVISION,
        pair::value_type().map_err(debug)?,
        pair::maximum_canonical_bytes().map_err(debug)?,
    )
}

fn build_kind(
    name: &str,
    revision: &str,
    value_type: StructuredInfoType,
    maximum: u32,
) -> Result<Kind, String> {
    let profile = value_type.profile().map_err(debug)?;
    let contract =
        CheckedValueContract::new(profile.value_kind().clone(), maximum, vec![]).map_err(debug)?;
    let mut tick = conduit_time::time_every_outputs().remove(0);
    tick.direction = PortDirection::Input;
    let observation = port_id("observations");
    let kind = Kind {
        kind_id: kind_id(name),
        kind_contract_revision: revision.into(),
        startup_parameters: vec![],
        shorthand: None,
        inputs: vec![tick],
        outputs: vec![PortDescriptor {
            port_id: observation.clone(),
            value_kind: profile.value_kind().clone(),
            direction: PortDirection::Output,
            temporal: PortTemporal::Flow { closes: false },
            abnormal_kind: None,
        }],
        configuration: vec![],
        semantic_laws: vec![
            KindSemanticLaw::ValueContracts(vec![FrontValueContract {
                location: FrontValueLocation::Output(observation),
                contract,
            }]),
            KindSemanticLaw::Terminal(KindTerminalBehavior::CompletesWhenInputsClose),
        ],
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: maximum,
        },
    };
    kind.validate().map_err(debug)?;
    Ok(kind)
}
pub fn install_environment_recording_history_kind(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), String> {
    use conduit_dht11_observation::reported_generation;
    startup
        .ensure_structured_type(
            "ReportedRecordingGeneration",
            reported_generation::value_type().map_err(debug)?,
        )
        .map_err(debug)?;
    startup
        .ensure_structured_type(
            "ReportedRecordingGenerationPair",
            reported_generation::pair::value_type().map_err(debug)?,
        )
        .map_err(debug)?;
    for kind in [
        environment_recording_history_kind()?,
        environment_recording_pair_history_kind()?,
    ] {
        startup.insert(conduit_plot::KindSignature {
            kind: kind.kind_id.as_str().into(),
            startup_parameters: vec![],
        })?;
        startup.insert_fore(kind.kind_id.as_str(), kind.checked_front())?;
        profile.insert_kind(kind).map_err(debug)?;
    }
    Ok(())
}
fn debug(error: impl core::fmt::Debug) -> String {
    format!("{error:?}")
}
