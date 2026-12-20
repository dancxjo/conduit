//! Read an already committed reply through the ordinary Face reader.
use super::*;
use conduit_chat::{
    BodyChatRole, BodyChatRoleForm, CHAT_MESSAGE_AUTHOR_ROLE, CHAT_REPLY_COMPLETE,
    CHAT_REPLY_SEQUENCE, CHAT_REPLY_STREAM, MAXIMUM_CHAT_REPLY_STREAM_BYTES,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpokenChatReplyRefusal {
    Reader(SpokenFaceRefusal),
    DifferentSource,
    InvalidSegment,
    SegmentGap,
    Terminal,
}

impl From<SpokenFaceRefusal> for SpokenChatReplyRefusal {
    fn from(value: SpokenFaceRefusal) -> Self {
        Self::Reader(value)
    }
}

/// Playback position for one admitted reply. Application history remains in the Face.
pub struct SpokenChatReply {
    reader: SpokenFaceSession,
    stream: String,
    next: u32,
    reading_segment: bool,
    terminal: bool,
    prepared_next: Option<SpokenFaceSession>,
    last_lookahead_revision: Option<u64>,
}

impl SpokenChatReply {
    pub fn new(face: Face, show: MaskShow, stream: &str) -> Result<Self, SpokenChatReplyRefusal> {
        if stream.is_empty() || stream.len() > MAXIMUM_CHAT_REPLY_STREAM_BYTES {
            return Err(SpokenChatReplyRefusal::InvalidSegment);
        }
        Ok(Self {
            reader: SpokenFaceSession::new(face, show)?,
            stream: stream.into(),
            next: 0,
            reading_segment: false,
            terminal: false,
            prepared_next: None,
            last_lookahead_revision: None,
        })
    }

    /// Keep the acknowledged prefix while adopting a newer Face of this source.
    pub fn refresh(&mut self, face: Face, show: MaskShow) -> Result<(), SpokenChatReplyRefusal> {
        if self.terminal {
            return Err(SpokenChatReplyRefusal::Terminal);
        }
        if self.reading_segment {
            return Err(SpokenFaceRefusal::SpeechPressure.into());
        }
        if face.revision <= self.reader.face().revision {
            return Err(SpokenFaceRefusal::StaleFace.into());
        }
        self.check_source(&face, &show)?;
        self.reader.refresh_silently(face, show)?;
        Ok(())
    }

    /// At most one upcoming row can be prepared while the current row drains.
    pub fn can_prepare_next_row(&self, revision: u64) -> bool {
        !self.terminal
            && self.reading_segment
            && self.prepared_next.is_none()
            && self.reader.pending.is_some()
            && self.reader.reading.is_none()
            && !self.reader.cancel_requested
            && self
                .last_lookahead_revision
                .is_none_or(|previous| revision > previous)
    }

    /// Prepare wording for the exact successor, without advancing the receipt cursor.
    pub fn prepare_next_row(
        &mut self,
        face: Face,
        show: MaskShow,
    ) -> Result<bool, SpokenChatReplyRefusal> {
        if !self.can_prepare_next_row(face.revision) {
            return Ok(false);
        }
        let (present, selected) = self.source();
        if face.revision < present.revision
            || (face.revision == present.revision && (&face != present || &show != selected))
        {
            return Err(SpokenFaceRefusal::StaleFace.into());
        }
        self.check_source(&face, &show)?;
        let ordinal = self
            .next
            .checked_add(1)
            .ok_or(SpokenChatReplyRefusal::Terminal)?;
        self.last_lookahead_revision = Some(face.revision);
        let (Some(text), _) = next_reply_row(&face, &self.stream, ordinal)? else {
            return Ok(false);
        };
        let text = text.to_owned();
        let mut prepared = SpokenFaceSession::new(face, show)?;
        prepared.turn = self.reader.turn;
        prepared.begin_message(text);
        self.prepared_next = Some(prepared);
        Ok(true)
    }

    /// Stage the first packet of the retained successor. Its delivery can only
    /// be acknowledged through the normal reader after the preceding row succeeds.
    pub fn next_prepared_segment_up_to(
        &mut self,
        maximum_text_bytes: usize,
    ) -> Result<Option<SpokenSegment>, SpokenChatReplyRefusal> {
        let Some(prepared) = self.prepared_next.as_mut() else {
            return Ok(None);
        };
        if prepared.pending.is_some() {
            return Ok(None);
        }
        prepared
            .next_segment_up_to(maximum_text_bytes)
            .map_err(Into::into)
    }

    fn check_source(&self, face: &Face, show: &MaskShow) -> Result<(), SpokenChatReplyRefusal> {
        let (present, selected) = self.source();
        if face.basis.body_id != present.basis.body_id
            || face.basis.wake_id != present.basis.wake_id
            || face.basis.plan_id != present.basis.plan_id
            || face.basis.active_play_id != present.basis.active_play_id
            || show.mask_plot != selected.mask_plot
            || show.planned_mask.plan.plan_id != selected.planned_mask.plan.plan_id
            || show.show.active_play_id != selected.show.active_play_id
        {
            return Err(SpokenChatReplyRefusal::DifferentSource);
        }
        Ok(())
    }

    /// Pull one packet through the regular speech path. Wait for another Face
    /// when the exact next segment is absent. Refuse if it has been skipped.
    pub fn next_segment_up_to(
        &mut self,
        maximum_text_bytes: usize,
    ) -> Result<Option<SpokenSegment>, SpokenChatReplyRefusal> {
        if self.terminal {
            return Err(SpokenChatReplyRefusal::Terminal);
        }
        if !(4..=MAXIMUM_SPEAKABLE_SEGMENT_BYTES).contains(&maximum_text_bytes) {
            return Err(SpokenFaceRefusal::InvalidValue.into());
        }
        if !self.stage_next()? {
            return Ok(None);
        }
        self.reader
            .next_segment_up_to(maximum_text_bytes)
            .map_err(Into::into)
    }

    /// The producer explicitly completed this reply, and every row through
    /// that boundary has received its terminal speaker acknowledgement.
    pub fn is_complete(&self) -> Result<bool, SpokenChatReplyRefusal> {
        if self.terminal || self.reading_segment {
            return Ok(false);
        }
        let (_, complete) = next_reply_row(self.reader.face(), &self.stream, self.next)?;
        Ok(complete)
    }

    pub fn has_pending_row(&self) -> bool {
        self.reading_segment
    }

    /// The exact source required by the existing selected speaker executor.
    pub fn source(&self) -> (&Face, &MaskShow) {
        (self.reader.face(), self.reader.show())
    }

    /// Prepare a bounded batch for the selected ordinary speaker Play.
    pub fn next_batch(&mut self) -> Result<Option<SpokenBatch>, SpokenChatReplyRefusal> {
        if !self.stage_next()? {
            return Ok(None);
        }
        self.reader.next_batch().map_err(Into::into)
    }

    fn stage_next(&mut self) -> Result<bool, SpokenChatReplyRefusal> {
        if self.terminal {
            return Err(SpokenChatReplyRefusal::Terminal);
        }
        if self.reading_segment {
            return Ok(true);
        }
        let (Some(text), _) = next_reply_row(self.reader.face(), &self.stream, self.next)? else {
            return Ok(false);
        };
        self.reader.begin_message(text.into());
        self.reading_segment = true;
        Ok(true)
    }

    /// Request the ordinary Mask cancellation. If audio is in flight, the
    /// selected output still owes its terminal acknowledgement.
    pub fn cancel(&mut self) -> Result<ReaderResult, SpokenChatReplyRefusal> {
        if self.terminal {
            return Err(SpokenChatReplyRefusal::Terminal);
        }
        self.prepared_next = None;
        let (cancel_stream_identity, interrupted) = if self.reading_segment {
            self.reader.stop_reading()?
        } else {
            (None, None)
        };
        if cancel_stream_identity.is_none() {
            self.reading_segment = false;
            self.terminal = true;
        }
        Ok(ReaderResult {
            interaction: None,
            reading: false,
            focused_clause: self.reader.focused_index(),
            cancel_stream_identity,
            interrupted,
        })
    }

    /// Advance the semantic ordinal only after the ordinary audio receipt
    /// completes the entire selected Face row, including any provider splits.
    pub fn acknowledge(
        &mut self,
        result: SpokenDelivery,
    ) -> Result<Option<SpokenTurnReceipt>, SpokenChatReplyRefusal> {
        let receipt = self.reader.acknowledge(result)?;
        self.complete_row(receipt.as_ref());
        Ok(receipt)
    }

    /// Accept the ordinary speaker receipt for the staged batch.
    pub fn acknowledge_batch(
        &mut self,
        result: SpokenBatchDelivery,
    ) -> Result<Option<SpokenTurnReceipt>, SpokenChatReplyRefusal> {
        let receipt = self.reader.acknowledge_batch(result)?;
        self.complete_row(receipt.as_ref());
        Ok(receipt)
    }

    fn complete_row(&mut self, receipt: Option<&SpokenTurnReceipt>) {
        if let Some(receipt) = receipt {
            self.reading_segment = false;
            let prepared = self.prepared_next.take();
            self.last_lookahead_revision = None;
            if receipt.outcome == SpokenTurnOutcome::Completed {
                if let Some(next) = self.next.checked_add(1) {
                    self.next = next;
                    if let Some(prepared) = prepared {
                        self.reader = prepared;
                        self.reading_segment = true;
                    }
                } else {
                    self.terminal = true;
                }
            } else {
                self.terminal = true;
            }
        }
    }
}

fn next_reply_row<'a>(
    face: &'a Face,
    stream: &str,
    next: u32,
) -> Result<(Option<&'a str>, bool), SpokenChatReplyRefusal> {
    let mut selected = None;
    let mut later = false;
    let mut maximum = None::<u32>;
    let mut completed = None;
    let body = FacePropertyValue::Count(u64::from(BodyChatRoleForm::encode(BodyChatRole::Body)[0]));
    for row in face.properties.iter().filter(|property| {
        property.name == CHAT_REPLY_STREAM
            && matches!(&property.value, FacePropertyValue::Text(value) if value == stream)
    }) {
        let find = |name| {
            face.properties
                .iter()
                .find(|property| property.subject == row.subject && property.name == name)
                .map(|property| &property.value)
        };
        if find(CHAT_MESSAGE_AUTHOR_ROLE) != Some(&body) {
            return Err(SpokenChatReplyRefusal::InvalidSegment);
        }
        let Some(FacePropertyValue::Count(sequence)) = find(CHAT_REPLY_SEQUENCE) else {
            return Err(SpokenChatReplyRefusal::InvalidSegment);
        };
        let sequence =
            u32::try_from(*sequence).map_err(|_| SpokenChatReplyRefusal::InvalidSegment)?;
        maximum = Some(maximum.map_or(sequence, |previous| previous.max(sequence)));
        if let Some(marker) = find(CHAT_REPLY_COMPLETE) {
            if marker != &FacePropertyValue::Count(1) || completed.replace(sequence).is_some() {
                return Err(SpokenChatReplyRefusal::InvalidSegment);
            }
        }
        if sequence == next {
            let mut rows = face.text.iter().filter(|text| text.subject == row.subject);
            let text = rows.next().ok_or(SpokenChatReplyRefusal::InvalidSegment)?;
            if selected.is_some() || text.text.is_empty() || rows.next().is_some() {
                return Err(SpokenChatReplyRefusal::InvalidSegment);
            }
            selected = Some(text.text.as_str());
        }
        later |= sequence > next;
    }
    if completed.is_some() && completed != maximum {
        return Err(SpokenChatReplyRefusal::InvalidSegment);
    }
    if selected.is_none() && later {
        Err(SpokenChatReplyRefusal::SegmentGap)
    } else {
        Ok((
            selected,
            completed.is_some_and(|last| last.checked_add(1) == Some(next)),
        ))
    }
}

#[cfg(test)]
mod tests;
