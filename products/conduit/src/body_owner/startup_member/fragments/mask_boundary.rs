//! Deliver a current Body Face to the exact ordinary Mask fragment.
use conduit_body::BodyPlan;
use conduit_core::{
    ConnectionTrack, FragmentId, HostAdvertisement, PortDirection, PortId, PortTemporal,
};
use conduit_face::{
    DirectArtifactAcknowledgedSpokenShow, Face, FaceRole, MaskShow, PlannedMaskPlot,
};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_std_host::{
    direct_spoken_mask_runtime::DirectSpokenMaskPreparation, CommittedMemberFragments,
    MemberFragmentPreparationReceipt,
};

struct PendingFace {
    face: Face,
    submitted: bool,
}

pub(super) struct MaskBoundary {
    planned: PlannedMaskPlot,
    fragment: FragmentId,
    input: PortId,
    output: PortId,
    bytes: Vec<u8>,
    extent: usize,
    pending: Option<PendingFace>,
    shown: Option<DirectArtifactAcknowledgedSpokenShow>,
}

impl MaskBoundary {
    pub(super) fn prepare(
        plan: &BodyPlan,
        host: &HostAdvertisement,
        mut masks: Vec<PlannedMaskPlot>,
    ) -> Result<Option<Self>, String> {
        let mut chains = plan
            .mask_topologies
            .iter()
            .flat_map(|topology| &topology.chains);
        let (Some(chain), None) = (chains.next(), chains.next()) else {
            if plan.mask_topologies.is_empty() && masks.is_empty() {
                return Ok(None);
            }
            return Err("cohort playback requires one exact selected Mask chain".into());
        };
        if masks.len() != 1 {
            return Err("cohort execution requires its retained checked Mask contract".into());
        }
        let planned = masks.pop().expect("one admitted Mask");
        if planned.plan != chain.plan {
            return Err("cohort Mask differs from the sealed Body Plan".into());
        }
        PlannedMaskPlot::admit(&planned.mask, &planned.plan)
            .map_err(|_| "cohort playback currently requires an admitted single-Face Mask")?;
        let mut fragments = planned.plan.fragments.iter().filter(|fragment| {
            fragment.host_id == host.host_id
                && fragment.boot_id == host.boot_id
                && fragment.offer_generation == host.offer_generation
        });
        let (Some(fragment), None) = (fragments.next(), fragments.next()) else {
            return Err("cohort Mask requires exact local Face and Show custody".into());
        };
        let port = |direction, name: &PortId, kind: &str| {
            let mut ports = fragment.fore_ports.iter().filter(|port| {
                port.front_port_id == *name
                    && port.direction == direction
                    && port.track == ConnectionTrack::Payload
                    && port.temporal == PortTemporal::Value
                    && port.value_kind.as_str() == kind
                    && port.selected_line.is_none()
            });
            let (Some(port), None) = (ports.next(), ports.next()) else {
                return Err("cohort Mask has no exact local Face or Show Fore");
            };
            Ok(port)
        };
        let input = port(
            PortDirection::Input,
            &planned.mask.face_input.front_port_id,
            conduit_face::FACE_VALUE_KIND,
        )?;
        let output = port(
            PortDirection::Output,
            &planned.mask.show_output.front_port_id,
            conduit_face::SHOW_VALUE_KIND,
        )?;
        let mut placements = fragment.placements.iter();
        if !placements.any(|gear| gear.kind_id.as_str() == conduit_face::DIRECT_FACE_WORDING_KIND)
            || !fragment
                .placements
                .iter()
                .any(|gear| gear.kind_id.as_str() == conduit_face::SPOKEN_ARTIFACT_KIND)
        {
            return Err("cohort Mask requires ordinary direct wording and artifact custody".into());
        }
        let fragment = fragment.fragment_id.clone();
        let bytes = vec![0; input.byte_capacity as usize];
        let input = input.front_port_id.clone();
        let output = output.front_port_id.clone();
        Ok(Some(Self {
            planned,
            fragment,
            input,
            output,
            bytes,
            extent: 0,
            pending: None,
            shown: None,
        }))
    }

    pub(super) fn advance(
        &mut self,
        receipt: &MemberFragmentPreparationReceipt,
        active: &mut CommittedMemberFragments,
        face: Option<Face>,
    ) -> Result<bool, String> {
        if self.shown.is_some() {
            return Ok(false);
        }
        let index = receipt
            .fragments
            .iter()
            .position(|part| {
                part.fragment_id == self.fragment && part.play.plan_id == self.planned.plan.plan_id
            })
            .ok_or("cohort Mask fragment has no exact preparation receipt")?;
        let play = &receipt.fragments[index].play;
        let fragment = active
            .get_mut(index)
            .filter(|fragment| fragment.identity() == play)
            .ok_or("cohort Mask fragment Play differs from its receipt")?;
        if self.pending.is_none() {
            let Some(face) = face else {
                return Ok(false);
            };
            let subject = face
                .subjects
                .iter()
                .find(|subject| subject.role == FaceRole::Body)
                .ok_or("cohort Mask Face has no current Body subject")?
                .identity
                .clone();
            let identity = play.active_play_id.as_str();
            let preparation = DirectSpokenMaskPreparation::new(
                face.clone(),
                self.planned.clone(),
                subject,
                "artifact/cohort-direct-spoken".into(),
                format!("sign/{identity}/prepared").into(),
                format!("sign/{identity}/available").into(),
            )?;
            let encoded = preparation.encoded_face();
            self.bytes
                .get_mut(..encoded.len())
                .ok_or("current Face exceeds the selected Mask Fore")?
                .copy_from_slice(encoded);
            self.extent = encoded.len();
            fragment.bind_direct_spoken_mask(preparation)?;
            self.pending = Some(PendingFace {
                face,
                submitted: false,
            });
        }
        let pending = self.pending.as_mut().expect("bound cohort Mask Face");
        if !pending.submitted {
            let result = fragment.runtime_mut().admit_local_fore_input(
                &self.input,
                0,
                &self.bytes[..self.extent],
            )?;
            match result {
                RemoteIngressOutcome::Accepted { sequence: 0 } => {
                    pending.submitted = true;
                    return Ok(true);
                }
                RemoteIngressOutcome::Full { sequence: 0 } => return Ok(false),
                _ => return Err("cohort Mask Face admission disagrees with its occurrence".into()),
            }
        }
        let mut decoded = None;
        let delivered = fragment.runtime_mut().deliver_local_fore(
            &self.output,
            ConnectionTrack::Payload,
            |_, sequence, bytes| {
                decoded = Some((|| {
                    if sequence != 0 {
                        return Err("cohort Mask Show has an unexpected occurrence".into());
                    }
                    let shown: DirectArtifactAcknowledgedSpokenShow = serde_json::from_slice(bytes)
                        .map_err(|error| format!("decode selected Mask Show: {error}"))?;
                    shown.validate(&pending.face).map_err(|error| {
                        format!("validate selected Mask artifact Show: {error:?}")
                    })?;
                    if shown.show.planned_mask != self.planned
                        || shown.show.show.active_play_id != play.active_play_id
                        || shown.show.show.plan_id != play.plan_id
                        || shown.show.show.host_id != play.host_id
                        || shown.show.show.boot_id != play.boot_id
                    {
                        return Err(
                            "cohort Mask Show differs from its original fragment Play".into()
                        );
                    }
                    Ok(shown)
                })());
                decoded.as_ref().is_some_and(Result::is_ok)
            },
        )?;
        if let Some(decoded) = decoded {
            self.shown = Some(decoded?);
        }
        Ok(delivered)
    }

    pub(super) fn current_show(&self, face: &Face) -> Option<&MaskShow> {
        self.pending
            .as_ref()
            .filter(|pending| &pending.face == face)?;
        self.shown.as_ref().map(|shown| &shown.show)
    }

    pub(super) fn needs_face(&self) -> bool {
        self.pending.is_none()
    }

    pub(super) fn is_pending(&self) -> bool {
        self.pending.is_some() && self.shown.is_none()
    }

    pub(super) fn receipt(&self) -> Option<serde_json::Value> {
        let shown = self.shown.as_ref()?;
        Some(serde_json::json!({
            "face": shown.show.face_id,
            "face_revision": shown.show.face_revision,
            "show": shown.show.show_id,
            "artifact": shown.artifact,
        }))
    }
}
