//! Bounded lookahead for one admitted Chat interaction. Only the current
//! batch can receive a delivery receipt. A preview permits synthesis only.
use super::*;

/// A quiet poll is distinct from the end of the source. Stopped windows
/// cannot dispatch again. Only delivery receipts describe acoustic effects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpokenReplyDispatch {
    Waiting,
    Batch(SpokenBatch),
    SourceClosed,
    Stopped,
}

pub struct SpokenReplyWindow {
    reader: SpokenFaceSession,
    identity: String,
    maximum: usize,
    preview: Option<SpokenBatch>,
    stopped: bool,
}

impl SpokenReplyWindow {
    pub fn new(
        face: Face,
        show: MaskShow,
        identity: &str,
        maximum: usize,
    ) -> Result<Self, SpokenFaceRefusal> {
        if !(4..=MAXIMUM_SPEAKABLE_SEGMENT_BYTES).contains(&maximum)
            || identity.is_empty()
            || identity.len() > conduit_face::MAX_FACE_ID_BYTES
        {
            return Err(SpokenFaceRefusal::InvalidValue);
        }
        Ok(Self {
            reader: SpokenFaceSession::new(face, show)?,
            identity: identity.into(),
            maximum,
            preview: None,
            stopped: false,
        })
    }

    fn check_source(&self, face: &Face, show: &MaskShow) -> Result<(), SpokenFaceRefusal> {
        if let Some(packet) = &self.preview {
            if face.revision < packet.face_revision
                || (face.revision == packet.face_revision
                    && face.identity.as_str() != packet.face_id)
            {
                return Err(SpokenFaceRefusal::StaleFace);
            }
            if face.revision == packet.face_revision
                && show.show_id.as_str() != packet.source_show_id
            {
                return Err(SpokenFaceRefusal::StaleShow);
            }
        }
        let old = self.reader.face();
        let prior = self.reader.show();
        if face.revision < old.revision
            || face.basis.body_id != old.basis.body_id
            || face.basis.wake_id != old.basis.wake_id
            || face.basis.plan_id != old.basis.plan_id
            || face.basis.active_play_id != old.basis.active_play_id
        {
            return Err(SpokenFaceRefusal::StaleFace);
        }
        if face.revision == old.revision {
            return self.reader.check_current(face, show);
        }
        if show.mask_plot != prior.mask_plot
            || show.planned_mask.plan.plan_id != prior.planned_mask.plan.plan_id
            || show.show.active_play_id != prior.show.active_play_id
        {
            return Err(SpokenFaceRefusal::StaleShow);
        }
        check_show(face, show)
    }

    // A single committed row can exceed a closing Tongues Flow. Rebind
    // only the unchanged row at the exact position, retaining its UTF-8
    // offset and packet numbering. Preparation cannot consume a receipt.
    fn continuation(
        &self,
        face: &Face,
        show: &MaskShow,
    ) -> Result<SpokenFaceSession, SpokenFaceRefusal> {
        let reader = &self.reader;
        let (Some(Reading::Message { text, offset }), Some(position)) =
            (&reader.reading, reader.chat_reply)
        else {
            return Err(SpokenFaceRefusal::ChatReplyOutOfOrder);
        };
        let rows = conduit_chat::committed_chat_replies_for_turn(face, &self.identity)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        if !rows.iter().any(|row| {
            *row.turn() == position.turn && *row.index() == position.index && row.text() == text
        }) {
            return Err(SpokenFaceRefusal::ChatReplyOutOfOrder);
        }
        let mut next = SpokenFaceSession::new(face.clone(), show.clone())?;
        next.turn = reader.turn;
        next.batch = reader.batch;
        next.sequence = reader.sequence;
        next.chat_reply = Some(position);
        next.reading = Some(Reading::Message {
            text: text.clone(),
            offset: *offset,
        });
        Ok(next)
    }

    /// Return one speculative synthesis input only once. Reuse its output
    /// only when the full batch equals a subsequent dispatch() result.
    pub fn preview(
        &mut self,
        face: &Face,
        show: &MaskShow,
    ) -> Result<Option<SpokenBatch>, SpokenFaceRefusal> {
        self.check_source(face, show)?;
        if self.stopped || self.preview.is_some() {
            return Ok(None);
        }
        let Some(position) = self
            .reader
            .pending_batch
            .as_ref()
            .and_then(|p| p.segments.first()?.chat_reply)
        else {
            return Ok(None);
        };
        if self.reader.reading.is_some() {
            self.preview = self.continuation(face, show)?.next_batch_with_limits(
                conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS,
                self.maximum,
            )?;
            return Ok(self.preview.clone());
        }
        let rows = conduit_chat::committed_chat_replies_for_turn(face, &self.identity)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        let Some(row) = rows
            .into_iter()
            .find(|row| (*row.turn(), *row.index()) > (position.turn, position.index))
        else {
            return Ok(None);
        };
        if *row.turn() != position.turn || position.index.checked_add(1) != Some(*row.index()) {
            return Err(SpokenFaceRefusal::ChatReplyOutOfOrder);
        }
        let mut next = SpokenFaceSession::new(face.clone(), show.clone())?;
        next.turn = self.reader.turn;
        next.begin_message(row.text().clone());
        next.chat_reply = Some(ChatReplyPosition {
            turn: *row.turn(),
            index: *row.index(),
        });
        self.preview =
            next.next_batch_with_limits(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS, self.maximum)?;
        Ok(self.preview.clone())
    }

    /// Always select against the current Show. A stale preview cannot direct
    /// playback, and an outstanding delivery applies pressure without advancing.
    pub fn dispatch(
        &mut self,
        face: &Face,
        show: &MaskShow,
    ) -> Result<Option<SpokenBatch>, SpokenFaceRefusal> {
        Ok(match self.poll_dispatch(face, show)? {
            SpokenReplyDispatch::Batch(batch) => Some(batch),
            _ => None,
        })
    }

    /// Return to listening only after the matching source closes and the
    /// last pending batch has been acknowledged. A stop requires separate
    /// cancellation handling, even if the source has already closed.
    pub fn poll_dispatch(
        &mut self,
        face: &Face,
        show: &MaskShow,
    ) -> Result<SpokenReplyDispatch, SpokenFaceRefusal> {
        if self.stopped {
            return Ok(SpokenReplyDispatch::Stopped);
        }
        if self.reader.pending_batch.is_some() {
            return Err(SpokenFaceRefusal::SpeechPressure);
        }
        self.check_source(face, show)?;
        if self.reader.reading.is_none() {
            if face.revision != self.reader.face().revision {
                self.reader.refresh_silently(face.clone(), show.clone())?;
            }
            self.preview = None;
            match self
                .reader
                .poll_body_reply_for_turn(face, show, &self.identity)?
            {
                SpokenReplyProgress::Waiting => return Ok(SpokenReplyDispatch::Waiting),
                SpokenReplyProgress::SourceClosed => return Ok(SpokenReplyDispatch::SourceClosed),
                SpokenReplyProgress::Interrupted(_) => return Ok(SpokenReplyDispatch::Stopped),
                SpokenReplyProgress::Segment(_) => {}
            }
        } else {
            if face.revision != self.reader.face().revision {
                let mut next = self.continuation(face, show)?;
                // Carry only acknowledged effects into the new Show. The
                // correlation includes each batch's original Face and Show.
                next.reply_cursor = self.reader.reply_cursor;
                next.completed_segments = self.reader.completed_segments;
                next.produced_pcm_bytes = self.reader.produced_pcm_bytes;
                next.provider_sha256 = self.reader.provider_sha256.take();
                next.correlation = std::mem::take(&mut self.reader.correlation);
                self.reader = next;
            }
            self.preview = None;
        }
        self.reader
            .next_batch_with_limits(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS, self.maximum)?
            .map(SpokenReplyDispatch::Batch)
            .ok_or(SpokenFaceRefusal::ChatReplyOutOfOrder)
    }

    pub fn acknowledge(
        &mut self,
        delivery: SpokenBatchDelivery,
    ) -> Result<Option<SpokenTurnReceipt>, SpokenFaceRefusal> {
        let receipt = self.reader.acknowledge_batch(delivery)?;
        if receipt
            .as_ref()
            .is_some_and(|r| r.outcome != SpokenTurnOutcome::Completed)
        {
            self.stopped = true;
            self.preview = None;
        }
        Ok(receipt)
    }

    pub fn stop(
        &mut self,
        face: &Face,
        show: &MaskShow,
        sequence: u64,
    ) -> Result<ReaderResult, SpokenFaceRefusal> {
        self.stopped = true;
        self.preview = None;
        self.reader
            .command(face, show, ReaderCommand::Stop, sequence)
    }
}

#[cfg(test)]
#[path = "tests/reply_window.rs"]
mod tests;
