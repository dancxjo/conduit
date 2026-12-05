//! Typed recording publication meaning; Host selection remains separate.
use alloc::{format, string::String, vec};
use conduit_core::{
    kind_id, CheckedValueContract, FrontValueContract, FrontValueLocation, Kind, KindSemanticLaw,
};

/// Semantic recorder publication is distinct from generic JSON publication.
/// Producer identity and the actual storage Back remain selected by the Host;
/// the reference here is the exact semantic generation, not a host binding.
/// Identity of the existing canonical DHT recording JSON content.
pub const RECORDING_CHUNK_INFO_ID: &str = "conduit.environment/recording-chunk@1";

pub const ENVIRONMENT_RECORDING_PUBLISH_KIND: &str = "environment/publish-recording-chunk";
pub const ENVIRONMENT_RECORDING_PUBLISH_REVISION: &str = "environment/publish-recording-chunk@1";

pub fn environment_recording_publish_kind() -> Result<Kind, String> {
    use conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES;
    let mut kind = crate::resource_snapshot_semantic_contract(true);
    kind.kind_id = kind_id(ENVIRONMENT_RECORDING_PUBLISH_KIND);
    kind.kind_contract_revision = ENVIRONMENT_RECORDING_PUBLISH_REVISION.into();
    kind.inputs[0].value_kind = kind_id(RECORDING_CHUNK_INFO_ID);
    kind.semantic_laws
        .push(KindSemanticLaw::ValueContracts(vec![FrontValueContract {
            location: FrontValueLocation::Input(kind.inputs[0].port_id.clone()),
            contract: CheckedValueContract::new(
                kind_id(RECORDING_CHUNK_INFO_ID),
                MAXIMUM_CHUNK_BYTES as u32,
                vec![],
            )
            .map_err(debug)?,
        }]));
    kind.validate().map_err(debug)?;
    Ok(kind)
}

/// Register the exact recording Fore separately from the generic JSON Fore.
pub fn install_environment_recording_publish_kind(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), String> {
    let kind = environment_recording_publish_kind()?;
    startup.insert_value_kind_alias("RecordingChunk", kind_id(RECORDING_CHUNK_INFO_ID))?;
    startup.insert(conduit_plot::KindSignature {
        kind: ENVIRONMENT_RECORDING_PUBLISH_KIND.into(),
        startup_parameters: vec![conduit_plot::StartupParameterSignature {
            name: "reference".into(),
            value_type: "Text".into(),
            default: None,
        }],
    })?;
    startup.insert_fore(ENVIRONMENT_RECORDING_PUBLISH_KIND, kind.checked_front())?;
    profile.insert_kind(kind).map_err(debug)
}

fn debug(error: impl core::fmt::Debug) -> String {
    format!("{error:?}")
}
