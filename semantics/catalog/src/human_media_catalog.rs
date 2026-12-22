//! Portable camera and microphone acquisition/use catalog contracts.

#[cfg(feature = "plot-catalog")]
use alloc::string::ToString;
use alloc::vec;
use conduit_core::{
    kind_id, port_id, CapabilityLimits, Kind, KindIdentity, PortDescriptor, PortDirection,
    PortTemporal,
};

pub const CAMERA_ACQUIRE_KIND: &str = "media/acquire-camera@1";
pub const MICROPHONE_ACQUIRE_KIND: &str = "media/acquire-microphone@1";
pub const CAMERA_REQUEST_KIND: &str = "media/camera-constraints@1";
pub const MICROPHONE_REQUEST_KIND: &str = "media/microphone-constraints@1";
pub const MEDIA_ACQUISITION_RESULT_KIND: &str = "media/acquisition-result@1";
pub const CAMERA_FRAME_KIND: &str = "media/camera-frame@1";
pub const MICROPHONE_FRAME_KIND: &str = "media/microphone-frame@1";
pub const MICROPHONE_CLIP_SOURCE_KIND: &str = "media/capture-microphone-clip";
pub const MICROPHONE_CLIP_SOURCE_REVISION: &str = "conduit.std/microphone-clip-source@1";
pub const CAMERA_SOURCE_KIND: &str = "media/camera";
pub const CAMERA_FRAME_SINK_KIND: &str = "media/frame-sink";
pub const CAMERA_RESOURCE_CLASS: &str = "conduit.resource/acquired-camera@1";
pub const MICROPHONE_RESOURCE_CLASS: &str = "conduit.resource/acquired-microphone@1";
pub const MEDIA_ACQUIRE_OPERATION: &str = "conduit.host/acquire-human-media@1";
pub const MEDIA_USE_OPERATION: &str = "conduit.host/use-human-media@1";
pub const MEDIA_REQUEST_AUTHORITY: &str = "conduit.authority/request-human-media@1";
pub const MEDIA_USE_AUTHORITY: &str = "conduit.authority/use-human-media@1";
pub const MAXIMUM_MEDIA_REQUEST_BYTES: u32 = 256;
pub const MAXIMUM_MEDIA_RESULT_BYTES: u32 = 1024;
pub const MAXIMUM_MEDIA_QUEUE_ITEMS: u16 = 4;
pub const MAXIMUM_MEDIA_QUEUE_BYTES: u32 = 4 * MAXIMUM_MEDIA_RESULT_BYTES;
pub const MAXIMUM_MEDIA_VALUE_BYTES: u32 = 64 * 1024;

pub fn media_acquisition_semantic_contract(kind: &str) -> Option<Kind> {
    let request_kind = match kind {
        CAMERA_ACQUIRE_KIND => CAMERA_REQUEST_KIND,
        MICROPHONE_ACQUIRE_KIND => MICROPHONE_REQUEST_KIND,
        _ => return None,
    };
    Some(Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: kind_id(kind),
        kind_contract_revision: KindIdentity::from("conduit.std/human-media@1"),
        inputs: vec![PortDescriptor {
            port_id: port_id("request"),
            value_kind: kind_id(request_kind),
            direction: PortDirection::Input,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        outputs: vec![PortDescriptor {
            port_id: port_id("result"),
            value_kind: kind_id(MEDIA_ACQUISITION_RESULT_KIND),
            direction: PortDirection::Output,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: MAXIMUM_MEDIA_QUEUE_ITEMS,
            max_queue_bytes: MAXIMUM_MEDIA_QUEUE_BYTES,
        },
    })
}

pub fn camera_source_semantic_contract() -> Kind {
    Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: kind_id(CAMERA_SOURCE_KIND),
        kind_contract_revision: KindIdentity::from("conduit.std/camera-source@1"),
        inputs: vec![],
        outputs: vec![camera_frame_port(PortDirection::Output)],
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits: camera_limits(),
    }
}

pub fn camera_frame_sink_semantic_contract() -> Kind {
    Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: kind_id(CAMERA_FRAME_SINK_KIND),
        kind_contract_revision: KindIdentity::from("conduit.std/camera-frame-sink@1"),
        inputs: vec![camera_frame_port(PortDirection::Input)],
        outputs: vec![],
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits: camera_limits(),
    }
}

fn camera_frame_port(direction: PortDirection) -> PortDescriptor {
    PortDescriptor {
        port_id: port_id("frame"),
        value_kind: kind_id(CAMERA_FRAME_KIND),
        direction,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    }
}

fn camera_limits() -> CapabilityLimits {
    CapabilityLimits {
        max_active_instances: 1,
        max_queue_items: 1,
        max_queue_bytes: MAXIMUM_MEDIA_VALUE_BYTES,
    }
}

pub fn microphone_clip_source_semantic_contract() -> Kind {
    Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: kind_id(MICROPHONE_CLIP_SOURCE_KIND),
        kind_contract_revision: KindIdentity::from(MICROPHONE_CLIP_SOURCE_REVISION),
        inputs: vec![PortDescriptor {
            port_id: port_id("request"),
            value_kind: kind_id(conduit_text::TEXT_VALUE_KIND),
            direction: PortDirection::Input,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        outputs: vec![PortDescriptor {
            port_id: port_id("clip"),
            value_kind: kind_id(conduit_audio::AUDIO_PCM_CLIP_INFO_ID),
            direction: PortDirection::Output,
            temporal: PortTemporal::Value,
            abnormal_kind: None,
        }],
        configuration: Default::default(),
        semantic_laws: Default::default(),
        limits: CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: conduit_audio::MAXIMUM_PCM_CLIP_BYTES as u32,
        },
    }
}

pub const MICROPHONE_CLIP_SEQUENCE_KIND: &str = "media/capture-microphone-clips";
pub const MICROPHONE_PCM_CAPTURE_WINDOWS_KEY: &str = "capture-windows";
pub const MICROPHONE_PCM_MAXIMUM_CAPTURE_WINDOWS: u64 = 4;
pub const MICROPHONE_PCM_MAXIMUM_TOTAL_MILLIS: u32 = 60_000;
pub const MICROPHONE_PCM_CAPTURE_MILLIS_KEY: &str = "capture-millis";
pub const MICROPHONE_PCM_MAXIMUM_CAPTURE_MILLIS: u32 = MICROPHONE_PCM_MAXIMUM_TOTAL_MILLIS;
pub const MICROPHONE_PCM_SOURCE_KIND: &str = "media/capture-microphone-pcm";
pub const MICROPHONE_STANDING_PCM_SOURCE_KIND: &str = "media/listen-microphone-pcm";
pub const MAXIMUM_MICROPHONE_CLIP_REQUESTS: u16 = 32;

pub fn microphone_clip_sequence_semantic_contract() -> Kind {
    let mut contract = microphone_clip_source_semantic_contract();
    contract.kind_id = kind_id(MICROPHONE_CLIP_SEQUENCE_KIND);
    contract.kind_contract_revision =
        KindIdentity::from("conduit.media/capture-microphone-clips@1");
    contract.inputs[0].temporal = PortTemporal::Flow { closes: true };
    contract.outputs[0].temporal = PortTemporal::Flow { closes: true };
    contract
}

/// An explicit capture request opens a finite stream of clocked PCM blocks.
pub fn microphone_pcm_source_semantic_contract() -> Kind {
    let mut contract = microphone_clip_source_semantic_contract();
    contract.kind_id = kind_id(MICROPHONE_PCM_SOURCE_KIND);
    contract.kind_contract_revision = KindIdentity::from("conduit.media/capture-microphone-pcm@4");
    contract.configuration = vec![
        conduit_core::KindConfigurationField {
            key: MICROPHONE_PCM_CAPTURE_MILLIS_KEY.into(),
            default_value: conduit_core::ConfigurationValue::U64(6_000),
            rule: conduit_core::KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: u64::from(MICROPHONE_PCM_MAXIMUM_CAPTURE_MILLIS),
            },
        },
        conduit_core::KindConfigurationField {
            key: MICROPHONE_PCM_CAPTURE_WINDOWS_KEY.into(),
            default_value: conduit_core::ConfigurationValue::U64(1),
            rule: conduit_core::KindConfigurationRule::U64Range {
                minimum: 1,
                maximum: MICROPHONE_PCM_MAXIMUM_CAPTURE_WINDOWS,
            },
        },
    ];
    contract.startup_parameters = contract
        .configuration
        .iter()
        .map(|field| conduit_core::FrontStartupParameter {
            name: field.key.clone(),
            value_type: kind_id("value/count"),
            has_default: true,
        })
        .collect();
    contract.outputs[0].port_id = port_id("pcm");
    contract.outputs[0].value_kind = kind_id(conduit_audio::AUDIO_PCM_INFO_ID);
    contract.outputs[0].temporal = PortTemporal::Flow { closes: true };
    contract.limits.max_queue_bytes =
        conduit_audio::MAXIMUM_PCM_FRAME_BYTES + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32;
    contract
}

/// An explicit request opens clocked PCM for the lifetime of an admitted live Play.
pub fn microphone_standing_pcm_semantic_contract() -> Kind {
    let mut contract = microphone_pcm_source_semantic_contract();
    contract.kind_id = kind_id(MICROPHONE_STANDING_PCM_SOURCE_KIND);
    contract.kind_contract_revision = KindIdentity::from("conduit.media/listen-microphone-pcm@1");
    contract.configuration.clear();
    contract.startup_parameters.clear();
    contract
}

#[cfg(feature = "plot-catalog")]
pub fn install_microphone_clip_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use conduit_plot::{KindSignature, StartupParameterSignature};

    for contract in [
        microphone_clip_source_semantic_contract(),
        microphone_clip_sequence_semantic_contract(),
        microphone_pcm_source_semantic_contract(),
        microphone_standing_pcm_semantic_contract(),
    ] {
        startup.insert(KindSignature {
            kind: contract.kind_id.as_str().into(),
            startup_parameters: contract
                .configuration
                .iter()
                .map(|field| StartupParameterSignature {
                    name: field.key.clone(),
                    value_type: "Count".into(),
                    default: match field.default_value {
                        conduit_core::ConfigurationValue::U64(value) => Some(value.to_string()),
                        _ => None,
                    },
                })
                .collect(),
        })?;
        profile
            .insert_kind(contract)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(feature = "plot-catalog")]
pub(crate) fn install_camera_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    use conduit_plot::{KindProjection, KindSignature};

    for contract in [
        camera_source_semantic_contract(),
        camera_frame_sink_semantic_contract(),
    ] {
        startup.insert(KindSignature {
            kind: contract.kind_id.as_str().into(),
            startup_parameters: vec![],
        })?;
        profile
            .insert(KindProjection {
                kind_id: contract.kind_id,
                kind_contract_revision: contract.kind_contract_revision,
                inputs: contract.inputs,
                outputs: contract.outputs,
                configuration: vec![],
            })
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(all(test, feature = "plot-catalog"))]
mod tests {
    use super::*;

    #[test]
    fn camera_summary_plot_is_browser_neutral_and_has_one_exact_typed_cord() {
        let source = include_str!("../../../plots/camera-summary/main.conduit");
        let lower = source.to_ascii_lowercase();
        for forbidden in [
            "browser",
            "dom",
            "canvas",
            "device",
            "permission",
            "transport",
            "socket",
            "address",
            "url",
            "host",
        ] {
            assert!(!lower.contains(forbidden), "Plot contains {forbidden}");
        }
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        install_camera_catalogs(&mut startup, &mut profile).unwrap();
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(source),
            &startup,
        )
        .unwrap();
        let expanded =
            conduit_plot::expand_canonical_plot(&checked, "camera-summary", &profile).unwrap();
        assert_eq!(expanded.gears.len(), 2);
        assert_eq!(expanded.connections.len(), 1);
        assert_eq!(
            expanded.connections[0].value_kind.as_str(),
            CAMERA_FRAME_KIND
        );
        assert_eq!(expanded.connections[0].source_port_id.as_str(), "frame");
        assert_eq!(expanded.connections[0].sink_port_id.as_str(), "frame");
    }

    #[test]
    fn microphone_pcm_capture_expands_to_a_closing_pcm_flow() {
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
        install_microphone_clip_catalogs(&mut startup, &mut profile).unwrap();
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(
                "plot capture {\n microphone: media/capture-microphone-pcm\n \"capture\" >> microphone.request\n}\n",
            ),
            &startup,
        )
        .unwrap();
        let expanded = conduit_plot::expand_canonical_plot(&checked, "capture", &profile).unwrap();
        let microphone = expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == MICROPHONE_PCM_SOURCE_KIND)
            .unwrap();
        assert_eq!(microphone.inputs[0].temporal, PortTemporal::Value);
        assert_eq!(microphone.outputs[0].port_id.as_str(), "pcm");
        assert_eq!(
            microphone.outputs[0].value_kind.as_str(),
            conduit_audio::AUDIO_PCM_INFO_ID
        );
        assert_eq!(
            microphone.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
    }

    #[test]
    fn microphone_clip_capture_is_portable_and_explicitly_triggered() {
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
        install_microphone_clip_catalogs(&mut startup, &mut profile).unwrap();
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(
                "plot capture {\n microphone: media/capture-microphone-clip\n \"capture\" >> microphone.request\n}\n",
            ),
            &startup,
        )
        .unwrap();
        let expanded = conduit_plot::expand_canonical_plot(&checked, "capture", &profile).unwrap();
        assert_eq!(expanded.gears.len(), 2);
        let microphone = expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == MICROPHONE_CLIP_SOURCE_KIND)
            .unwrap();
        assert_eq!(microphone.inputs[0].port_id.as_str(), "request");
        assert_eq!(microphone.outputs[0].port_id.as_str(), "clip");
        assert_eq!(
            microphone.outputs[0].value_kind.as_str(),
            conduit_audio::AUDIO_PCM_CLIP_INFO_ID
        );
    }
}
