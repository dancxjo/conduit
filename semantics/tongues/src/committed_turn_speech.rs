//! One ordered Flow of speech segments and normal reply boundaries.
use conduit_core::{kind_id, Kind};
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog};

use crate::{decode_speakable_segment, SpeakableSegment, SpeechCommitRefusal};

pub const SPEECH_COMMIT_TURNS_KIND: &str = "speech/commit-generated-turns";
pub const COMMITTED_TURN_SPEECH_VALUE_KIND: &str = "speech/committed-turn-event@1";
pub const MAXIMUM_COMMITTED_TURN_SPEECH_BYTES: usize =
    2 + crate::MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES;

pub enum CommittedTurnSpeech {
    Segment(u16, SpeakableSegment),
    Completed(u16),
}

pub fn decode_committed_turn_speech(
    encoded: &[u8],
) -> Result<CommittedTurnSpeech, SpeechCommitRefusal> {
    let [low, high, payload @ ..] = encoded else {
        return Err(SpeechCommitRefusal::SegmentBoundExceeded);
    };
    let turn = u16::from_le_bytes([*low, *high]);
    if !(1..=conduit_ai::MAXIMUM_GENERATED_TURNS).contains(&turn)
        || encoded.len() > MAXIMUM_COMMITTED_TURN_SPEECH_BYTES
    {
        return Err(SpeechCommitRefusal::SegmentBoundExceeded);
    }
    if payload.is_empty() {
        return Ok(CommittedTurnSpeech::Completed(turn));
    }
    decode_speakable_segment(payload).map(|segment| CommittedTurnSpeech::Segment(turn, segment))
}

pub fn speech_commit_turns_contract() -> Kind {
    let mut kind = crate::speech_commit_contract().into_semantic_capability_contract();
    kind.kind_id = kind_id(SPEECH_COMMIT_TURNS_KIND);
    kind.kind_contract_revision = "conduit.speech/commit-generated-turns@2".into();
    kind.inputs[0].value_kind = kind_id(conduit_ai::GENERATED_TURN_EVENT_VALUE_KIND);
    kind.outputs[0].value_kind = kind_id(COMMITTED_TURN_SPEECH_VALUE_KIND);
    use conduit_core::{
        CheckedValueContract, FrontValueContract, FrontValueLocation, KindSemanticLaw,
    };
    kind.semantic_laws
        .push(KindSemanticLaw::ValueContracts(vec![
            FrontValueContract {
                location: FrontValueLocation::Input(kind.inputs[0].port_id.clone()),
                contract: CheckedValueContract::new(
                    kind.inputs[0].value_kind.clone(),
                    conduit_ai::MAXIMUM_GENERATED_TURN_EVENT_BYTES as u32,
                    vec![],
                )
                .expect("finite generation event"),
            },
            FrontValueContract {
                location: FrontValueLocation::Output(kind.outputs[0].port_id.clone()),
                contract: CheckedValueContract::new(
                    kind.outputs[0].value_kind.clone(),
                    MAXIMUM_COMMITTED_TURN_SPEECH_BYTES as u32,
                    vec![],
                )
                .expect("finite speech event"),
            },
        ]));
    kind
}

pub fn install_speech_commit_turns_catalog(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<(), String> {
    startup.insert_value_kind_alias(
        "CommittedTurnSpeech",
        kind_id(COMMITTED_TURN_SPEECH_VALUE_KIND),
    )?;
    startup.insert(KindSignature {
        kind: SPEECH_COMMIT_TURNS_KIND.into(),
        startup_parameters: vec![],
    })?;
    profile
        .insert_kind(speech_commit_turns_contract())
        .map_err(|error| error.to_string())
}
