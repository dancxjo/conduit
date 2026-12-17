//! Bounded acknowledged-Face reading through the existing selected audio Plan.
use super::{AttachedEquipment, Face, MaskShow, RunControl, SpeechFailure, StdHost};
use conduit_body::{BodyPlayIdentity, PreparedBodyFragment};
use conduit_core::{ConnectionTrack, PlannedForePort, PortDirection, PortTemporal};
use conduit_std_host::spoken_face_mask::{
    CommittedSpokenTurn, ReaderCommand, SpokenBatch, SpokenBatchDelivery, SpokenFaceSession,
    SpokenTurnReceipt,
};
use conduit_std_host::ExternalForeDelivery;
use serde_json::{json, Value};
use std::time::Instant;
#[path = "attention.rs"]
mod attention;
pub(crate) use attention::{SpokenAttendance, SpokenAttention};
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

// Carry one prepared reading inline without allocating another container.
#[allow(dead_code, clippy::large_enum_variant)]
pub(crate) enum PreparedSpokenTurn {
    Listening(SpokenAttendance),
    Reading(PreparedSpokenReading),
    Chat(conduit_face::FaceInteraction),
    ChatUnavailable,
}

#[allow(dead_code)]
pub(crate) struct PreparedSpokenReading {
    play: BodyPlayIdentity,
    reader: SpokenFaceSession,
}

impl PreparedSpokenReading {
    /// An independently selected output Host plays the admitted reading only
    /// while the owner's Body Play, Face, and Show are still current.
    #[allow(dead_code)]
    pub(super) fn play(
        mut self,
        host: &mut StdHost,
        equipment: Option<&AttachedEquipment>,
        control: &RunControl,
        current_play: &BodyPlayIdentity,
        face: &Face,
        show: &MaskShow,
    ) -> Result<Value, SpeechFailure> {
        self.require_current(current_play, face, show)?;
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
            &mut self.reader,
        )
    }

    fn require_current(
        &self,
        current_play: &BodyPlayIdentity,
        face: &Face,
        show: &MaskShow,
    ) -> Result<(), SpeechFailure> {
        if &self.play != current_play || self.reader.face() != face || self.reader.show() != show {
            return Err(SpeechFailure::Refused(
                "prepared reading no longer belongs to the current Body encounter".into(),
            ));
        }
        Ok(())
    }

    /// Offer the exact ordered Mask wording. The existing reader keeps this
    /// batch pending until a correlated artifact, playback, or terminal arrives.
    #[allow(dead_code)] // Used by the cohort's selected output adapter.
    pub(crate) fn offer_batch(
        &mut self,
        current_play: &BodyPlayIdentity,
        face: &Face,
        show: &MaskShow,
    ) -> Result<Option<SpokenBatch>, SpeechFailure> {
        self.require_current(current_play, face, show)?;
        self.reader
            .next_batch_with_limits(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS, 64)
            .map_err(|error| {
                SpeechFailure::Refused(format!("selected speech batch refused: {error:?}"))
            })
    }

    #[allow(dead_code)] // Used by the cohort's selected output adapter.
    pub(crate) fn acknowledge_batch(
        &mut self,
        delivery: SpokenBatchDelivery,
    ) -> Result<Option<SpokenTurnReceipt>, SpeechFailure> {
        self.reader.acknowledge_batch(delivery).map_err(|error| {
            SpeechFailure::Failed(format!("selected speech receipt refused: {error:?}"))
        })
    }
}

/// Resolve the admitted speech on the acknowledged Show without starting
/// synthesis, playing audio, or committing a chat interaction.
#[allow(dead_code)]
pub(super) fn prepare_committed_turn(
    face: &Face,
    show: &MaskShow,
    current_play: &BodyPlayIdentity,
    origin: PreparedBodyFragment<'_>,
    delivery: &ExternalForeDelivery,
    attention: &mut SpokenAttention,
    sequence: u64,
) -> Result<PreparedSpokenTurn, SpeechFailure> {
    let encoded_message = selected_committed_delivery(current_play, origin, face, delivery)?;
    prepare_committed_turn_bytes(
        face,
        show,
        current_play,
        origin,
        encoded_message,
        attention,
        sequence,
    )
}

pub(crate) fn prepare_committed_turn_bytes(
    face: &Face,
    show: &MaskShow,
    current_play: &BodyPlayIdentity,
    origin: PreparedBodyFragment<'_>,
    encoded_message: &[u8],
    attention: &mut SpokenAttention,
    sequence: u64,
) -> Result<PreparedSpokenTurn, SpeechFailure> {
    let port = selected_commit_fore(origin.fragment())?;
    if !same_body_encounter(current_play, origin.play(), &face.basis)
        || encoded_message.is_empty()
        || encoded_message.len() > port.byte_capacity as usize
    {
        return Err(SpeechFailure::Refused(
            "committed speech differs from its current encounter".into(),
        ));
    }
    let mut reader = selected_reader(face, show)?;
    let message = conduit_tongues::decode_committed_user_message(encoded_message)
        .map_err(|error| SpeechFailure::Refused(format!("committed speech refused: {error:?}")))?;
    attention.resolve(
        current_play,
        &message.text,
        Instant::now(),
        |attendance, addresses| {
            if attendance != SpokenAttendance::Conversation {
                return Ok(PreparedSpokenTurn::Listening(attendance));
            }
            let turn = reader
                .route_committed_turn(face, show, encoded_message, Some(addresses), sequence)
                .map_err(|error| {
                    SpeechFailure::Refused(format!("selected spoken turn refused: {error:?}"))
                })?;
            match turn {
                CommittedSpokenTurn::Chat(action) => Ok(PreparedSpokenTurn::Chat(action)),
                CommittedSpokenTurn::ChatUnavailable => Ok(PreparedSpokenTurn::ChatUnavailable),
                CommittedSpokenTurn::Reading(_) => {
                    Ok(PreparedSpokenTurn::Reading(PreparedSpokenReading {
                        play: current_play.clone(),
                        reader,
                    }))
                }
            }
        },
    )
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
    let port = selected_commit_fore(origin.fragment())?;
    validate_turn_delivery(port, delivery)?;
    Ok(delivery.bytes.as_slice())
}

pub(crate) fn selected_commit_fore(
    fragment: &conduit_core::PlanFragment,
) -> Result<&PlannedForePort, SpeechFailure> {
    let mut outputs = fragment.fore_ports.iter().filter(|port| {
        port.direction == PortDirection::Output && port.front_port_id.as_str() == "turn"
    });
    let (Some(port), None) = (outputs.next(), outputs.next()) else {
        return Err(SpeechFailure::Refused(
            "committed speech requires one exact turn Fore".into(),
        ));
    };
    if !is_committed_turn_port(port)
        || port.gear_port_id.as_str() != "message"
        || !fragment.placements.iter().any(|placement| {
            placement.placement_id == port.placement_id
                && placement.kind_id.as_str() == conduit_tongues::COMMIT_RECOGNIZED_TURN_KIND
                && placement.kind_contract_revision.as_str()
                    == conduit_tongues::COMMIT_RECOGNIZED_TURN_REVISION
        })
    {
        return Err(SpeechFailure::Refused(
            "committed speech Fore has no planned recognition commit".into(),
        ));
    }
    Ok(port)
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

fn is_committed_turn_port(port: &PlannedForePort) -> bool {
    port.track == ConnectionTrack::Payload
        && port.temporal == (PortTemporal::Flow { closes: true })
        && port.value_kind.as_str() == conduit_tongues::CHAT_MESSAGE_VALUE_KIND
        && port.byte_capacity as usize <= conduit_tongues::MAXIMUM_COMMITTED_USER_MESSAGE_BYTES
}

pub(super) fn validate_turn_delivery(
    port: &PlannedForePort,
    delivery: &ExternalForeDelivery,
) -> Result<(), SpeechFailure> {
    if !is_committed_turn_port(port)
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
#[path = "prepared_tests.rs"]
mod prepared_tests;

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in super::super) fn fixture_play(source: &str, wake_sequence: u64) -> BodyPlayIdentity {
        let body = conduit_body::Body::born(
            conduit_core::SourceDocumentId::from(source),
            conduit_core::CheckedPlotId::from("checked/conversation"),
            1,
            conduit_core::SignId::from("sign/born"),
        )
        .unwrap();
        let (_, wake) = body
            .wake(wake_sequence, conduit_core::SignId::from("sign/woke"))
            .unwrap();
        BodyPlayIdentity {
            active_play_id: "body-play/current".into(),
            body_id: body.body_id,
            wake_id: wake.wake_id,
            plan_id: "body-plan/1".into(),
            play_sequence: 2,
        }
    }

    #[test]
    fn committed_delivery_matches_live_custody_and_the_aggregate_body_face() {
        let current = fixture_play("source/pete", 2);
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
        basis.wake_id = Some(fixture_play("source/pete", 1).wake_id);
        assert!(!same_body_encounter(&current, &current, &basis));
        basis.wake_id = Some(current.wake_id.clone());
        basis.body_id = Some(fixture_play("source/other", 2).body_id);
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
