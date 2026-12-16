//! Bounded acknowledged-Face reading through the existing selected audio Plan.
use super::{AttachedEquipment, Face, MaskShow, RunControl, SpeechFailure, StdHost};
use conduit_body::{BodyPlayIdentity, PreparedBodyFragment};
use conduit_core::{ConnectionTrack, PlannedForePort, PortDirection, PortTemporal};
use conduit_std_host::spoken_face_mask::{CommittedSpokenTurn, ReaderCommand, SpokenFaceSession};
use conduit_std_host::ExternalForeDelivery;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
#[path = "batch.rs"]
pub(super) mod batch;

#[derive(Clone, Copy)]
pub(super) enum ReadingScope {
    WholeFace,
    RemainingItems,
}
impl ReadingScope {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::WholeFace => "whole-face",
            Self::RemainingItems => "remaining-items",
        }
    }
    pub(super) fn command(self) -> ReaderCommand {
        match self {
            Self::WholeFace => ReaderCommand::ReadAll,
            Self::RemainingItems => ReaderCommand::ReadCurrentItems,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn play_selected(
    host: &mut StdHost,
    face: &Face,
    show: &MaskShow,
    equipment: Option<&AttachedEquipment>,
    control: &RunControl,
    segments_per_batch: usize,
    maximum_batches: usize,
    scope: ReadingScope,
) -> Result<Value, SpeechFailure> {
    require_selected_equipment(host, equipment)?;
    let mut reader = selected_reader(face, show)?;
    reader
        .command(face, show, scope.command(), 1)
        .map_err(|error| {
            SpeechFailure::Refused(format!(
                "selected spoken {} refused: {error:?}",
                scope.name()
            ))
        })?;
    play_reading(
        host,
        face,
        show,
        equipment,
        control,
        segments_per_batch,
        maximum_batches,
        scope.name(),
        &mut reader,
    )
}

/// One Body owner's conversational attention for the selected listening Play.
#[allow(dead_code)] // Retained by the owner when it binds its committed speech Fore.
pub(super) struct SpokenAttention {
    play: BodyPlayIdentity,
    addresses: conduit_text::AddressSet,
    followup_window: Duration,
    active_until: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum SpokenAttendance {
    Unaddressed,
    AddressOnly,
    Conversation,
}

#[allow(dead_code)]
impl SpokenAttention {
    pub(super) fn new(
        play: BodyPlayIdentity,
        addresses: conduit_text::AddressSet,
        followup_window: Duration,
    ) -> Self {
        Self {
            play,
            addresses,
            followup_window,
            active_until: None,
        }
    }

    fn attend(
        &mut self,
        play: &BodyPlayIdentity,
        text: &str,
        now: Instant,
    ) -> Result<SpokenAttendance, SpeechFailure> {
        if play != &self.play {
            return Err(SpeechFailure::Refused(
                "spoken attention belongs to another Body Play".into(),
            ));
        }
        let addressed = self.addresses.detect(text).map_err(|error| {
            SpeechFailure::Refused(format!("spoken address refused: {error:?}"))
        })?;
        let result = match addressed {
            conduit_text::AddressDetection::Addressed(address) => {
                if address.utterance().trim().is_empty() {
                    SpokenAttendance::AddressOnly
                } else {
                    SpokenAttendance::Conversation
                }
            }
            conduit_text::AddressDetection::NotAddressed => {
                if !self.active_until.is_some_and(|deadline| now < deadline) {
                    self.active_until = None;
                    return Ok(SpokenAttendance::Unaddressed);
                }
                SpokenAttendance::Conversation
            }
        };
        self.active_until =
            Some(now.checked_add(self.followup_window).ok_or_else(|| {
                SpeechFailure::Refused("spoken attention deadline overflow".into())
            })?);
        Ok(result)
    }
}

#[allow(dead_code)] // Consumed when the owner binds its committed speech Fore.
pub(super) enum CommittedTurnPlayback {
    Listening(SpokenAttendance),
    Reading(Value),
    Chat(conduit_face::FaceInteraction),
}

/// Execute one admitted, attended message through the current acknowledged Show.
/// The owner supplies the fragment that actually delivered this Fore and
/// retains any chat interaction until its ordinary ingress acknowledges it.
#[allow(dead_code, clippy::too_many_arguments)]
pub(super) fn play_committed_turn(
    host: &mut StdHost,
    face: &Face,
    show: &MaskShow,
    equipment: Option<&AttachedEquipment>,
    control: &RunControl,
    current_play: &BodyPlayIdentity,
    origin: PreparedBodyFragment<'_>,
    delivery: &ExternalForeDelivery,
    attention: &mut SpokenAttention,
    sequence: u64,
) -> Result<CommittedTurnPlayback, SpeechFailure> {
    let encoded_message = selected_committed_delivery(current_play, origin, face, delivery)?;
    let mut reader = selected_reader(face, show)?;
    let message = conduit_tongues::decode_committed_user_message(encoded_message)
        .map_err(|error| SpeechFailure::Refused(format!("committed speech refused: {error:?}")))?;
    let attendance = attention.attend(current_play, &message.text, Instant::now())?;
    if attendance != SpokenAttendance::Conversation {
        return Ok(CommittedTurnPlayback::Listening(attendance));
    }
    let turn = reader
        .route_committed_turn(
            face,
            show,
            encoded_message,
            Some(&attention.addresses),
            sequence,
        )
        .map_err(|error| {
            SpeechFailure::Refused(format!("selected spoken turn refused: {error:?}"))
        })?;
    match turn {
        CommittedSpokenTurn::Chat(action) => Ok(CommittedTurnPlayback::Chat(action)),
        CommittedSpokenTurn::Reading(_) => {
            require_selected_equipment(host, equipment)?;
            play_reading(
                host,
                face,
                show,
                equipment,
                control,
                1,
                super::MAXIMUM_BATCHES,
                "committed-reading",
                &mut reader,
            )
            .map(CommittedTurnPlayback::Reading)
        }
    }
}

fn selected_committed_delivery<'a>(
    current_play: &BodyPlayIdentity,
    origin: PreparedBodyFragment<'_>,
    face: &Face,
    delivery: &'a ExternalForeDelivery,
) -> Result<&'a [u8], SpeechFailure> {
    if !same_body_encounter(current_play, origin.play(), &face.basis) {
        return Err(SpeechFailure::Refused(
            "committed speech belongs to another Body encounter".into(),
        ));
    }
    let mut outputs = origin.fragment().fore_ports.iter().filter(|port| {
        port.direction == PortDirection::Output && port.front_port_id.as_str() == "turn"
    });
    let (Some(port), None) = (outputs.next(), outputs.next()) else {
        return Err(SpeechFailure::Refused(
            "committed speech requires one exact turn Fore".into(),
        ));
    };
    if port.gear_port_id.as_str() != "message"
        || !origin.fragment().placements.iter().any(|placement| {
            placement.placement_id == port.placement_id
                && placement.kind_id.as_str() == conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND
        })
    {
        return Err(SpeechFailure::Refused(
            "committed speech Fore has no planned recognition commit".into(),
        ));
    }
    validate_turn_delivery(port, delivery)?;
    Ok(delivery.bytes.as_slice())
}

// An aggregate Body Face names the Body and Wake. Its optional active
// Play belongs to the projected subject, so check execution custody against
// the owner's live Body Play independently.
fn same_body_encounter(
    current: &BodyPlayIdentity,
    origin: &BodyPlayIdentity,
    basis: &conduit_face::FaceBasis,
) -> bool {
    current == origin
        && basis.body_id.as_ref() == Some(&current.body_id)
        && basis.wake_id.as_ref() == Some(&current.wake_id)
}

fn validate_turn_delivery(
    port: &PlannedForePort,
    delivery: &ExternalForeDelivery,
) -> Result<(), SpeechFailure> {
    let expected = conduit_tongues::CHAT_MESSAGE_VALUE_KIND;
    if port.track != ConnectionTrack::Payload
        || port.temporal != (PortTemporal::Flow { closes: true })
        || port.value_kind.as_str() != expected
        || port.byte_capacity as usize > conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES
        || delivery.front_port_id != port.front_port_id
        || delivery.track != port.track
        || delivery.value_kind != port.value_kind
        || delivery.bytes.is_empty()
        || delivery.bytes.len() > port.byte_capacity as usize
    {
        return Err(SpeechFailure::Refused(
            "committed speech delivery differs from its planned turn Fore".into(),
        ));
    }
    Ok(())
}

fn selected_reader(face: &Face, show: &MaskShow) -> Result<SpokenFaceSession, SpeechFailure> {
    SpokenFaceSession::new(face.clone(), show.clone())
        .map_err(|error| SpeechFailure::Refused(format!("selected spoken Face refused: {error:?}")))
}

fn require_selected_equipment(
    host: &StdHost,
    equipment: Option<&AttachedEquipment>,
) -> Result<(), SpeechFailure> {
    if equipment.map_or_else(
        || !host.spoken_artifact_only_route_is_current(),
        |equipment| !equipment.matches(host),
    ) {
        return Err(SpeechFailure::Refused(
            "selected speech equipment changed before Play".into(),
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn play_reading(
    host: &mut StdHost,
    face: &Face,
    show: &MaskShow,
    equipment: Option<&AttachedEquipment>,
    control: &RunControl,
    segments_per_batch: usize,
    maximum_batches: usize,
    scope: &str,
    reader: &mut SpokenFaceSession,
) -> Result<Value, SpeechFailure> {
    let mut receipts = Vec::with_capacity(maximum_batches);
    let result = play_reading_inner(
        host,
        face,
        show,
        equipment,
        control,
        segments_per_batch,
        maximum_batches,
        scope,
        reader,
        &mut receipts,
    );
    result.map_err(|cause| {
        if receipts.is_empty() {
            cause
        } else {
            SpeechFailure::Partial {
                cause: Box::new(cause),
                completed_batches: receipts,
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn play_reading_inner(
    host: &mut StdHost,
    face: &Face,
    show: &MaskShow,
    equipment: Option<&AttachedEquipment>,
    control: &RunControl,
    segments_per_batch: usize,
    maximum_batches: usize,
    scope: &str,
    reader: &mut SpokenFaceSession,
    receipts: &mut Vec<Value>,
) -> Result<Value, SpeechFailure> {
    let offered = host.advertisement().clone();
    let mut terminal_turn = None;
    for _ in 0..maximum_batches {
        if control.stop_requested() {
            return Err(SpeechFailure::Cancelled(
                "selected speech stop requested".into(),
            ));
        }
        let Some(batch) = reader
            .next_batch_with_limits(segments_per_batch, 64)
            .map_err(|error| {
                SpeechFailure::Refused(format!("selected speech batch refused: {error:?}"))
            })?
        else {
            break;
        };
        let (receipt, delivery) = batch::play_batch(host, face, show, &batch, equipment, control)?;
        receipts.push(receipt);
        let terminal = reader.acknowledge_batch(delivery).map_err(|error| {
            SpeechFailure::Failed(format!("selected speaker receipt refused: {error:?}"))
        })?;
        if let Some(terminal) = terminal {
            terminal_turn = Some(terminal);
            break;
        }
    }
    let terminal = terminal_turn.ok_or_else(|| {
        SpeechFailure::Refused(format!(
            "selected Face reading exceeded {maximum_batches} admitted speech batches"
        ))
    })?;
    if receipts.is_empty()
        || terminal.outcome != conduit_std_host::spoken_face_mask::SpokenTurnOutcome::Completed
    {
        return Err(SpeechFailure::Failed(
            "selected speech ended without bounded complete readout".into(),
        ));
    }
    Ok(json!({"schema":"conduit.body/selected-speech-terminal@1",
        "outcome":"completed", "reader_scope":scope, "face_id":face.identity.as_str(),
        "face_revision":face.revision,
        "face_revision_decimal":face.revision.to_string(),
        "source_show_id":show.show_id.as_str(),
        "host_id":offered.host_id.as_str(), "boot_id":offered.boot_id.as_str(),
        "offer_generation":offered.offer_generation.0,
        "provider_sha256":equipment.map(|equipment| equipment.provider_sha256.as_str()),
        "output_mode":if equipment.is_some() { "speaker" } else { "wav-artifact" },
        "selected_resource_pool_id":equipment.map(|equipment| equipment.playback.pool_id().as_str().to_owned()),
        "authority_grant_id":equipment.map(|equipment| equipment.authorization.grant_id()),
        "completed_segments":terminal.completed_segments,
        "produced_pcm_bytes":terminal.produced_pcm_bytes,
        "correlation_sha256":terminal.correlation_sha256,
        "batches":std::mem::take(receipts)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_attention_requires_an_address_and_keeps_followups_in_the_same_play() {
        let play = BodyPlayIdentity {
            active_play_id: "body-play/current".into(),
            body_id: "body/pete".into(),
            wake_id: "wake/1".into(),
            plan_id: "body-plan/1".into(),
            play_sequence: 2,
        };
        let window = Duration::from_secs(10);
        let mut attention = SpokenAttention::new(
            play.clone(),
            conduit_text::AddressSet::new(&["Pete Oakesworth", "Pete"]).unwrap(),
            window,
        );
        let start = Instant::now();
        let question = "What time is it?";
        let mut attend = |text, seconds| {
            attention
                .attend(&play, text, start + Duration::from_secs(seconds))
                .map_err(SpeechFailure::detail)
                .unwrap()
        };
        assert_eq!(attend(question, 0), SpokenAttendance::Unaddressed);
        assert_eq!(attend("Pete", 1), SpokenAttendance::AddressOnly);
        assert_eq!(attend(question, 2), SpokenAttendance::Conversation);
        assert_eq!(
            attend("What are you doing?", 11),
            SpokenAttendance::Conversation
        );
        assert_eq!(attend(question, 21), SpokenAttendance::Unaddressed);
        assert_eq!(
            attend("Pete Oakesworth, what time is it?", 22),
            SpokenAttendance::Conversation
        );

        let mut next = play.clone();
        next.active_play_id = "body-play/successor".into();
        next.play_sequence += 1;
        assert!(matches!(
            attention.attend(&next, question, start + Duration::from_secs(23)),
            Err(SpeechFailure::Refused(_))
        ));
    }

    #[test]
    fn committed_delivery_matches_live_custody_and_the_aggregate_body_face() {
        let current = BodyPlayIdentity {
            active_play_id: "body-play/current".into(),
            body_id: "body/pete".into(),
            wake_id: "wake/1".into(),
            plan_id: "body-plan/1".into(),
            play_sequence: 2,
        };
        let mut basis = conduit_face::FaceBasis {
            body_id: Some(current.body_id.clone()),
            wake_id: Some(current.wake_id.clone()),
            source_document_id: None,
            checked_plot_id: None,
            expanded_plot_id: None,
            plan_id: None,
            active_play_id: None,
            sign_ids: Vec::new(),
        };
        assert!(same_body_encounter(&current, &current, &basis));
        let mut old = current.clone();
        old.active_play_id = "body-play/old".into();
        old.play_sequence = 1;
        assert!(!same_body_encounter(&current, &old, &basis));
        basis.wake_id = Some("wake/old".into());
        assert!(!same_body_encounter(&current, &current, &basis));
        basis.wake_id = Some(current.wake_id.clone());
        basis.body_id = Some("body/other".into());
        assert!(!same_body_encounter(&current, &current, &basis));
    }

    #[test]
    fn committed_delivery_checks_the_exact_fore_type_track_and_byte_bound() {
        let kind = conduit_core::kind_id(conduit_tongues::CHAT_MESSAGE_VALUE_KIND);
        let port = PlannedForePort {
            front_port_id: "turn".into(),
            direction: PortDirection::Output,
            placement_id: "commit".into(),
            gear_port_id: "message".into(),
            value_kind: kind.clone(),
            value_contract: None,
            abnormal_kind: None,
            track: ConnectionTrack::Payload,
            temporal: PortTemporal::Flow { closes: true },
            pressure_policy: Default::default(),
            item_capacity: 1,
            byte_capacity: 4,
            selected_line: None,
        };
        let delivery = |port: &str, kind, bytes: Vec<u8>| {
            ExternalForeDelivery::new(port.into(), ConnectionTrack::Payload, kind, 0, bytes)
        };
        assert!(validate_turn_delivery(&port, &delivery("turn", kind.clone(), vec![1; 4])).is_ok());
        for invalid in [
            ExternalForeDelivery::new(
                "turn".into(),
                ConnectionTrack::AbnormalTerminal,
                kind.clone(),
                0,
                vec![1],
            ),
            delivery("other", kind.clone(), vec![1; 4]),
            delivery("turn", conduit_core::kind_id("value/text"), vec![1; 4]),
            delivery("turn", kind.clone(), vec![1; 5]),
            delivery("turn", kind, Vec::new()),
        ] {
            assert!(matches!(
                validate_turn_delivery(&port, &invalid),
                Err(SpeechFailure::Refused(_))
            ));
        }
        let mut value = port;
        value.temporal = PortTemporal::Value;
        assert!(validate_turn_delivery(
            &value,
            &delivery("turn", value.value_kind.clone(), vec![1])
        )
        .is_err());
    }
}
