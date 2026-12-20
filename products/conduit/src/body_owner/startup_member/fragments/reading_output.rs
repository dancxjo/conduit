//! Advance a Mask reading through a selected ordinary speaker fragment.
use conduit_body::BodyPlan;
use conduit_core::{ActivePlayIdentity, ConnectionTrack, PortDirection, PortId, PortTemporal};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_std_host::{
    spoken_face_mask::{
        ObservedReadingPacket, SpokenChatReply, SpokenDelivery, SpokenFaceSession, SpokenSegment,
        SpokenTurnOutcome, SpokenTurnReceipt,
    },
    CommittedMemberFragments, MemberFragmentPreparationReceipt, StdHost,
};

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const RECENT_SPEAKER_PACKETS: usize = 4;
const RETURNED_TEXT_WINDOW: Duration = Duration::from_secs(5);

/// The ordinary output accepts the same packet and speaker receipt for an
/// ambient reading or a sequence of committed Chat Face rows.
pub(super) enum SelectedReading<'a> {
    Face(&'a mut SpokenFaceSession),
    Reply(&'a mut SpokenChatReply),
}

impl SelectedReading<'_> {
    fn next(&mut self) -> Result<Option<SpokenSegment>, String> {
        match self {
            Self::Face(reader) => reader.next_segment().map_err(|error| format!("{error:?}")),
            Self::Reply(reader) => reader
                .next_segment_up_to(conduit_tongues::MAXIMUM_SPEAKABLE_SEGMENT_BYTES)
                .map_err(|error| format!("{error:?}")),
        }
    }

    fn next_prepared(&mut self) -> Result<Option<SpokenSegment>, String> {
        match self {
            Self::Face(_) => Ok(None),
            Self::Reply(reader) => reader
                .next_prepared_segment_up_to(conduit_tongues::MAXIMUM_SPEAKABLE_SEGMENT_BYTES)
                .map_err(|error| format!("{error:?}")),
        }
    }

    fn acknowledge(
        &mut self,
        delivery: SpokenDelivery,
    ) -> Result<Option<SpokenTurnReceipt>, String> {
        match self {
            Self::Face(reader) => reader
                .acknowledge(delivery)
                .map_err(|error| format!("{error:?}")),
            Self::Reply(reader) => reader
                .acknowledge(delivery)
                .map_err(|error| format!("{error:?}")),
        }
    }

    fn finished(&self, receipt: Option<&SpokenTurnReceipt>) -> Result<bool, String> {
        match self {
            Self::Face(_) => Ok(true),
            Self::Reply(reader) => {
                if receipt.is_some_and(|receipt| receipt.outcome != SpokenTurnOutcome::Completed) {
                    return Ok(true);
                }
                reader.is_complete().map_err(|error| format!("{error:?}"))
            }
        }
    }
}

#[path = "reading_output/packet.rs"]
mod packet;
use packet::InFlightReading;

#[path = "reading_output/drain_evidence.rs"]
mod drain_evidence;
use drain_evidence::{same_spoken_words, DrainedPacket};

#[path = "reading_output/endpoint.rs"]
mod endpoint;
#[path = "reading_output/routed.rs"]
mod routed;
use endpoint::ReadingEndpoint;

enum SpeakerSelection {
    Local {
        speaker: conduit_core::PlacementId,
        voice: conduit_core::PlacementId,
    },
    Routed {
        endpoint: Box<ReadingEndpoint>,
        play: Option<ActivePlayIdentity>,
    },
}

pub(super) struct ReadingOutput {
    endpoint: ReadingEndpoint,
    input: PortId,
    output: PortId,
    provider_sha256: String,
    speaker: SpeakerSelection,
    next_input: u64,
    next_reply: u64,
    pending: Option<InFlightReading>,
    lookahead: Option<InFlightReading>,
    last_reading: Option<SpokenTurnReceipt>,
    recent_speaker_text: VecDeque<DrainedPacket>,
}

impl ReadingOutput {
    pub(super) fn prepare(plan: &BodyPlan, host: &StdHost) -> Result<Option<Self>, String> {
        let current = host.advertisement();
        let mut selected = routed::prepare(plan, current)?;
        let resident = plan
            .plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .map(|fragment| (fragment, false));
        let masks = plan
            .mask_topologies
            .iter()
            .flat_map(|topology| &topology.chains)
            .flat_map(|chain| &chain.plan.fragments)
            .map(|fragment| (fragment, true));
        for (fragment, in_mask) in resident.chain(masks) {
            if fragment.host_id != current.host_id
                || fragment.boot_id != current.boot_id
                || fragment.offer_generation != current.offer_generation
            {
                continue;
            }
            let speaker = fragment.placements.iter().find(|placement| {
                placement.implementation_id.as_str()
                    == conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
            });
            let Some(speaker) = speaker else {
                continue;
            };
            let voice = fragment.placements.iter().find(|placement| {
                placement.implementation_id.as_str()
                    == conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
            });
            let Some(voice) = voice else {
                continue;
            };
            let converter = fragment.placements.iter().find(|placement| {
                placement.kind_id.as_str() == conduit_semantic_catalog::AUDIO_CONVERT_PCM_REPLY_KIND
            });
            let Some(converter) = converter else {
                continue;
            };
            let connects =
                |from: &conduit_core::PlannedGear, port: &str, to: &conduit_core::PlannedGear| {
                    fragment.connections.iter().any(|cord| {
                        cord.source_placement_id == from.placement_id
                            && cord.source_port_id.as_str() == port
                            && cord.sink_placement_id == to.placement_id
                            && cord.sink_port_id.as_str() == "audio"
                            && cord.track == ConnectionTrack::Payload
                            && cord.value_kind.as_str()
                                == conduit_std_host::spoken_face_mask::PCM_REPLY_EVENT_VALUE_KIND
                            && cord.selected_line.is_none()
                    })
                };
            if (!in_mask && (fragment.placements.len() != 3 || fragment.connections.len() != 2))
                || !connects(voice, "audio", converter)
                || !connects(converter, "converted", speaker)
            {
                continue;
            }
            let compatible = |port: &conduit_core::PlannedForePort| {
                port.track == ConnectionTrack::Payload
                    && port.temporal == (PortTemporal::Flow { closes: true })
                    && port.selected_line.is_none()
            };
            let inputs = fragment.fore_ports.iter().filter(|port| {
                compatible(port)
                    && port.direction == PortDirection::Input
                    && port.placement_id == voice.placement_id
                    && port.gear_port_id.as_str() == "text"
                    && port.value_kind.as_str()
                        == conduit_tongues::COMMITTED_REPLY_SPEECH_VALUE_KIND
                    && port.byte_capacity as usize
                        >= conduit_tongues::MAXIMUM_COMMITTED_REPLY_SPEECH_BYTES
            });
            let outputs = fragment.fore_ports.iter().filter(|port| {
                compatible(port)
                    && port.direction == PortDirection::Output
                    && port.placement_id == speaker.placement_id
                    && port.gear_port_id.as_str() == "completion"
                    && port.value_kind.as_str()
                        == conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_VALUE_KIND
                    && port.byte_capacity as usize
                        >= conduit_std_host::spoken_face_mask::REPLY_PLAYBACK_COMPLETION_BYTES
            });
            let (Some(input), Some(output)) = (inputs.clone().next(), outputs.clone().next())
            else {
                continue;
            };
            if selected.is_some() || inputs.count() != 1 || outputs.count() != 1 {
                return Err("spoken readings require one exact selected speaker Flow".into());
            }
            selected = Some(Self {
                endpoint: ReadingEndpoint::from_fragment(fragment),
                input: input.front_port_id.clone(),
                output: output.front_port_id.clone(),
                provider_sha256: host.selected_spoken_reply_digest(voice)?,
                speaker: SpeakerSelection::Local {
                    speaker: speaker.placement_id.clone(),
                    voice: voice.placement_id.clone(),
                },
                next_input: 0,
                next_reply: 0,
                pending: None,
                lookahead: None,
                last_reading: None,
                recent_speaker_text: VecDeque::with_capacity(RECENT_SPEAKER_PACKETS),
            });
        }
        Ok(selected)
    }

    pub(super) fn bind_speaker<'a>(
        &mut self,
        global: &conduit_body::BodyPlayIdentity,
        receipts: impl Iterator<Item = &'a MemberFragmentPreparationReceipt>,
    ) -> Result<(), String> {
        let SpeakerSelection::Routed { endpoint, play } = &mut self.speaker else {
            return Ok(());
        };
        let mut matching = receipts.filter_map(|receipt| {
            (receipt.global_play == *global && endpoint.is_member(receipt))
                .then(|| endpoint.prepared(receipt).map(|(_, play)| play.clone()))
        });
        let selected = matching
            .next()
            .ok_or("selected speaker has no cohort preparation")??;
        if matching.next().is_some() || play.as_ref().is_some_and(|previous| previous != &selected)
        {
            return Err("selected speaker preparation is ambiguous or changed".into());
        }
        *play = Some(selected);
        Ok(())
    }

    pub(super) fn is_available(
        &self,
        receipt: &MemberFragmentPreparationReceipt,
        active: &CommittedMemberFragments,
    ) -> bool {
        self.endpoint
            .prepared(receipt)
            .ok()
            .and_then(|(index, play)| {
                active
                    .iter()
                    .nth(index)
                    .filter(|member| member.identity() == play)
            })
            .is_some_and(|member| {
                let runtime = member.runtime();
                let selected = match &self.speaker {
                    SpeakerSelection::Local { speaker, voice } => {
                        runtime.member_observed_speaker_is_available(speaker)
                            && runtime.member_ryan_voice_is_ready(voice)
                    }
                    SpeakerSelection::Routed { play, .. } => play.is_some(),
                };
                selected
                    && matches!(
                        runtime.local_fore_terminal(&self.output, ConnectionTrack::Payload),
                        Ok(None)
                    )
            })
    }

    /// Suppress an exact, recent unaddressed repetition of confirmed playback.
    /// This text check conveys no acoustic attribution for other recognition.
    pub(super) fn recent_speaker_match(&self, recognized: &str, now: Instant) -> Option<u64> {
        self.recent_speaker_text
            .iter()
            .rev()
            .find(|packet| {
                now.saturating_duration_since(packet.at) <= RETURNED_TEXT_WINDOW
                    && same_spoken_words(&packet.text, recognized)
            })
            .map(|packet| packet.reply_ordinal)
    }

    /// The cohort calls this only after the selected playback has been stopped.
    pub(super) fn acknowledge_stopped(
        &mut self,
        mut reader: SelectedReading<'_>,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            let terminal = reader
                .acknowledge(SpokenDelivery::Cancelled)?
                .ok_or("stopped spoken packet did not produce a cancellation receipt")?;
            self.last_reading = Some(terminal);
            self.pending = None;
            self.lookahead = None;
        }
        Ok(())
    }

    pub(super) fn receipt(&self) -> Option<serde_json::Value> {
        let reading = self.last_reading.as_ref()?;
        Some(serde_json::json!({
            "face": reading.face_id,
            "face_revision": reading.face_revision,
            "source_show": reading.show_id,
            "completed_segments": reading.completed_segments,
            "produced_pcm_bytes": reading.produced_pcm_bytes,
            "provider_sha256": reading.provider_sha256,
            "correlation_sha256": reading.correlation_sha256,
            "outcome": format!("{:?}", reading.outcome),
            "recent_drains": self.recent_speaker_text.iter().map(DrainedPacket::evidence).collect::<Vec<_>>(),
        }))
    }

    /// Returns whether a kernel boundary progressed and whether this reading
    /// reached its terminal receipt. A full Cord keeps the original packet.
    pub(super) fn advance(
        &mut self,
        mut reader: SelectedReading<'_>,
        receipt: &MemberFragmentPreparationReceipt,
        active: &mut CommittedMemberFragments,
    ) -> Result<(bool, bool), String> {
        let (index, boundary_play) = self.endpoint.prepared(receipt)?;
        let member = active
            .get_mut(index)
            .filter(|member| member.identity() == boundary_play)
            .ok_or("spoken output differs from its original protected Play")?;
        let play = match &self.speaker {
            SpeakerSelection::Local { .. } => boundary_play,
            SpeakerSelection::Routed { play, .. } => play
                .as_ref()
                .ok_or("selected speaker Play was not prepared")?,
        };
        if self.pending.is_none() {
            let Some(segment) = reader.next()? else {
                let finished = reader.finished(None)?;
                return Ok((finished, finished));
            };
            self.pending = Some(InFlightReading::prepare(
                segment,
                self.next_reply,
                play,
                &self.provider_sha256,
            )?);
        }
        if let Some(terminal) = member
            .runtime()
            .local_fore_terminal(&self.output, ConnectionTrack::Payload)?
        {
            let receipt = reader.acknowledge(SpokenDelivery::Failed(format!(
                "selected speaker Flow ended before its receipt: {terminal:?}"
            )))?;
            self.last_reading =
                Some(receipt.ok_or("speaker failure did not terminate its reading")?);
            self.pending = None;
            self.lookahead = None;
            return Ok((true, true));
        }
        let pending = self.pending.as_mut().expect("staged reading packet");
        let sending = if pending.fully_submitted() {
            if self.lookahead.is_none() {
                if let Some(segment) = reader.next_prepared()? {
                    let ordinal = self
                        .next_reply
                        .checked_add(1)
                        .ok_or("spoken reply identity exhausted")?;
                    eprintln!("rehearsal speech lookahead staged ordinal={ordinal}");
                    self.lookahead = Some(InFlightReading::prepare(
                        segment,
                        ordinal,
                        play,
                        &self.provider_sha256,
                    )?);
                }
            }
            self.lookahead.as_mut()
        } else {
            Some(&mut *pending)
        };
        if let Some(sending) = sending {
            let previous_submitted = sending.submitted;
            while let Some(input) = sending.inputs.get(sending.submitted) {
                let expected = self.next_input;
                let next = expected
                    .checked_add(1)
                    .ok_or("spoken input identity exhausted")?;
                match member
                    .runtime_mut()
                    .admit_local_fore_input(&self.input, expected, input)?
                {
                    RemoteIngressOutcome::Accepted { sequence } if sequence == expected => {
                        self.next_input = next;
                        sending.submitted += 1;
                    }
                    RemoteIngressOutcome::Full { sequence } if sequence == expected => {
                        break;
                    }
                    _ => {
                        return Err(
                            "spoken output admission differs from the retained packet".into()
                        )
                    }
                }
            }
            if sending.submitted != previous_submitted {
                return Ok((true, false));
            }
        }
        let mut terminal = None;
        let delivered = member.runtime_mut().deliver_local_fore(
            &self.output,
            ConnectionTrack::Payload,
            |_, sequence, bytes| {
                terminal = Some(if sequence == self.next_reply {
                    pending
                        .packet
                        .observed_delivery(play, bytes)
                        .map_err(|error| format!("selected speaker reading receipt: {error:?}"))
                } else {
                    Err("selected speaker receipt arrived out of order".into())
                });
                terminal.as_ref().is_some_and(Result::is_ok)
            },
        )?;
        if let Some(terminal) = terminal {
            let delivery = terminal?;
            if !delivered {
                return Ok((false, false));
            }
            let audio = match &delivery {
                SpokenDelivery::Completed(audio) => Some(audio.clone()),
                _ => None,
            };
            let completed = reader
                .acknowledge(delivery)
                .map_err(|error| format!("acknowledge selected speech output: {error:?}"))?;
            let ended = completed.is_some() && reader.finished(completed.as_ref())?;
            if let Some(completed) = completed {
                self.last_reading = Some(completed);
            }
            let played = audio.is_some();
            if let Some(audio) = audio {
                if self.recent_speaker_text.len() == RECENT_SPEAKER_PACKETS {
                    self.recent_speaker_text.pop_front();
                }
                self.recent_speaker_text.push_back(DrainedPacket {
                    at: Instant::now(),
                    reply_ordinal: self.next_reply,
                    text: std::mem::take(&mut pending.text),
                    audio,
                });
            }
            eprintln!(
                "rehearsal speech drain ordinal={} played={played} next_submitted={}",
                self.next_reply,
                self.lookahead.as_ref().map_or(0, |packet| packet.submitted)
            );
            self.pending = self.lookahead.take().filter(|_| played && !ended);
            self.next_reply = self
                .next_reply
                .checked_add(1)
                .ok_or("spoken reply identity exhausted")?;
            return Ok((delivered, ended));
        }
        Ok((delivered, false))
    }
}

#[cfg(test)]
#[path = "reading_output/endpoint_tests.rs"]
mod endpoint_tests;
