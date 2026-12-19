//! Bind a Mask reader packet to a reply on the selected speaker Flow.
use super::{sha256_hex, SpokenAudioReceipt, SpokenDelivery, SpokenFaceRefusal, SpokenSegment};
use conduit_audio::{ReplyPlaybackCompletion, REPLY_PLAYBACK_COMPLETION_BYTES};
use conduit_core::ActivePlayIdentity;
use conduit_tongues::CommittedReplySpeech;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedReadingPacket {
    reply: u64,
    packet: SpokenSegment,
    selected_play: ActivePlayIdentity,
    provider_sha256: String,
}

impl ObservedReadingPacket {
    /// Bind the original text packet and the selected synthesis provider before
    /// queueing PCM work. The caller owns the admitted output Plan and Play.
    pub fn prepare(
        packet: SpokenSegment,
        reply: u64,
        selected_play: ActivePlayIdentity,
        provider_sha256: String,
    ) -> Result<Self, SpokenFaceRefusal> {
        if !selected_play.has_canonical_id() || !sha256_hex(&provider_sha256) {
            return Err(SpokenFaceRefusal::SpeechReceipt);
        }
        Ok(Self {
            reply,
            packet,
            selected_play,
            provider_sha256,
        })
    }

    /// One reader packet occupies one reply on the speaker Flow. The provider
    /// segment ordinal starts at zero within that reply. The original reader
    /// ordinal remains in custody until the speaker returns its receipt.
    pub fn segment_bytes(&self) -> Result<Vec<u8>, SpokenFaceRefusal> {
        let mut segment = self.packet.segment.clone();
        segment.sequence = 0;
        CommittedReplySpeech::Segment {
            reply: self.reply,
            segment,
        }
        .encode()
        .map_err(|_| SpokenFaceRefusal::InvalidValue)
    }

    pub fn completion_bytes(&self) -> Result<Vec<u8>, SpokenFaceRefusal> {
        CommittedReplySpeech::Completed { reply: self.reply }
            .encode()
            .map_err(|_| SpokenFaceRefusal::InvalidValue)
    }

    /// Accept the typed receipt returned by the exact speaker output Fore.
    /// A bad or foreign receipt leaves both the original packet and reader
    /// untouched. No device-drain receipt claims acoustic observation.
    pub fn observed_delivery(
        &self,
        play: &ActivePlayIdentity,
        bytes: &[u8],
    ) -> Result<SpokenDelivery, SpokenFaceRefusal> {
        const STEREO_S16_FRAME_BYTES: u32 = 4;
        if play != &self.selected_play || bytes.len() != REPLY_PLAYBACK_COMPLETION_BYTES {
            return Err(SpokenFaceRefusal::SpeechReceipt);
        }
        let completion =
            ReplyPlaybackCompletion::decode(bytes).map_err(|_| SpokenFaceRefusal::SpeechReceipt)?;
        let observed = match completion {
            ReplyPlaybackCompletion::Drained { reply, observed } if reply == self.reply => observed,
            ReplyPlaybackCompletion::Empty { reply } if reply == self.reply => {
                return Ok(SpokenDelivery::Failed(
                    "selected speaker drained no PCM".into(),
                ));
            }
            _ => return Err(SpokenFaceRefusal::SpeechReceipt),
        };
        let pcm_bytes = u32::try_from(observed.frames)
            .ok()
            .and_then(|frames| frames.checked_mul(STEREO_S16_FRAME_BYTES))
            .filter(|bytes| *bytes <= conduit_tongues::MAXIMUM_STREAM_PCM_BYTES)
            .ok_or(SpokenFaceRefusal::SpeechReceipt)?;
        use std::fmt::Write;
        let mut pcm_sha256 = String::with_capacity(64);
        for byte in observed.pcm_sha256 {
            write!(pcm_sha256, "{byte:02x}").expect("String formatting cannot fail");
        }
        Ok(SpokenDelivery::Completed(SpokenAudioReceipt {
            stream_identity: self.packet.segment.stream_identity.clone(),
            sequence: self.packet.segment.sequence,
            source_show_id: self.packet.show_id.clone(),
            speech_plan_id: play.plan_id.as_str().into(),
            speech_play_id: play.active_play_id.as_str().into(),
            text_sha256: self.packet.text_sha256.clone(),
            provider_sha256: self.provider_sha256.clone(),
            pcm_sha256,
            pcm_bytes,
        }))
    }
}
