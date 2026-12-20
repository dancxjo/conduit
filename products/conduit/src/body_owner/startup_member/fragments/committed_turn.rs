//! Admit committed recognition through the current spoken Mask in the same Wake.
use super::{reading_output::SelectedReading, Owner};
use conduit_body::{BodyPlan, BodyPlayIdentity};
use conduit_core::{ConnectionTrack, FragmentId, PlanId, PortDirection, PortId, PortTemporal};
use conduit_std_host::{
    spoken_face_mask::{
        CommittedSpokenTurn, SpokenChatReply, SpokenFaceRefusal, SpokenFaceSession,
    },
    BodyLiveForeAdmission, CommittedMemberFragments, MemberFragmentPreparationReceipt, StdHost,
};
use conduit_text::{AddressDetection, AddressSet};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

#[path = "committed_turn/timing.rs"]
mod timing;
use timing::ReplyTiming;

const TURN_BYTES: usize = conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES;
const FOLLOWUP_WINDOW: Duration = Duration::from_secs(45);

struct AwaitingReply {
    prior_streams: BTreeSet<String>,
    last_examined_revision: u64,
    lookahead_revision: Option<u64>,
    reader: Option<SpokenChatReply>,
    deadline: Instant,
}

#[derive(Default)]
struct ReturnedTextObservation {
    count: u64,
    last: Option<(u64, u64)>,
}

pub(super) struct CommittedTurn {
    fragment: FragmentId,
    plan: PlanId,
    port: PortId,
    addresses: AddressSet,
    active_until: Option<Instant>,
    returned_text: ReturnedTextObservation,
    pending: Option<(u64, usize, Instant)>,
    bytes: [u8; TURN_BYTES],
    reading: Option<SpokenFaceSession>,
    reply: Option<AwaitingReply>,
    reply_timing: Option<ReplyTiming>,
    output: Option<super::reading_output::ReadingOutput>,
}

impl CommittedTurn {
    pub(super) fn prepare(
        plan: &BodyPlan,
        host: &StdHost,
        body_name: &str,
    ) -> Result<Option<Self>, String> {
        let current = host.advertisement();
        let mut selected = None;
        for fragment in plan.plots.iter().flat_map(|part| &part.plan.fragments) {
            if fragment.host_id != current.host_id
                || fragment.boot_id != current.boot_id
                || fragment.offer_generation != current.offer_generation
            {
                continue;
            }
            for port in &fragment.fore_ports {
                if port.direction != PortDirection::Output
                    || port.front_port_id.as_str() != "turn"
                    || port.value_kind.as_str() != conduit_tongues::CHAT_MESSAGE_VALUE_KIND
                {
                    continue;
                }
                if selected.is_some()
                    || port.track != ConnectionTrack::Payload
                    || port.temporal != (PortTemporal::Flow { closes: true })
                    || port.byte_capacity as usize > TURN_BYTES
                    || port.selected_line.is_some()
                    || port.gear_port_id.as_str() != "message"
                    || !fragment.placements.iter().any(|gear| {
                        gear.placement_id == port.placement_id
                            && gear.kind_id.as_str() == conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND
                            && gear.kind_contract_revision.as_str()
                                == conduit_tongues::COMMIT_RECOGNIZED_TURN_REVISION
                    })
                {
                    return Err(
                        "spoken input requires one exact local recognition commit Fore".into(),
                    );
                }
                let first = body_name.split_whitespace().next().unwrap_or(body_name);
                let names = [body_name, first];
                let addresses =
                    AddressSet::new(&names[..if first == body_name { 1 } else { 2 }])
                        .map_err(|error| format!("current Body addresses refused: {error:?}"))?;
                selected = Some(Self {
                    fragment: fragment.fragment_id.clone(),
                    plan: fragment.plan_id.clone(),
                    port: port.front_port_id.clone(),
                    addresses,
                    active_until: None,
                    returned_text: ReturnedTextObservation::default(),
                    pending: None,
                    bytes: [0; TURN_BYTES],
                    reading: None,
                    reply: None,
                    reply_timing: None,
                    output: super::reading_output::ReadingOutput::prepare(plan, host)?,
                });
            }
        }
        Ok(selected)
    }

    pub(super) fn speaker_is_available(
        &self,
        receipt: &MemberFragmentPreparationReceipt,
        active: &CommittedMemberFragments,
    ) -> bool {
        self.output
            .as_ref()
            .is_some_and(|output| output.is_available(receipt, active))
    }

    pub(super) fn acknowledge_stopped_output(&mut self) -> Result<(), String> {
        if let Some(output) = self.output.as_mut() {
            if let Some(reader) = self.reading.as_mut() {
                output.acknowledge_stopped(SelectedReading::Face(reader))?;
            } else if let Some(reader) = self.reply.as_mut().and_then(|reply| reply.reader.as_mut())
            {
                output.acknowledge_stopped(SelectedReading::Reply(reader))?;
            }
        }
        self.reading = None;
        self.reply = None;
        Ok(())
    }

    pub(super) fn reading_receipt(&self) -> Option<serde_json::Value> {
        self.output.as_ref()?.receipt()
    }

    pub(super) fn returned_text_receipt(&self) -> Option<serde_json::Value> {
        let (recognition_sequence, playback_reply) = self.returned_text.last?;
        Some(serde_json::json!({
            "reason": "exact-recent-unaddressed-playback-text",
            "count": self.returned_text.count,
            "recognition_fore_sequence": recognition_sequence,
            "playback_reply_ordinal": playback_reply,
        }))
    }

    pub(super) fn has_pending_turn(&self) -> bool {
        self.pending.is_some() || self.reading.is_some() || self.reply.is_some()
    }

    pub(super) fn advance(
        &mut self,
        owner: &mut Owner,
        receipt: &MemberFragmentPreparationReceipt,
        active: &mut CommittedMemberFragments,
        mask: Option<&super::mask_boundary::MaskBoundary>,
    ) -> Result<bool, String> {
        let newly_delivered = self.accept_recognition(receipt, active)?;
        if let Some(reader) = &mut self.reading {
            let output = self
                .output
                .as_mut()
                .ok_or("active reading lost its selected output")?;
            let (progressed, ended) =
                output.advance(SelectedReading::Face(reader), receipt, active)?;
            if ended {
                self.reading = None;
                self.active_until = Some(
                    Instant::now()
                        .checked_add(FOLLOWUP_WINDOW)
                        .ok_or("spoken follow-up deadline overflow")?,
                );
            }
            return Ok(progressed || newly_delivered);
        }
        if self.reply.is_some() {
            return self
                .advance_reply(owner, receipt, active, mask)
                .map(|progressed| progressed || newly_delivered);
        }
        Ok(self.dispatch(owner, &receipt.global_play, mask)? || newly_delivered)
    }

    fn accept_recognition(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
        active: &mut CommittedMemberFragments,
    ) -> Result<bool, String> {
        if self.pending.is_some() {
            return Ok(false);
        }
        let index = receipt
            .fragments
            .iter()
            .position(|part| part.fragment_id == self.fragment && part.play.plan_id == self.plan)
            .ok_or("spoken input has no exact prepared fragment")?;
        let fragment = active
            .get_mut(index)
            .filter(|fragment| fragment.identity() == &receipt.fragments[index].play)
            .ok_or("spoken input fragment differs from its preparation receipt")?;
        let mut outside_bound = false;
        let delivered = fragment.runtime_mut().deliver_local_fore(
            &self.port,
            ConnectionTrack::Payload,
            |_, sequence, bytes| {
                let Some(buffer) = self.bytes.get_mut(..bytes.len()) else {
                    outside_bound = true;
                    return false;
                };
                buffer.copy_from_slice(bytes);
                self.pending = Some((sequence, bytes.len(), Instant::now()));
                true
            },
        )?;
        if outside_bound {
            return Err("committed recognition exceeds its checked turn bound".into());
        }
        if delivered {
            let (sequence, _, _) = self.pending.expect("delivered recognition is retained");
            eprintln!(
                "rehearsal retained recognition Fore {sequence}; playback_pending={}",
                self.reading.is_some() || self.reply.is_some(),
            );
        }
        Ok(delivered)
    }

    fn advance_reply(
        &mut self,
        owner: &mut Owner,
        receipt: &MemberFragmentPreparationReceipt,
        active: &mut CommittedMemberFragments,
        mask: Option<&super::mask_boundary::MaskBoundary>,
    ) -> Result<bool, String> {
        let pending = self.reply.as_mut().expect("retained reply");
        if pending
            .reader
            .as_ref()
            .is_none_or(|reader| !reader.has_pending_row())
        {
            if Instant::now() >= pending.deadline {
                self.reply = None;
                return Ok(true);
            }
            if owner.projected_face_revision()? > pending.last_examined_revision {
                let face = owner.local_face_snapshot()?;
                let Some(show) = current_spoken_show(owner, &face, mask) else {
                    return Ok(false);
                };
                pending.last_examined_revision = face.revision;
                if let Some(reader) = pending.reader.as_mut() {
                    reader
                        .refresh(face, show)
                        .map_err(|error| format!("refresh spoken reply: {error:?}"))?;
                } else {
                    let stream = {
                        let mut fresh = reply_streams(&face)
                            .filter(|stream| !pending.prior_streams.contains(*stream));
                        let Some(stream) = fresh.next() else {
                            return Ok(false);
                        };
                        if fresh.any(|other| other != stream) {
                            return Err("spoken turn has more than one new Chat reply".into());
                        }
                        stream.to_owned()
                    };
                    pending.reader = Some(
                        SpokenChatReply::new(face, show, &stream)
                            .map_err(|error| format!("prepare spoken reply: {error:?}"))?,
                    );
                    if let Some(timing) = &mut self.reply_timing {
                        timing.readable = Some(Instant::now());
                    }
                }
            }
        }
        let Some(reader) = pending.reader.as_mut() else {
            return Ok(false);
        };
        if reader.can_prepare_next_row() {
            let revision = owner.projected_face_revision()?;
            if pending
                .lookahead_revision
                .is_none_or(|previous| revision > previous)
            {
                let face = owner.local_face_snapshot()?;
                if let Some(show) = current_spoken_show(owner, &face, mask) {
                    pending.lookahead_revision = Some(face.revision);
                    reader
                        .prepare_next_row(face, show)
                        .map_err(|error| format!("prepare next spoken reply row: {error:?}"))?;
                }
            }
        }
        let output = self
            .output
            .as_mut()
            .ok_or("spoken reply lost its selected output")?;
        let (progressed, ended) =
            output.advance(SelectedReading::Reply(reader), receipt, active)?;
        pending.last_examined_revision = pending
            .last_examined_revision
            .max(reader.source().0.revision);
        if progressed {
            let deadline = Instant::now()
                .checked_add(FOLLOWUP_WINDOW)
                .ok_or("spoken follow-up deadline overflow")?;
            if ended {
                if let Some(timing) = &mut self.reply_timing {
                    timing.terminal = Some(Instant::now());
                }
                self.reply = None;
                self.active_until = Some(deadline);
            } else {
                pending.deadline = deadline;
            }
        }
        Ok(progressed)
    }

    fn dispatch(
        &mut self,
        owner: &mut Owner,
        play: &BodyPlayIdentity,
        mask: Option<&super::mask_boundary::MaskBoundary>,
    ) -> Result<bool, String> {
        let Some((sequence, length, recognized)) = self.pending else {
            return Ok(false);
        };
        let encoded = &self.bytes[..length];
        let message = conduit_tongues::decode_committed_user_message(encoded)
            .map_err(|error| format!("committed recognition refused: {error:?}"))?;
        let now = Instant::now();
        let address = self
            .addresses
            .detect(&message.text)
            .map_err(|error| format!("committed recognition address refused: {error:?}"))?;
        if matches!(&address, AddressDetection::NotAddressed) {
            if let Some(playback_reply) = self
                .output
                .as_ref()
                .and_then(|output| output.recent_speaker_match(&message.text, now))
            {
                self.returned_text.count = self.returned_text.count.saturating_add(1);
                self.returned_text.last = Some((sequence, playback_reply));
                self.clear(length);
                return Ok(true);
            }
        }
        let deadline = now
            .checked_add(FOLLOWUP_WINDOW)
            .ok_or("spoken follow-up deadline overflow")?;
        match address {
            AddressDetection::Addressed(addressed) if addressed.utterance().trim().is_empty() => {
                self.active_until = Some(deadline);
                self.clear(length);
                return Ok(true);
            }
            AddressDetection::NotAddressed
                if self.active_until.is_none_or(|until| now >= until) =>
            {
                self.active_until = None;
                self.clear(length);
                return Ok(true);
            }
            _ => {}
        }
        let face = owner.local_face_snapshot()?;
        if face.basis.body_id.as_ref() != Some(&play.body_id)
            || face.basis.wake_id.as_ref() != Some(&play.wake_id)
        {
            return Err("committed recognition differs from the current Body Face".into());
        }
        let Some(show) = current_spoken_show(owner, &face, mask) else {
            return Ok(false);
        };
        let mut mask = SpokenFaceSession::new(face.clone(), show.clone())
            .map_err(|error| format!("selected spoken Mask refused: {error:?}"))?;
        let ordinal = sequence
            .checked_add(1)
            .ok_or("spoken turn sequence exhausted")?;
        let chat_is_available = owner.has_current_chat_action(&face);
        let turn = match mask.route_committed_turn(
            &face,
            &show,
            encoded,
            Some(&self.addresses),
            ordinal,
        ) {
            Ok(CommittedSpokenTurn::Chat(_)) | Err(SpokenFaceRefusal::UnknownAction)
                if !chat_is_available =>
            {
                // A retained microphone turn cannot wait for a Chat action
                // that this Face does not expose. Keep listening for readings.
                self.clear(length);
                return Ok(true);
            }
            Ok(turn) => turn,
            Err(error) => return Err(format!("selected spoken turn refused: {error:?}")),
        };
        match turn {
            CommittedSpokenTurn::Chat(interaction) => {
                match owner.submit_resident_chat(&face, &show, &interaction)? {
                    BodyLiveForeAdmission::Accepted { .. } => {
                        if self.output.is_some() {
                            self.reply_timing = Some(ReplyTiming {
                                sequence,
                                recognized,
                                admitted: Instant::now(),
                                readable: None,
                                terminal: None,
                            });
                            self.reply = Some(AwaitingReply {
                                prior_streams: reply_streams(&face).map(str::to_owned).collect(),
                                last_examined_revision: face.revision,
                                lookahead_revision: None,
                                reader: None,
                                deadline,
                            });
                        }
                    }
                    BodyLiveForeAdmission::Full => return Ok(false),
                }
            }
            CommittedSpokenTurn::Reading(_) => {
                if self.output.is_none() {
                    return Ok(false);
                }
                self.reading = Some(mask);
            }
        }
        self.active_until = Some(deadline);
        self.clear(length);
        Ok(true)
    }

    fn clear(&mut self, length: usize) {
        self.bytes[..length].fill(0);
        self.pending = None;
    }
}

fn current_spoken_show(
    owner: &mut Owner,
    face: &conduit_face::Face,
    mask: Option<&super::mask_boundary::MaskBoundary>,
) -> Option<conduit_face::MaskShow> {
    mask.and_then(|mask| mask.current_show(face).cloned())
        .or_else(|| {
            owner.selected_owner_show().ok().filter(|show| {
                show.planned_mask
                    .plan
                    .fragments
                    .iter()
                    .flat_map(|fragment| &fragment.placements)
                    .any(|gear| gear.kind_id.as_str() == conduit_face::SPOKEN_ARTIFACT_KIND)
            })
        })
}

fn reply_streams(face: &conduit_face::Face) -> impl Iterator<Item = &str> {
    face.properties
        .iter()
        .filter_map(|property| match &property.value {
            conduit_face::FacePropertyValue::Text(stream)
                if property.name == conduit_chat::CHAT_REPLY_STREAM =>
            {
                Some(stream.as_str())
            }
            _ => None,
        })
}

impl super::FragmentMemberCohort {
    pub(super) fn commit_with_bound_speaker(
        &mut self,
        owner: &mut Owner,
        root: &std::path::Path,
    ) -> Result<(), String> {
        if let Some(output) = self
            .spoken_turn
            .as_mut()
            .and_then(|turn| turn.output.as_mut())
        {
            let receipts = self
                .prepared
                .iter()
                .map(|member| &member.receipt)
                .chain(self.local.iter().map(|local| local.receipt()));
            output.bind_speaker(&self.play, receipts)?;
        }
        owner.commit_prepared_fragment_members(root, &mut self.prepared, &mut self.local)?;
        self.publish_committed_conversation_context(owner)?;
        if let Some(patchbay) = &self.patchbay {
            patchbay.mark_started();
            owner.runtime_patchbay = Some(patchbay.clone());
        }
        if let Some(chat) = self.chat_face.as_ref().and_then(|chat| chat.receipts()) {
            chat.mark_cohort_started();
        }
        Ok(())
    }
}
