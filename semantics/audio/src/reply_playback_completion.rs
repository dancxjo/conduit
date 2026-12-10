//! A speaker's successful observation of one completed PCM reply.

pub const REPLY_PLAYBACK_COMPLETION_VALUE_KIND: &str = "audio/reply-playback-completion@1";
pub const REPLY_PLAYBACK_COMPLETION_BYTES: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "disposition", rename_all = "kebab-case")]
pub enum ReplyPlaybackCompletion {
    Drained { reply: u64 },
    Empty { reply: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidReplyPlaybackCompletion;

impl ReplyPlaybackCompletion {
    pub fn encode(self) -> [u8; REPLY_PLAYBACK_COMPLETION_BYTES] {
        let (tag, reply) = match self {
            Self::Drained { reply } => (0, reply),
            Self::Empty { reply } => (1, reply),
        };
        let mut encoded = [tag; REPLY_PLAYBACK_COMPLETION_BYTES];
        encoded[1..].copy_from_slice(&reply.to_le_bytes());
        encoded
    }

    pub fn decode(input: &[u8]) -> Result<Self, InvalidReplyPlaybackCompletion> {
        let &[tag, reply @ ..]: &[u8; REPLY_PLAYBACK_COMPLETION_BYTES] = input
            .try_into()
            .map_err(|_| InvalidReplyPlaybackCompletion)?;
        let reply = u64::from_le_bytes(reply);
        match tag {
            0 => Ok(Self::Drained { reply }),
            1 => Ok(Self::Empty { reply }),
            _ => Err(InvalidReplyPlaybackCompletion),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observation_has_exact_extent_and_preserves_disposition_and_reply() {
        let drained = ReplyPlaybackCompletion::Drained { reply: u64::MAX };
        let empty = ReplyPlaybackCompletion::Empty { reply: u64::MAX };
        assert_ne!(drained.encode(), empty.encode());
        for completion in [drained, empty] {
            let encoded = completion.encode();
            assert_eq!(ReplyPlaybackCompletion::decode(&encoded), Ok(completion));
            assert!(ReplyPlaybackCompletion::decode(&encoded[..8]).is_err());
            let mut trailing = [0; REPLY_PLAYBACK_COMPLETION_BYTES + 1];
            trailing[..REPLY_PLAYBACK_COMPLETION_BYTES].copy_from_slice(&encoded);
            assert!(ReplyPlaybackCompletion::decode(&trailing).is_err());
        }
        assert!(ReplyPlaybackCompletion::decode(&[2; REPLY_PLAYBACK_COMPLETION_BYTES]).is_err());
    }
}
