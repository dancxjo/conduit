//! Prepared and per-reply memory backing for the complete speech committer.
use super::{is_generated_commit, GeneratedSpeechCommitHost};
use conduit_tongues::{
    CommittedReplySpeech, MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES, MAXIMUM_COMMITTED_SEGMENTS,
    MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES,
};

const REPLY_EVENT_ITEMS: usize = MAXIMUM_COMMITTED_SEGMENTS + 1;
const REPLY_EVENT_QUEUE_BYTES: usize =
    REPLY_EVENT_ITEMS * core::mem::size_of::<CommittedReplySpeech>();

fn ordered_reply(placement: &conduit_core::PlannedGear) -> bool {
    matches!(
        placement.kind_id.as_str(),
        conduit_tongues::SPEECH_COMMIT_REPLY_EVENTS_KIND
            | conduit_tongues::SPEECH_COMMIT_STREAMING_REPLIES_KIND
    )
}

/// Initial retained host table, queue headers and output buffers. Tongues'
/// segmentation scratch and the queued strings have separate runtime backing.
pub(in crate::installed_std) fn retained_reply_backing_bytes(
    fragment: &conduit_core::PlanFragment,
) -> Result<usize, &'static str> {
    let mut selected = fragment
        .placements
        .iter()
        .filter(|placement| is_generated_commit(placement));
    if selected.clone().next().is_none() {
        return Ok(0);
    }
    let slots = fragment
        .placements
        .len()
        .checked_mul(core::mem::size_of::<Option<GeneratedSpeechCommitHost>>())
        .ok_or("speech committer host table overflow")?;
    selected.try_fold(slots, |bytes, placement| {
        if !ordered_reply(placement)
            && placement.kind_id.as_str() != conduit_tongues::SPEECH_REPLY_COMMIT_KIND
        {
            return Err("speech committer profile needs separate retained backing");
        }
        bytes
            .checked_add(placement.gear_id.as_str().len())
            .and_then(|bytes| {
                bytes.checked_add(conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES as usize)
            })
            .and_then(|bytes| {
                bytes.checked_add(
                    conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS
                        * core::mem::size_of::<conduit_tongues::SpeakableSegment>(),
                )
            })
            .and_then(|bytes| {
                if ordered_reply(placement) {
                    bytes
                        .checked_add(placement.gear_id.as_str().len().checked_mul(2)?)?
                        .checked_add(REPLY_EVENT_QUEUE_BYTES)?
                        .checked_add(MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES)
                } else {
                    Some(bytes)
                }
            })
            .ok_or("speech committer host backing overflow")
    })
}

/// Keep one reply's allocation allowance per host because its queued strings
/// may survive while another selected committer runs.
pub(in crate::installed_std) fn reply_work_backing_bytes(
    fragment: &conduit_core::PlanFragment,
) -> Result<usize, &'static str> {
    fragment
        .placements
        .iter()
        .filter(|placement| is_generated_commit(placement))
        .try_fold(0usize, |bytes, placement| {
            if !ordered_reply(placement)
                && placement.kind_id.as_str() != conduit_tongues::SPEECH_REPLY_COMMIT_KIND
            {
                return Err("speech committer profile needs separate reply backing");
            }
            let reply = conduit_tongues::StreamingSpeechCommitter::complete_reply_backing_bytes(
                placement.gear_id.as_str().len(),
            )
            .ok_or("speech reply backing overflow")?;
            // Fixed diagnostic room for the bounded writer's overflow error.
            let decoded_chunk = if placement.kind_id.as_str()
                == conduit_tongues::SPEECH_COMMIT_STREAMING_REPLIES_KIND
            {
                conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_BYTES
            } else {
                0
            };
            bytes
                .checked_add(reply)
                .and_then(|total| total.checked_add(decoded_chunk))
                .and_then(|total| total.checked_add(2048))
                .and_then(|total| {
                    if ordered_reply(placement) {
                        // The event batch, reset identity, serialized segment, and
                        // envelope coexist with segmentation scratch and queued text.
                        let identity = placement.gear_id.as_str().len();
                        let escaped = (identity + conduit_tongues::MAXIMUM_SPEAKABLE_SEGMENT_BYTES)
                            .checked_mul(6)?
                            .checked_add(MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES)?;
                        total
                            .checked_add(REPLY_EVENT_QUEUE_BYTES)?
                            .checked_add(identity)?
                            .checked_add(escaped.checked_mul(4)?)?
                            .checked_add(MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES)
                    } else {
                        Some(total)
                    }
                })
                .ok_or("speech reply backing overflow")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_reply_scratch_fits_the_allowance_and_serialization_reuses_storage() {
        let identity = "reply/proof";
        let mut host = GeneratedSpeechCommitHost::new(identity, true).unwrap();
        let bound =
            conduit_tongues::StreamingSpeechCommitter::complete_reply_backing_bytes(identity.len())
                .unwrap();
        let quoted = format!(
            "\"{}\"",
            ".".repeat(conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES - 2)
        );
        let probe = crate::allocation_probe::begin();
        let result = host.execute(
            conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION,
            quoted.as_bytes(),
        );
        assert!(result.unwrap().is_some());
        let requested = probe.finish_bytes();
        assert!(requested <= bound, "{requested} against {bound}");
        assert_eq!(
            host.output.capacity(),
            conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES as usize
        );
    }
}
