//! Bounded per-reply observation derived from successful sink writes.

/// Committed frames in the most recent observed reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ReplyFrameProgress {
    pub reply: u64,
    pub frames_committed: u64,
}

pub(super) fn record(
    progress: &mut Option<ReplyFrameProgress>,
    reply: u64,
    newly_committed_frames: u64,
) {
    let frames_committed = progress
        .filter(|current| current.reply == reply)
        .map_or(0, |current| current.frames_committed)
        .saturating_add(newly_committed_frames);
    *progress = Some(ReplyFrameProgress {
        reply,
        frames_committed,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_frames_accumulate_only_within_the_same_reply() {
        let mut progress = None;
        record(&mut progress, 0, 480);
        record(&mut progress, 0, 240);
        record(&mut progress, 0, 0);
        assert_eq!(
            progress,
            Some(ReplyFrameProgress {
                reply: 0,
                frames_committed: 720,
            })
        );
        record(&mut progress, 1, 0);
        assert_eq!(
            progress,
            Some(ReplyFrameProgress {
                reply: 1,
                frames_committed: 0,
            })
        );
        record(&mut progress, 2, 120);
        assert_eq!(
            progress,
            Some(ReplyFrameProgress {
                reply: 2,
                frames_committed: 120,
            })
        );
    }
}
