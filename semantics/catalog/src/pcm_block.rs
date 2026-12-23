//! Bounded assembly of ordered mono sample codes at the instrument's 48 kHz basis.
use alloc::{string::String, vec};
use conduit_core::*;
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog, StartupParameterSignature};

pub const PCM16_BLOCK_KIND: &str = "audio/block-pcm16";
pub const PCM16_BLOCK_REVISION: &str = "conduit.audio/block-pcm16@1";
pub const PCM16_BLOCK_MAXIMUM_FRAMES: u16 = 256;
pub const PCM16_BLOCK_MAXIMUM_BYTES: u32 =
    (conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN + PCM16_BLOCK_MAXIMUM_FRAMES as usize * 2) as u32;
pub const PCM16_BLOCK_RATE_HZ: u32 = 48000;

pub fn pcm16_block_semantic_contract() -> Kind {
    let input = CheckedValueContract::new(kind_id("value/i32"), 4, vec![]).unwrap();
    let output = CheckedValueContract::new(
        kind_id(conduit_audio::AUDIO_PCM_INFO_ID),
        PCM16_BLOCK_MAXIMUM_BYTES,
        vec![],
    )
    .unwrap();
    let port = |name: &str, contract: &CheckedValueContract, direction| PortDescriptor {
        port_id: port_id(name),
        value_kind: contract.value_kind.clone(),
        direction,
        temporal: PortTemporal::Flow { closes: true },
        abnormal_kind: None,
    };
    let integer = |name: &str, default, minimum, maximum| KindConfigurationField {
        key: name.into(),
        default_value: ConfigurationValue::U64(default),
        rule: KindConfigurationRule::U64Range { minimum, maximum },
    };
    let mut kind = Kind {
        startup_parameters: vec![],
        shorthand: None,
        kind_id: kind_id(PCM16_BLOCK_KIND),
        kind_contract_revision: PCM16_BLOCK_REVISION.into(),
        inputs: vec![port("samples", &input, PortDirection::Input)],
        outputs: vec![port("pcm", &output, PortDirection::Output)],
        configuration: vec![
            integer("block-frames", 64, 1, u64::from(PCM16_BLOCK_MAXIMUM_FRAMES)),
            integer("clock-id", 1, 1, u64::MAX),
            integer("maximum-frames", 160, 1, 65536),
            integer("start-frame", 0, 0, u64::MAX),
        ],
        semantic_laws: vec![
            KindSemanticLaw::ValueContracts(vec![
                FrontValueContract {
                    location: FrontValueLocation::Input(port_id("samples")),
                    contract: input,
                },
                FrontValueContract {
                    location: FrontValueLocation::Output(port_id("pcm")),
                    contract: output,
                },
            ]),
            KindSemanticLaw::Terminal(KindTerminalBehavior::CompletesWhenInputsClose),
            KindSemanticLaw::ExternalEffects(ExternalEffectBehavior::None),
            KindSemanticLaw::TimeDependence(SemanticDependence::None),
            KindSemanticLaw::RandomDependence(SemanticDependence::None),
            KindSemanticLaw::ResourceDependence(SemanticDependence::None),
            KindSemanticLaw::Variability(VariabilityBehavior::DeterministicFromInputs),
            KindSemanticLaw::Replay(ReplayBehavior::Exact),
        ],
        limits: CapabilityLimits {
            max_active_instances: 4,
            max_queue_items: 1,
            max_queue_bytes: PCM16_BLOCK_MAXIMUM_BYTES,
        },
    };
    kind.startup_parameters = crate::startup_front(&kind.configuration);
    kind
}

pub fn install_pcm16_block_catalog(
    startup: &mut StartupCatalog,
    profiles: &mut ProfileCatalog,
) -> Result<(), String> {
    let kind = pcm16_block_semantic_contract();
    kind.validate()
        .map_err(|error| alloc::format!("{error:?}"))?;
    startup.insert(KindSignature {
        kind: PCM16_BLOCK_KIND.into(),
        startup_parameters: [
            ("block-frames", "64"),
            ("clock-id", "1"),
            ("maximum-frames", "160"),
            ("start-frame", "0"),
        ]
        .into_iter()
        .map(|(name, default)| StartupParameterSignature {
            name: name.into(),
            value_type: "Count".into(),
            default: Some(default.into()),
        })
        .collect(),
    })?;
    startup.insert_fore(PCM16_BLOCK_KIND, kind.checked_front())?;
    profiles
        .insert_kind(kind)
        .map_err(|error| alloc::format!("{error}"))
}
