//! Preserve a model reply boundary through bounded language segmentation.
use conduit_ai::{borrow_generated_turn_event, GeneratedTurnView, MAXIMUM_GENERATED_TURNS};
use conduit_tongues::{SpeakableSegment, StreamingSpeechCommitter};
use std::collections::VecDeque;

pub(super) struct TurnCommit {
    identity: String,
    ordinal: u16,
    chunks: u64,
    end_pending: bool,
}

impl TurnCommit {
    pub(super) fn new(identity: &str) -> Self {
        Self {
            identity: identity.into(),
            ordinal: 1,
            chunks: 0,
            end_pending: false,
        }
    }

    pub(super) fn push(
        &mut self,
        input: &[u8],
        committer: &mut StreamingSpeechCommitter,
        queue: &mut VecDeque<SpeakableSegment>,
    ) -> Result<(), String> {
        if self.ordinal > MAXIMUM_GENERATED_TURNS || self.end_pending || !queue.is_empty() {
            return Err("unadmitted speech turn".into());
        }
        match borrow_generated_turn_event(input).map_err(|why| format!("model turn: {why:?}"))? {
            GeneratedTurnView::Chunk {
                turn,
                sequence,
                text,
            } => {
                if turn != self.ordinal || sequence != self.chunks {
                    return Err("model turn chunk is out of order".into());
                }
                if self.chunks == 0 {
                    *committer = StreamingSpeechCommitter::new(format!(
                        "{}/turn/{}",
                        self.identity, self.ordinal
                    ))
                    .map_err(|why| format!("prepare turn speech: {why:?}"))?;
                }
                queue.extend(
                    committer
                        .push_generated_chunk(text)
                        .map_err(|why| format!("commit turn speech: {why:?}"))?,
                );
                self.chunks += 1;
            }
            GeneratedTurnView::Completed { turn } => {
                if turn != self.ordinal {
                    return Err("model completed another turn".into());
                }
                if self.chunks > 0 {
                    queue.extend(
                        committer
                            .close()
                            .map_err(|why| format!("close turn speech: {why:?}"))?,
                    );
                }
                self.end_pending = true;
            }
        }
        Ok(())
    }

    pub(super) fn close(&self) -> Result<(), String> {
        if self.chunks != 0 || self.end_pending {
            return Err("model stream closed before the current turn completed".into());
        }
        Ok(())
    }

    pub(super) fn emit(
        &mut self,
        segment: Option<SpeakableSegment>,
        output: &mut Vec<u8>,
    ) -> Result<bool, String> {
        if let Some(segment) = segment {
            output.extend_from_slice(&self.ordinal.to_le_bytes());
            serde_json::to_writer(&mut *output, &segment)
                .map_err(|why| format!("speech turn segment: {why}"))?;
        } else if self.end_pending {
            output.extend_from_slice(&self.ordinal.to_le_bytes());
            self.end_pending = false;
            self.chunks = 0;
            self.ordinal += 1;
        }
        Ok(!output.is_empty())
    }
}
