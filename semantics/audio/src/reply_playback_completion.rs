//! A speaker's successful observation of one completed PCM reply.

pub const REPLY_PLAYBACK_COMPLETION_VALUE_KIND: &str = "audio/reply-playback-completion@2";
pub const REPLY_PLAYBACK_COMPLETION_BYTES: usize = 53;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ObservedPcmDrain {
    pub frames: u64,
    pub blocks: u32,
    pub pcm_sha256: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "disposition", rename_all = "kebab-case")]
pub enum ReplyPlaybackCompletion {
    Drained {
        reply: u64,
        observed: ObservedPcmDrain,
    },
    Empty {
        reply: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidReplyPlaybackCompletion;

impl ReplyPlaybackCompletion {
    pub fn encode(self) -> [u8; REPLY_PLAYBACK_COMPLETION_BYTES] {
        let mut encoded = [0; REPLY_PLAYBACK_COMPLETION_BYTES];
        let reply = match self {
            Self::Drained { reply, observed } => {
                encoded[9..17].copy_from_slice(&observed.frames.to_le_bytes());
                encoded[17..21].copy_from_slice(&observed.blocks.to_le_bytes());
                encoded[21..].copy_from_slice(&observed.pcm_sha256);
                reply
            }
            Self::Empty { reply } => {
                encoded[0] = 1;
                reply
            }
        };
        encoded[1..9].copy_from_slice(&reply.to_le_bytes());
        encoded
    }

    pub fn decode(input: &[u8]) -> Result<Self, InvalidReplyPlaybackCompletion> {
        let input: &[u8; REPLY_PLAYBACK_COMPLETION_BYTES] = input
            .try_into()
            .map_err(|_| InvalidReplyPlaybackCompletion)?;
        let reply = u64::from_le_bytes(input[1..9].try_into().expect("fixed reply field"));
        match input[0] {
            0 => {
                let frames =
                    u64::from_le_bytes(input[9..17].try_into().expect("fixed frame field"));
                let blocks =
                    u32::from_le_bytes(input[17..21].try_into().expect("fixed block field"));
                if blocks == 0 || u64::from(blocks) > frames {
                    return Err(InvalidReplyPlaybackCompletion);
                }
                Ok(Self::Drained {
                    reply,
                    observed: ObservedPcmDrain {
                        frames,
                        blocks,
                        pcm_sha256: input[21..].try_into().expect("fixed digest field"),
                    },
                })
            }
            1 if input[9..].iter().all(|byte| *byte == 0) => Ok(Self::Empty { reply }),
            _ => Err(InvalidReplyPlaybackCompletion),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observation_has_exact_extent_and_preserves_successful_write_evidence() {
        let drained = ReplyPlaybackCompletion::Drained {
            reply: u64::MAX,
            observed: ObservedPcmDrain {
                frames: 18,
                blocks: 3,
                pcm_sha256: [0x12; 32],
            },
        };
        let empty = ReplyPlaybackCompletion::Empty { reply: u64::MAX };
        for completion in [drained, empty] {
            let encoded = completion.encode();
            assert_eq!(ReplyPlaybackCompletion::decode(&encoded), Ok(completion));
            assert!(ReplyPlaybackCompletion::decode(&encoded[..8]).is_err());
            let mut trailing = [0; REPLY_PLAYBACK_COMPLETION_BYTES + 1];
            trailing[..REPLY_PLAYBACK_COMPLETION_BYTES].copy_from_slice(&encoded);
            assert!(ReplyPlaybackCompletion::decode(&trailing).is_err());
        }
        let mut fabricated_empty = drained.encode();
        fabricated_empty[0] = 1;
        assert!(ReplyPlaybackCompletion::decode(&fabricated_empty).is_err());
        assert!(ReplyPlaybackCompletion::decode(&[0; REPLY_PLAYBACK_COMPLETION_BYTES]).is_err());
    }
}
