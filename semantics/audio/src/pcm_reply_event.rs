//! A reply boundary ordered in the same Flow as its PCM.

use crate::PcmFrameHeader;

pub const PCM_REPLY_EVENT_VALUE_KIND: &str = "audio/pcm-reply-event@2";
pub const PCM_REPLY_EVENT_PREFIX_BYTES: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmReplyEvent<'a> {
    Frame { reply: u64, encoded: &'a [u8] },
    Completed { reply: u64 },
    SegmentCompleted { reply: u64, segment: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmReplyEventError {
    InvalidEncoding,
    InvalidFrame,
    OutputTooSmall,
}

impl<'a> PcmReplyEvent<'a> {
    pub fn decode(input: &'a [u8]) -> Result<Self, PcmReplyEventError> {
        let (prefix, payload) = input
            .split_at_checked(PCM_REPLY_EVENT_PREFIX_BYTES)
            .ok_or(PcmReplyEventError::InvalidEncoding)?;
        let reply = u64::from_le_bytes(prefix[1..].try_into().expect("fixed reply prefix"));
        match prefix[0] {
            0 => {
                PcmFrameHeader::decode_frame(payload)
                    .map_err(|_| PcmReplyEventError::InvalidFrame)?;
                Ok(Self::Frame {
                    reply,
                    encoded: payload,
                })
            }
            1 if payload.is_empty() => Ok(Self::Completed { reply }),
            2 if payload.len() == 8 => Ok(Self::SegmentCompleted {
                reply,
                segment: u64::from_le_bytes(payload.try_into().expect("fixed segment extent")),
            }),
            _ => Err(PcmReplyEventError::InvalidEncoding),
        }
    }

    pub fn encode_into(self, output: &mut [u8]) -> Result<usize, PcmReplyEventError> {
        let segment_bytes;
        let (tag, reply, payload) = match self {
            Self::Frame { reply, encoded } => {
                PcmFrameHeader::decode_frame(encoded)
                    .map_err(|_| PcmReplyEventError::InvalidFrame)?;
                (0, reply, encoded)
            }
            Self::Completed { reply } => (1, reply, &[][..]),
            Self::SegmentCompleted { reply, segment } => {
                segment_bytes = segment.to_le_bytes();
                (2, reply, &segment_bytes[..])
            }
        };
        let (prefix, storage) = output
            .split_at_mut_checked(PCM_REPLY_EVENT_PREFIX_BYTES)
            .ok_or(PcmReplyEventError::OutputTooSmall)?;
        let body = storage
            .get_mut(..payload.len())
            .ok_or(PcmReplyEventError::OutputTooSmall)?;
        prefix[0] = tag;
        prefix[1..].copy_from_slice(&reply.to_le_bytes());
        body.copy_from_slice(payload);
        Ok(PCM_REPLY_EVENT_PREFIX_BYTES + payload.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_pcm_frames_cannot_be_emitted_or_recovered_as_a_reply() {
        use crate::{PcmChannelLayout, PcmSampleRepresentation, PCM_FRAME_HEADER_ENCODED_LEN};

        let header = PcmFrameHeader::new(
            PcmSampleRepresentation::Signed16LittleEndian,
            48_000,
            PcmChannelLayout::StereoLeftRight,
            1,
            7,
            0,
            false,
        )
        .unwrap();
        let mut frame = [0; PCM_FRAME_HEADER_ENCODED_LEN + 4];
        frame[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
        frame[PCM_FRAME_HEADER_ENCODED_LEN..].copy_from_slice(&[1, 2, 3, 4]);
        let mut wire = [0; PCM_REPLY_EVENT_PREFIX_BYTES + PCM_FRAME_HEADER_ENCODED_LEN + 4];
        let complete = PcmReplyEvent::Frame {
            reply: 2,
            encoded: &frame,
        };
        let bytes = complete.encode_into(&mut wire).unwrap();
        assert_eq!(PcmReplyEvent::decode(&wire[..bytes]), Ok(complete));
        assert_eq!(
            PcmReplyEvent::decode(&wire[..bytes - 1]),
            Err(PcmReplyEventError::InvalidFrame)
        );
        let partial = PcmReplyEvent::Frame {
            reply: 2,
            encoded: &frame[..frame.len() - 1],
        };
        assert_eq!(
            partial.encode_into(&mut wire),
            Err(PcmReplyEventError::InvalidFrame)
        );
    }

    #[test]
    fn completion_has_exact_extent_and_preserves_reply_identity() {
        let event = PcmReplyEvent::Completed { reply: 42 };
        let mut output = [0; PCM_REPLY_EVENT_PREFIX_BYTES + 1];
        let length = event.encode_into(&mut output).unwrap();
        assert_eq!(PcmReplyEvent::decode(&output[..length]), Ok(event));
        assert_eq!(
            PcmReplyEvent::decode(&output),
            Err(PcmReplyEventError::InvalidEncoding)
        );
        assert_eq!(
            PcmReplyEvent::decode(&output[..length - 1]),
            Err(PcmReplyEventError::InvalidEncoding)
        );
    }
}
