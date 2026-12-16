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
pub const MICROPHONE_PCM_SOURCE_KIND: &str = "media/capture-microphone-pcm";
pub const MICROPHONE_PCM_SOURCE_REVISION: &str = "conduit.media/capture-microphone-pcm@1";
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

/// One explicitly requested finite microphone capture, as clocked PCM blocks.
pub fn microphone_pcm_source_semantic_contract() -> Kind {
    let mut contract = microphone_clip_source_semantic_contract();
    contract.kind_id = kind_id(MICROPHONE_PCM_SOURCE_KIND);
    contract.kind_contract_revision = KindIdentity::from(MICROPHONE_PCM_SOURCE_REVISION);
    contract.outputs = vec![PortDescriptor {
        port_id: port_id("pcm"),
        value_kind: kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
        direction: PortDirection::Output,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    }];
    contract.limits.max_queue_bytes =
        conduit_audio::MAXIMUM_PCM_FRAME_BYTES + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32;
    contract
}

pub const STOPPABLE_MICROPHONE_PCM_SOURCE_KIND: &str = "media/capture-pcm-until-stop";

/// A single capture with an explicit normal stop. The PCM Flow closes after
/// the capture has ended. PCM already admitted to a Cord remains deliverable.
pub fn stoppable_microphone_pcm_semantic_contract() -> Kind {
    let mut contract = microphone_clip_source_semantic_contract();
    contract.kind_id = kind_id(STOPPABLE_MICROPHONE_PCM_SOURCE_KIND);
    contract.kind_contract_revision = KindIdentity::from("conduit.media/capture-pcm-until-stop@1");
    contract.outputs[0].port_id = port_id("pcm");
    contract.outputs[0].value_kind = kind_id(conduit_audio::AUDIO_PCM_INFO_ID);
    contract.outputs[0].temporal = PortTemporal::Flow { closes: true };
    contract.limits.max_queue_bytes =
        conduit_audio::MAXIMUM_PCM_FRAME_BYTES + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32;
    contract.inputs = vec![PortDescriptor {
        port_id: port_id("stop"),
        value_kind: kind_id(conduit_core::EMPTY_INFO_ID),
        direction: PortDirection::Input,
        temporal: PortTemporal::Value,
        abnormal_kind: None,
    }];
    contract
}

/// One explicitly requested finite microphone capture, as clocked PCM blocks.
pub fn microphone_pcm_source_semantic_contract() -> Kind {
    let mut contract = microphone_clip_source_semantic_contract();
    contract.kind_id = kind_id(MICROPHONE_PCM_SOURCE_KIND);
    contract.kind_contract_revision = KindIdentity::from(MICROPHONE_PCM_SOURCE_REVISION);
    contract.outputs = vec![PortDescriptor {
        port_id: port_id("pcm"),
        value_kind: kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
        direction: PortDirection::Output,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    }];
    contract.limits.max_queue_bytes =
        conduit_audio::MAXIMUM_PCM_FRAME_BYTES + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32;
    contract
}

#[cfg(feature = "plot-catalog")]
pub fn install_microphone_clip_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    install_microphone_kind(startup, profile, microphone_clip_source_semantic_contract())
}

#[cfg(feature = "plot-catalog")]
pub fn install_microphone_pcm_catalogs(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
) -> Result<(), alloc::string::String> {
    install_microphone_kind(startup, profile, microphone_pcm_source_semantic_contract())?;
    install_microphone_kind(
        startup,
        profile,
        stoppable_microphone_pcm_semantic_contract(),
    )
}

#[cfg(feature = "plot-catalog")]
fn install_microphone_kind(
    startup: &mut conduit_plot::StartupCatalog,
    profile: &mut conduit_plot::ProfileCatalog,
    contract: Kind,
) -> Result<(), alloc::string::String> {
    use conduit_plot::{KindProjection, KindSignature};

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
        .map_err(|error| error.to_string())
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

    #[test]
    fn finite_microphone_pcm_has_explicit_request_and_closing_typed_fore() {
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
        startup
            .insert_value_kind_alias("PcmFrames", kind_id(conduit_audio::AUDIO_PCM_INFO_ID))
            .unwrap();
        install_microphone_pcm_catalogs(&mut startup, &mut profile).unwrap();
        let syntax = conduit_plot::parse_syntax_document(
            r#"plot capture (
                pcm: PcmFrames...| >>
            ) {
                microphone: media/capture-microphone-pcm
                "capture" >> microphone.request
                microphone.pcm >> pcm
            }"#,
        );
        let checked = conduit_plot::check_syntax_document(&syntax, &startup).unwrap();
        let expanded =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "capture", &profile)
                .unwrap();
        let [pcm] = expanded.front.outputs() else {
            panic!("expected one PCM output");
        };
        assert_eq!(pcm.port_id.as_str(), "pcm");
        assert_eq!(pcm.value_kind.as_str(), conduit_audio::AUDIO_PCM_INFO_ID);
        assert_eq!(pcm.temporal, PortTemporal::Flow { closes: true });
        let microphone = expanded
            .expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == MICROPHONE_PCM_SOURCE_KIND)
            .unwrap();
        assert_eq!(microphone.inputs[0].port_id.as_str(), "request");
        assert_eq!(
            microphone.inputs[0].value_kind.as_str(),
            conduit_text::TEXT_VALUE_KIND
        );
    }

    #[test]
    fn stoppable_microphone_checks_with_an_authored_stop_and_closing_pcm() {
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
        install_microphone_pcm_catalogs(&mut startup, &mut profile).unwrap();
        crate::install_sound_catalogs(&mut startup, &mut profile).unwrap();
        let document = conduit_plot::parse_syntax_document(
            "plot capture (
                >> stop: Empty
                pcm: PcmFrames...| >>
            ) {
                microphone: media/capture-pcm-until-stop
                stop >> microphone.stop
                microphone.pcm >> pcm
            }.",
        );
        let checked = conduit_plot::check_syntax_document(&document, &startup).unwrap();
        let expanded =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "capture", &profile)
                .unwrap();
        let microphone = expanded
            .expanded
            .gears
            .iter()
            .find(|gear| gear.kind_id.as_str() == STOPPABLE_MICROPHONE_PCM_SOURCE_KIND)
            .unwrap();
        assert_eq!(microphone.inputs[0].port_id.as_str(), "stop");
        assert_eq!(
            microphone.inputs[0].value_kind.as_str(),
            conduit_core::EMPTY_INFO_ID
        );
        assert_eq!(
            microphone.outputs[0].temporal,
            PortTemporal::Flow { closes: true }
        );
    }
}
