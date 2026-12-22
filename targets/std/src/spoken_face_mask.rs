//! A mechanical, interactive spoken reading of one exact Face and Show.
//!
//! The reader has no application state. It traverses the same provenanced
//! Face clauses used by other linear Masks, and emits typed interactions only
//! through the Show that offered the action. A selected speech Host effect must
//! acknowledge each bounded segment before the reader advances.

use std::collections::BTreeMap;

use conduit_face::{
    Face, FaceActionAvailability, FacePropertyValue, FaceReadingCommand, FaceReadingCursor,
    FaceRelationshipKind, FaceRole, FaceUtteranceClause, FaceUtterancePlan,
    FaceUtteranceProvenance, MaskShow, UTF8_TEXT_VALUE_KIND,
};
use conduit_tongues::{SpeakableSegment, SpeechCommitReason, MAXIMUM_SPEAKABLE_SEGMENT_BYTES};
use sha2::{Digest, Sha256};

mod selection;
pub use selection::{select_spoken_outline, SpokenItemCursor, SpokenItemPage, SpokenOutline};
mod speech;
pub use speech::*;
mod batch;
pub use batch::*;
mod graph_voice;
mod voice;
use voice::voice_clauses;
pub use voice::{mechanical_face_clauses, primary_face_clauses};
mod command_validation;
mod encounter;
pub use encounter::{PreparedSpokenEncounter, SpokenEncounterTurn};
mod commands;
pub use commands::{
    CapturedChatTurn, SpokenChatAction, SpokenRecognitionInteraction, SpokenRecognitionRoute,
};
mod committed_chat;
pub use committed_chat::SpokenReplyProgress;
mod reply_window;
pub use reply_window::{SpokenReplyDispatch, SpokenReplyWindow};
mod reader_contract;
use reader_contract::{check_show, reading_refusal, Reading};
pub use reader_contract::{
    ProjectionSpeech, ReaderCommand, ReaderProjection, ReaderResult, SpokenFaceRefusal,
    SpokenTextReadout,
};
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::common::available_mask_show;

/// One bounded speech turn at a time. Only one segment may be in flight, so
/// producer pressure cannot turn an unacknowledged clip into a completed Show.
pub struct SpokenFaceSession {
    face: Face,
    show: MaskShow,
    cursor: FaceReadingCursor,
    item_cursor: Option<SpokenItemCursor>,
    voiced: Vec<String>,
    drafts: BTreeMap<(String, String), Vec<u8>>,
    reading: Option<Reading>,
    pending: Option<SpokenSegment>,
    pending_batch: Option<SpokenBatch>,
    completed_segments: u32,
    produced_pcm_bytes: u64,
    provider_sha256: Option<String>,
    correlation: Sha256,
    cancel_requested: bool,
    turn: u64,
    chat_reply: Option<ChatReplyPosition>,
    reply_cursor: Option<committed_chat::ReplyCursor>,
    sequence: u32,
    batch: u32,
}

impl SpokenFaceSession {
    pub fn new(face: Face, show: MaskShow) -> Result<Self, SpokenFaceRefusal> {
        check_show(&face, &show)?;
        let cursor = FaceReadingCursor::new(&face).map_err(reading_refusal)?;
        let voiced = voice_clauses(&face, cursor.plan())?;
        Ok(Self {
            face,
            show,
            cursor,
            item_cursor: None,
            voiced,
            drafts: BTreeMap::new(),
            reading: None,
            pending: None,
            pending_batch: None,
            completed_segments: 0,
            produced_pcm_bytes: 0,
            provider_sha256: None,
            correlation: Sha256::new(),
            cancel_requested: false,
            turn: 0,
            chat_reply: None,
            reply_cursor: None,
            sequence: 0,
            batch: 0,
        })
    }

    pub fn face(&self) -> &Face {
        &self.face
    }
    pub fn show(&self) -> &MaskShow {
        &self.show
    }
    pub fn focused_clause(&self) -> &FaceUtteranceClause {
        self.cursor.focused_clause()
    }
    pub fn focused_index(&self) -> usize {
        self.cursor.focused_index()
    }
    pub fn clause_count(&self) -> usize {
        self.cursor.clause_count()
    }
    #[cfg(test)]
    fn plan(&self) -> &FaceUtterancePlan {
        self.cursor.plan()
    }

    /// Consume the pending reading as text. This is a distinct output path
    /// from `next_segment`: it never acknowledges synthesis or playback.
    pub fn take_text_readout(&mut self) -> Result<Option<SpokenTextReadout>, SpokenFaceRefusal> {
        if self.pending.is_some() || self.pending_batch.is_some() {
            return Err(SpokenFaceRefusal::SpeechPressure);
        }
        let Some(reading) = self.reading.take() else {
            return Ok(None);
        };
        let clauses = match reading {
            Reading::Clauses {
                current,
                offset,
                speech,
            } => {
                let mut clauses = Vec::new();
                if let Some(index) = current {
                    // Audio may have used different wording for this same clause.
                    let text_offset = if speech == ProjectionSpeech::Exact {
                        offset
                    } else {
                        0
                    };
                    let clause = &self.cursor.plan().clauses[index];
                    clauses.push(match speech {
                        ProjectionSpeech::CivilMinute => {
                            voice::civil_minute(&self.face, clause)[offset..].to_owned()
                        }
                        ProjectionSpeech::BodyName => {
                            voice::body_name(&self.face, clause)[offset..].to_owned()
                        }
                        _ => self.voiced[index][text_offset..].to_owned(),
                    });
                }
                while self
                    .cursor
                    .next_read_clause(&self.face)
                    .map_err(reading_refusal)?
                    .is_some()
                {
                    let index = self.cursor.focused_index();
                    let clause = &self.cursor.plan().clauses[index];
                    clauses.push(match speech {
                        ProjectionSpeech::CivilMinute => voice::civil_minute(&self.face, clause),
                        ProjectionSpeech::BodyName => voice::body_name(&self.face, clause),
                        _ => self.voiced[index].clone(),
                    });
                }
                clauses
            }
            Reading::Message { text, offset } => vec![text[offset..].to_owned()],
        };
        // Text is a terminal readout too. Advance only the selection cursor,
        // without creating an audio receipt or claiming speaker delivery.
        if let Some(position) = self.chat_reply.take() {
            self.reply_cursor = Some(committed_chat::ReplyCursor::Consumed(position));
        }
        Ok(Some(SpokenTextReadout {
            face_id: self.face.identity.as_str().into(),
            face_revision: self.face.revision,
            show_id: self.show.show_id.as_str().into(),
            clauses,
        }))
    }

    /// Replace the exact Face/Show after the producer has accepted a change.
    /// The old local focus survives only if its provenance still exists.
    pub fn refresh(&mut self, face: Face, show: MaskShow) -> Result<(), SpokenFaceRefusal> {
        self.refresh_silently(face, show)?;
        self.cursor
            .command(&self.face, FaceReadingCommand::Repeat)
            .map_err(reading_refusal)?;
        self.begin_cursor_clauses(ProjectionSpeech::Exact);
        Ok(())
    }

    /// Accept a passive update while retaining stable focus and clearing queued wording.
    pub fn refresh_silently(
        &mut self,
        face: Face,
        show: MaskShow,
    ) -> Result<(), SpokenFaceRefusal> {
        if self.pending.is_some()
            || self.pending_batch.is_some()
            || (self.chat_reply.is_some() && self.reading.is_some())
        {
            return Err(SpokenFaceRefusal::SpeechPressure);
        }
        check_show(&face, &show)?;
        let next = FaceReadingCursor::new(&face).map_err(reading_refusal)?;
        let voiced = voice_clauses(&face, next.plan())?;
        self.cursor.replace(next);
        if self.face.basis.body_id != face.basis.body_id
            || self.face.basis.wake_id != face.basis.wake_id
        {
            self.reply_cursor = None;
        }
        self.face = face;
        self.show = show;
        self.voiced = voiced;
        self.drafts.clear();
        self.reading = None;
        Ok(())
    }

    /// Demand-driven segmentation. The previous packet must have a terminal
    /// audio outcome before another one is offered. Read-all needs no giant
    /// assembled speech string or whole-view PCM allocation.
    pub fn next_segment(&mut self) -> Result<Option<SpokenSegment>, SpokenFaceRefusal> {
        self.next_segment_up_to(MAXIMUM_SPEAKABLE_SEGMENT_BYTES)
    }

    /// Use a smaller UTF-8 text budget when the selected speech Back has a
    /// tighter, provider-dependent audio-time budget. The default remains the
    /// portable maximum; neither limit predicts actual PCM duration.
    pub fn next_segment_up_to(
        &mut self,
        maximum_text_bytes: usize,
    ) -> Result<Option<SpokenSegment>, SpokenFaceRefusal> {
        if !(4..=MAXIMUM_SPEAKABLE_SEGMENT_BYTES).contains(&maximum_text_bytes) {
            return Err(SpokenFaceRefusal::InvalidValue);
        }
        if self.pending.is_some() || self.pending_batch.is_some() {
            return Err(SpokenFaceRefusal::SpeechPressure);
        }
        if matches!(self.reading, Some(Reading::Clauses { current: None, .. })) {
            if self
                .cursor
                .next_read_clause(&self.face)
                .map_err(reading_refusal)?
                .is_some()
            {
                if let Some(Reading::Clauses { current, .. }) = &mut self.reading {
                    *current = Some(self.cursor.focused_index());
                }
            } else {
                self.reading = None;
                return Ok(None);
            }
        }
        let Some(reading) = &mut self.reading else {
            return Ok(None);
        };
        let graph_wording;
        let (text, clause_index, provenance, offset) = match reading {
            Reading::Clauses {
                current,
                offset,
                speech,
            } => {
                let index = current.expect("clause was obtained from the current Face cursor");
                let clause = &self.cursor.plan().clauses[index];
                let wording = if *speech == ProjectionSpeech::Graph {
                    graph_wording = graph_voice::wording(&self.face, clause, &self.voiced[index]);
                    &graph_wording
                } else if *speech == ProjectionSpeech::CivilMinute {
                    graph_wording = voice::civil_minute(&self.face, clause);
                    &graph_wording
                } else if *speech == ProjectionSpeech::BodyName {
                    graph_wording = voice::body_name(&self.face, clause);
                    &graph_wording
                } else {
                    &self.voiced[index]
                };
                (
                    wording,
                    Some(index),
                    Some(clause.provenance.clone()),
                    offset,
                )
            }
            Reading::Message { text, offset } => (&*text, None, None, offset),
        };
        let remaining = &text[*offset..];
        let cut = split_at_char_boundary(remaining, maximum_text_bytes);
        let part = remaining[..cut].to_string();
        *offset += cut;
        let finished_piece = *offset == text.len();
        match reading {
            Reading::Clauses {
                current, offset, ..
            } if finished_piece => {
                *offset = 0;
                // Look ahead through the admitted reading selection. Excluded
                // detail may remain in the full Face after its final selected
                // clause; it must not keep a fully delivered turn open.
                if self
                    .cursor
                    .next_read_clause(&self.face)
                    .map_err(reading_refusal)?
                    .is_some()
                {
                    *current = Some(self.cursor.focused_index());
                } else {
                    self.reading = None;
                }
            }
            Reading::Message { .. } if finished_piece => {
                self.reading = None;
            }
            _ => {}
        }
        if self.sequence == 32 {
            self.batch += 1;
            self.sequence = 0;
        }
        let stream_identity = format!(
            "face/{}/{}/turn/{}/batch/{}",
            self.face.identity.as_str(),
            self.face.revision,
            self.turn,
            self.batch
        );
        let reason = if self.reading.is_none() || self.sequence == 31 {
            SpeechCommitReason::FinalFlush
        } else {
            SpeechCommitReason::TonguesBoundary
        };
        let segment = SpeakableSegment::new(stream_identity, self.sequence, part.clone(), reason)
            .map_err(|_| SpokenFaceRefusal::InvalidValue)?;
        self.sequence += 1;
        let packet = SpokenSegment {
            chat_reply: self.chat_reply,
            face_id: self.face.identity.as_str().into(),
            face_revision: self.face.revision,
            show_id: self.show.show_id.as_str().into(),
            clause_index,
            clause_provenance: provenance,
            text_sha256: format!("{:x}", Sha256::digest(part.as_bytes())),
            segment,
        };
        self.pending = Some(packet.clone());
        Ok(Some(packet))
    }

    pub fn acknowledge(
        &mut self,
        delivery: SpokenDelivery,
    ) -> Result<Option<SpokenTurnReceipt>, SpokenFaceRefusal> {
        let packet = self
            .pending
            .take()
            .ok_or(SpokenFaceRefusal::SpeechReceipt)?;
        match delivery {
            SpokenDelivery::Completed(receipt) => {
                if receipt.stream_identity != packet.segment.stream_identity
                    || receipt.sequence != packet.segment.sequence
                    || receipt.source_show_id != packet.show_id
                    || receipt.speech_plan_id.is_empty()
                    || receipt.speech_play_id.is_empty()
                    || receipt.text_sha256 != packet.text_sha256
                    || receipt.pcm_bytes == 0
                    || receipt.pcm_bytes > conduit_tongues::MAXIMUM_STREAM_PCM_BYTES
                    || !sha256_hex(&receipt.provider_sha256)
                    || !sha256_hex(&receipt.pcm_sha256)
                {
                    self.pending = Some(packet);
                    return Err(SpokenFaceRefusal::SpeechReceipt);
                }
                if self
                    .provider_sha256
                    .as_ref()
                    .is_some_and(|provider| provider != &receipt.provider_sha256)
                {
                    self.pending = Some(packet);
                    return Err(SpokenFaceRefusal::SpeechReceipt);
                }
                self.provider_sha256 = Some(receipt.provider_sha256.clone());
                self.completed_segments += 1;
                self.produced_pcm_bytes += u64::from(receipt.pcm_bytes);
                self.correlation.update(receipt.stream_identity.as_bytes());
                self.correlation.update(receipt.sequence.to_le_bytes());
                self.correlation.update(receipt.source_show_id.as_bytes());
                self.correlation.update(receipt.speech_plan_id.as_bytes());
                self.correlation.update(receipt.speech_play_id.as_bytes());
                self.correlation.update(receipt.text_sha256.as_bytes());
                self.correlation.update(receipt.pcm_sha256.as_bytes());
                self.correlation.update(receipt.pcm_bytes.to_le_bytes());
                if self.reading.is_none() {
                    let outcome = if self.cancel_requested {
                        SpokenTurnOutcome::Cancelled
                    } else {
                        SpokenTurnOutcome::Completed
                    };
                    return Ok(Some(self.finish_turn(outcome)));
                }
                Ok(None)
            }
            SpokenDelivery::Cancelled => {
                self.reading = None;
                Ok(Some(self.finish_turn(SpokenTurnOutcome::Cancelled)))
            }
            SpokenDelivery::Failed(reason) => {
                self.reading = None;
                Ok(Some(self.finish_turn(SpokenTurnOutcome::Failed(reason))))
            }
        }
    }

    fn check_current(&self, face: &Face, show: &MaskShow) -> Result<(), SpokenFaceRefusal> {
        if face != &self.face {
            return Err(SpokenFaceRefusal::StaleFace);
        }
        if show != &self.show {
            return Err(SpokenFaceRefusal::StaleShow);
        }
        check_show(face, show)
    }
    fn focused_action(&self) -> Option<&conduit_face::FaceAction> {
        let id = match &self.cursor.focused_clause().provenance {
            FaceUtteranceProvenance::Action(value) => value.identity(),
            FaceUtteranceProvenance::ActionArgument(value) => value.action_identity(),
            _ => return None,
        };
        self.face
            .actions
            .iter()
            .find(|action| action.identity == *id)
    }
    fn begin_cursor_clauses(&mut self, speech: ProjectionSpeech) {
        self.begin_turn();
        self.reading = Some(Reading::Clauses {
            current: None,
            offset: 0,
            speech,
        });
    }
    fn begin_message(&mut self, text: String) {
        self.cursor
            .command(&self.face, FaceReadingCommand::Stop)
            .expect("stopping a Face reading is always valid");
        self.begin_turn();
        self.reading = Some(Reading::Message { text, offset: 0 });
    }
    fn begin_turn(&mut self) {
        self.turn += 1;
        self.chat_reply = None;
        self.sequence = 0;
        self.batch = 0;
        self.reset_correlation();
    }
    fn reset_correlation(&mut self) {
        self.completed_segments = 0;
        self.produced_pcm_bytes = 0;
        self.provider_sha256 = None;
        self.correlation = Sha256::new();
        self.cancel_requested = false;
    }
    fn finish_turn(&mut self, outcome: SpokenTurnOutcome) -> SpokenTurnReceipt {
        self.cursor
            .command(&self.face, FaceReadingCommand::Stop)
            .expect("stopping a Face reading is always valid");
        self.finish_turn_receipt(outcome)
    }
    fn finish_turn_receipt(&mut self, outcome: SpokenTurnOutcome) -> SpokenTurnReceipt {
        let chat_reply = self.chat_reply.take();
        if let Some(position) = chat_reply {
            use committed_chat::ReplyCursor;
            self.reply_cursor = Some(match &outcome {
                SpokenTurnOutcome::Completed => ReplyCursor::Consumed(position),
                SpokenTurnOutcome::Cancelled | SpokenTurnOutcome::Failed(_) => {
                    ReplyCursor::Interrupted(position)
                }
            });
        }
        SpokenTurnReceipt {
            chat_reply,
            face_id: self.face.identity.as_str().into(),
            face_revision: self.face.revision,
            show_id: self.show.show_id.as_str().into(),
            completed_segments: std::mem::take(&mut self.completed_segments),
            produced_pcm_bytes: std::mem::take(&mut self.produced_pcm_bytes),
            provider_sha256: self.provider_sha256.take(),
            correlation_sha256: format!("{:x}", std::mem::take(&mut self.correlation).finalize()),
            outcome,
        }
    }
}

fn sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
