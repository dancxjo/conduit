//! One selected alarm Fore and one preallocated delivery slot per Body Play.
use conduit_body::{BodyPlan, BodyPlayIdentity, ResidentPlot};
use conduit_core::{port_id, ConnectionTrack, PortDirection, PortId, PortTemporal};
use conduit_std_host::{body_execution::BodyForeOutputAdapter, ExternalForeDelivery};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};

const SOURCE: &str = include_str!("../../../../../plots/one-shot-alarm/main.conduit");

pub(in super::super) fn reviewed_source_id() -> conduit_core::SourceDocumentId {
    conduit_plot::canonical_source_document_id(SOURCE)
}

pub(super) fn select_source(
    sources: &[crate::durable_host::owner::retained_source::RetainedPlotSource],
) -> Result<Option<(ResidentPlot, String)>, String> {
    let source_id = reviewed_source_id();
    let Some(selected) = sources
        .iter()
        .find(|entry| entry.plot.expanded.source_document_id == source_id)
    else {
        return Ok(None);
    };
    if !sources.iter().any(|entry| {
        entry
            .plot
            .expanded
            .gears
            .iter()
            .any(|gear| gear.kind_id.as_str() == conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND)
    }) {
        return Err("one-shot spoken alarm requires a live Ambient Home resident".into());
    }
    let checked = selected.source.check()?;
    let plot_id = &selected.plot.expanded.checked_plot_id;
    let plot = checked
        .plots
        .iter()
        .find(|plot| &plot.checked_plot_id == plot_id)
        .ok_or("alarm Source no longer contains the exact retained checked Plot")?;
    let wording = plot
        .startup_parameters
        .iter()
        .find(|parameter| parameter.name == "wording")
        .and_then(|parameter| parameter.default.as_ref());
    let Some(conduit_plot::CanonicalStartupValue::Literal(wording)) = wording else {
        return Err("alarm checked Source has no literal wording".into());
    };
    let wording = serde_json::from_str::<String>(wording.as_str())
        .map_err(|_| "alarm wording is not a quoted text literal")?;
    Ok(Some((
        ResidentPlot::new(source_id, plot_id.clone()),
        wording,
    )))
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub(crate) struct AlarmEvent {
    pub(super) play: BodyPlayIdentity,
    pub(super) source: ResidentPlot,
    expanded_plot_id: conduit_core::ExpandedPlotId,
    pub(super) port: PortId,
    pub(super) wording: String,
}

impl AlarmEvent {
    pub(crate) fn play(&self) -> &BodyPlayIdentity {
        &self.play
    }

    /// A transient reading Face for this claimed occurrence. The reader's
    /// ordinary Body Face and focused Subject remain untouched.
    pub(crate) fn reading_face(&self) -> Result<conduit_face::Face, String> {
        use conduit_face::{Face, FaceBasis, FaceRole, FaceSubject};
        let face = Face::new(
            0,
            FaceBasis {
                body_id: Some(self.play.body_id.clone()),
                wake_id: Some(self.play.wake_id.clone()),
                source_document_id: Some(self.source.source_document_id.clone()),
                checked_plot_id: Some(self.source.checked_plot_id.clone()),
                expanded_plot_id: Some(self.expanded_plot_id.clone()),
                plan_id: Some(self.play.plan_id.clone()),
                active_play_id: Some(self.play.active_play_id.clone()),
                sign_ids: Vec::new(),
            },
            vec![FaceSubject {
                identity: format!(
                    "alarm/{}/{}",
                    self.play.active_play_id.as_str(),
                    self.port.as_str()
                ),
                role: FaceRole::Info,
                name: self.wording.clone(),
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .map_err(|error| format!("checked alarm Face: {error:?}"))?;
        face.validate()
            .map_err(|error| format!("checked alarm Face: {error:?}"))?;
        Ok(face)
    }
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
// Keep the bounded claim inline so delivery during Play adds no heap allocation.
#[allow(clippy::large_enum_variant)]
pub(crate) enum AlarmClaim {
    NotDue,
    Stale,
    Unavailable,
    AlreadyClaimed,
    Claimed(AlarmEvent),
}

/// The reader's reported terminal outcome after local receipt verification.
#[derive(Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum AlarmOutcome {
    Played {
        speaker_play: conduit_core::ActivePlayId,
    },
    Failed,
}

pub(super) struct AlarmInbox {
    expected_play: conduit_core::ActivePlayId,
    receiver: Receiver<AlarmEvent>,
    claimed: bool,
    outcome: Option<AlarmOutcome>,
}

impl AlarmInbox {
    fn settle(
        &mut self,
        play: &conduit_core::ActivePlayId,
        outcome: AlarmOutcome,
    ) -> Result<(), &'static str> {
        if play != &self.expected_play {
            return Err("alarm-stale");
        }
        if !self.claimed {
            return Err("alarm-not-claimed");
        }
        if let AlarmOutcome::Played { speaker_play } = &outcome {
            if speaker_play.as_str().is_empty() || speaker_play.as_str().len() > 128 {
                return Err("alarm-invalid-speaker-play");
            }
        }
        if let Some(previous) = &self.outcome {
            return if previous == &outcome {
                Ok(())
            } else {
                Err("alarm-outcome-mismatch")
            };
        }
        self.outcome = Some(outcome);
        Ok(())
    }

    pub(super) fn claim(&mut self, play: &conduit_core::ActivePlayId) -> AlarmClaim {
        if play != &self.expected_play {
            return AlarmClaim::Stale;
        }
        if self.claimed {
            return AlarmClaim::AlreadyClaimed;
        }
        match self.receiver.try_recv() {
            Ok(event) => {
                self.claimed = true;
                AlarmClaim::Claimed(event)
            }
            Err(TryRecvError::Empty) => AlarmClaim::NotDue,
            Err(TryRecvError::Disconnected) => AlarmClaim::Unavailable,
        }
    }
}

pub(super) struct AlarmOutput {
    port: PortId,
    pending: Option<AlarmEvent>,
    receiver: SyncSender<AlarmEvent>,
}

impl AlarmOutput {
    pub(super) fn prepare(
        plan: &BodyPlan,
        play: BodyPlayIdentity,
        source: &ResidentPlot,
        wording: String,
    ) -> Result<(Self, AlarmInbox), String> {
        if play.plan_id != plan.plan_id
            || play.body_id != plan.body_id
            || play.wake_id != plan.wake_id
        {
            return Err("alarm differs from the selected Body Play".into());
        }
        if wording.trim().is_empty() || wording.len() > 256 {
            return Err("alarm wording must be nonempty and at most 256 bytes".into());
        }
        let port = port_id("elapsed");
        let mut matches = plan
            .plots
            .iter()
            .flat_map(|part| {
                part.plan.fragments.iter().flat_map(move |fragment| {
                    fragment.fore_ports.iter().map(move |fore| (part, fore))
                })
            })
            .filter(|(_, fore)| {
                fore.front_port_id == port
                    && fore.direction == PortDirection::Output
                    && fore.track == ConnectionTrack::Payload
            });
        let (selected, elapsed) = matches.next().ok_or("selected alarm Fore is unavailable")?;
        if matches.next().is_some()
            || &selected.plot != source
            || elapsed.value_kind.as_str() != conduit_time::TICK_VALUE_KIND
            || elapsed.temporal != (PortTemporal::Flow { closes: true })
            || elapsed.selected_line.is_some()
            || elapsed.abnormal_kind.is_some()
            || elapsed.byte_capacity != conduit_time::TICK_ENCODED_LEN
            || elapsed.item_capacity != 1
        {
            return Err("alarm Fore differs from the exact selected one-shot output".into());
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        let expected_play = play.active_play_id.clone();
        let pending = Some(AlarmEvent {
            play,
            source: source.clone(),
            expanded_plot_id: selected.plan.expanded_plot_id.clone(),
            port: port.clone(),
            wording,
        });
        Ok((
            Self {
                port,
                pending,
                receiver: sender,
            },
            AlarmInbox {
                expected_play,
                receiver,
                claimed: false,
                outcome: None,
            },
        ))
    }
}

impl BodyForeOutputAdapter for AlarmOutput {
    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        if output.front_port_id != self.port {
            return Err("alarm received an unselected Fore".into());
        }
        if output.track == ConnectionTrack::NormalClose {
            return Ok(());
        }
        if output.track != ConnectionTrack::Payload
            || output.sequence != 0
            || output.value_kind.as_str() != conduit_time::TICK_VALUE_KIND
            || conduit_time::decode_tick(&output.bytes) != Ok(0)
        {
            return Err("alarm received an invalid one-shot Tick".into());
        }
        let event = self
            .pending
            .take()
            .ok_or("alarm Tick was already delivered")?;
        match self.receiver.try_send(event) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(event)) => {
                self.pending = Some(event);
                Err("alarm receiver is under pressure".into())
            }
            Err(TrySendError::Disconnected(event)) => {
                self.pending = Some(event);
                Err("alarm receiver is unavailable".into())
            }
        }
    }
}

pub(super) struct PatchbayOutput(
    pub(super) super::patchbay_receiver::PatchbayReceiver,
    pub(super) Option<AlarmOutput>,
);

impl BodyForeOutputAdapter for PatchbayOutput {
    fn accepts_patchbay_fore_output(&self) -> bool {
        self.1.is_some()
    }

    fn patchbay_interaction_host(
        &mut self,
    ) -> Option<&mut dyn conduit_std_host::body_execution::PatchbayInteractionHost> {
        self.0.patchbay_interaction_host()
    }

    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        match self.1.as_mut() {
            Some(alarm) => alarm.deliver(output),
            None => self.0.deliver(output),
        }
    }
}

impl super::RunWorker {
    pub(crate) fn settle_alarm(
        &mut self,
        play: &conduit_core::ActivePlayId,
        outcome: AlarmOutcome,
    ) -> Result<(), &'static str> {
        let super::WorkerMode::Local(worker) = &mut self.mode else {
            return Err("alarm-unavailable");
        };
        worker
            .alarms
            .as_mut()
            .ok_or("alarm-unavailable")?
            .settle(play, outcome)
    }

    pub(crate) fn claim_alarm(&mut self, play: &conduit_core::ActivePlayId) -> AlarmClaim {
        match &mut self.mode {
            super::WorkerMode::Local(worker) => worker
                .alarms
                .as_mut()
                .map_or(AlarmClaim::Unavailable, |inbox| inbox.claim(play)),
            super::WorkerMode::Member(_) => AlarmClaim::Unavailable,
        }
    }
}

impl super::Owner {
    pub(crate) fn alarm_body_id(&self) -> &conduit_body::BodyId {
        &self.session.evidence().body_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::ActivePlayId;

    #[test]
    fn stale_claim_and_duplicate_settlement_preserve_one_alarm_outcome() {
        let source = ResidentPlot::new("source/alarm".into(), "checked/alarm".into());
        let body = conduit_body::Body::born(
            source.source_document_id.clone(),
            source.checked_plot_id.clone(),
            1,
            "sign/alarm-born".into(),
        )
        .unwrap();
        let (_, wake) = body.wake(1, "sign/alarm-wake".into()).unwrap();
        let play_id = ActivePlayId::from("play/alarm");
        let (sender, receiver) = mpsc::sync_channel(1);
        let mut inbox = AlarmInbox {
            expected_play: play_id.clone(),
            receiver,
            claimed: false,
            outcome: None,
        };
        assert!(matches!(inbox.claim(&play_id), AlarmClaim::NotDue));
        assert_eq!(
            inbox.settle(&play_id, AlarmOutcome::Failed),
            Err("alarm-not-claimed")
        );
        sender
            .send(AlarmEvent {
                play: BodyPlayIdentity {
                    active_play_id: play_id.clone(),
                    plan_id: "plan/alarm".into(),
                    body_id: wake.body_id,
                    wake_id: wake.wake_id,
                    play_sequence: 1,
                },
                source,
                expanded_plot_id: "expanded/alarm".into(),
                port: port_id("elapsed"),
                wording: "Timer elapsed".into(),
            })
            .unwrap();
        let stale = ActivePlayId::from("play/prior");
        assert!(matches!(inbox.claim(&stale), AlarmClaim::Stale));
        let AlarmClaim::Claimed(event) = inbox.claim(&play_id) else {
            panic!("the current owner Play must claim the one alarm");
        };
        let face = event.reading_face().unwrap();
        assert_eq!(face.basis.active_play_id.as_ref(), Some(&play_id));
        assert_eq!(face.subjects[0].name, "Timer elapsed");
        assert!(matches!(inbox.claim(&play_id), AlarmClaim::AlreadyClaimed));
        let receipt = || AlarmOutcome::Played {
            speaker_play: ActivePlayId::from("play/speaker"),
        };
        assert_eq!(inbox.settle(&stale, receipt()), Err("alarm-stale"));
        assert_eq!(inbox.settle(&play_id, receipt()), Ok(()));
        assert_eq!(inbox.settle(&play_id, receipt()), Ok(()));
        assert_eq!(
            inbox.settle(&play_id, AlarmOutcome::Failed),
            Err("alarm-outcome-mismatch")
        );
    }
}
