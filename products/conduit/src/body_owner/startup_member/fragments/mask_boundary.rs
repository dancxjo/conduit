//! Owner delivery and return of one exact Face-to-Show Mask occurrence.
use crate::durable_host_control::startup_member::FragmentPlaybackCompletion;
use conduit_body::BodyPlan;
use conduit_core::{ActivePlayIdentity, ConnectionTrack, PortDirection, PortId};
use conduit_face::{
    ArtifactAcknowledgedSpokenShow, DirectArtifactAcknowledgedSpokenShow, Face, MaskShow,
};
use conduit_std_host::{
    spoken_face_mask::ReaderCommand, CommittedMemberFragments, MemberFragmentPreparationReceipt,
};
use std::io::Cursor;

struct Boundary {
    fragment: usize,
    port: PortId,
}

pub(super) struct MaskBoundary {
    input: Boundary,
    output: Boundary,
    output_play: ActivePlayIdentity,
    planned: conduit_face::PlannedMaskPlot,
    encoded: Vec<u8>,
    face: Option<Face>,
    bound_face: Option<Face>,
    show: Option<MaskShow>,
    artifact_play: Option<ActivePlayIdentity>,
    speaker_play: Option<ActivePlayIdentity>,
    artifact: Option<conduit_face::SpokenMaskArtifactReceipt>,
    played: Option<FragmentPlaybackCompletion>,
}

impl MaskBoundary {
    pub(super) fn prepare(
        plan: &BodyPlan,
        receipt: &MemberFragmentPreparationReceipt,
        mut admitted_masks: Vec<conduit_face::PlannedMaskPlot>,
    ) -> Result<Option<Self>, String> {
        let mut chains = plan
            .mask_topologies
            .iter()
            .flat_map(|topology| &topology.chains);
        let Some(chain) = chains.next() else {
            return if admitted_masks.is_empty() {
                Ok(None)
            } else {
                Err("admitted Mask is absent from the original Body Plan".into())
            };
        };
        if chains.next().is_some() || admitted_masks.len() != 1 {
            return Err("one Mask chain must be selected for the coordinator boundary".into());
        }
        let admitted = admitted_masks.pop().expect("checked single Mask");
        if admitted.plan != chain.plan {
            return Err("admitted Mask differs from the selected Body Plan chain".into());
        }
        let find = |direction, port: &str| {
            let mut exact = chain.plan.fragments.iter().flat_map(|fragment| {
                fragment
                    .fore_ports
                    .iter()
                    .filter(move |fore| {
                        fore.direction == direction
                            && fore.front_port_id.as_str() == port
                            && fore.track == ConnectionTrack::Payload
                            && fore.selected_line.is_none()
                    })
                    .map(move |fore| (fragment, fore))
            });
            let (Some((fragment, fore)), None) = (exact.next(), exact.next()) else {
                return Err("selected Mask has no exact local Face or Show Fore".to_owned());
            };
            let fragment_index = receipt
                .fragments
                .iter()
                .position(|item| {
                    item.fragment_id == fragment.fragment_id
                        && item.play.plan_id == fragment.plan_id
                })
                .ok_or("selected Mask boundary is not in the coordinator's prepared custody")?;
            Ok((
                Boundary {
                    fragment: fragment_index,
                    port: fore.front_port_id.clone(),
                },
                fore.byte_capacity as usize,
            ))
        };
        let (input, bytes) = find(PortDirection::Input, "face")?;
        let (output, _) = find(PortDirection::Output, "show")?;
        let output_play = receipt.fragments[output.fragment].play.clone();
        Ok(Some(Self {
            input,
            output,
            output_play,
            planned: admitted,
            encoded: vec![0; bytes],
            face: None,
            bound_face: None,
            show: None,
            artifact_play: None,
            speaker_play: None,
            artifact: None,
            played: None,
        }))
    }

    pub(super) fn bind_effect_plays<'a>(
        &mut self,
        local: &'a MemberFragmentPreparationReceipt,
        members: impl Iterator<Item = &'a MemberFragmentPreparationReceipt> + Clone,
    ) -> Result<(), String> {
        let preparations = || std::iter::once(local).chain(members.clone());
        if self.speaks_direct_properties() {
            self.artifact_play = self.effect_play(preparations(), |placement| {
                placement.kind_id.as_str() == conduit_face::SPOKEN_ARTIFACT_KIND
            })?;
        }
        self.speaker_play = self.effect_play(preparations(), |placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
        })?;
        Ok(())
    }

    fn effect_play<'a>(
        &self,
        preparations: impl Iterator<Item = &'a MemberFragmentPreparationReceipt>,
        selects: impl Fn(&conduit_core::PlannedGear) -> bool,
    ) -> Result<Option<ActivePlayIdentity>, String> {
        let mut selected = self.planned.plan.fragments.iter().flat_map(|fragment| {
            fragment
                .placements
                .iter()
                .filter(|gear| selects(gear))
                .map(move |_| fragment)
        });
        let Some(fragment) = selected.next() else {
            return Ok(None);
        };
        if selected.next().is_some() {
            return Err("selected Mask effect has more than one planned placement".into());
        }
        let mut matching = preparations
            .filter(|receipt| {
                receipt.host_id == fragment.host_id
                    && receipt.boot_id == fragment.boot_id
                    && receipt.offer_generation == fragment.offer_generation
            })
            .flat_map(|receipt| &receipt.fragments)
            .filter(|receipt| receipt.fragment_id == fragment.fragment_id);
        let (Some(receipt), None) = (matching.next(), matching.next()) else {
            return Err("selected Mask effect has no unique prepared fragment".into());
        };
        let play = &receipt.play;
        if play.plan_id != fragment.plan_id
            || play.host_id != fragment.host_id
            || play.boot_id != fragment.boot_id
            || !play.has_canonical_id()
        {
            return Err("selected Mask effect differs from its prepared fragment Play".into());
        }
        Ok(Some(play.clone()))
    }

    pub(super) fn advance(
        &mut self,
        active: &mut CommittedMemberFragments,
        current_face: &Face,
        property: Option<&ReaderCommand>,
    ) -> Result<(), String> {
        if self.face.is_none() {
            if self.bound_face.is_none() {
                self.bind_semantics(active, current_face, property)?;
                self.bound_face = Some(current_face.clone());
            }
            let bound = self.bound_face.as_ref().expect("selected Mask Face bound");
            let mut writer = Cursor::new(self.encoded.as_mut_slice());
            serde_json::to_writer(&mut writer, bound)
                .map_err(|error| format!("encode selected Mask Face: {error}"))?;
            let bytes = writer.position() as usize;
            let result = active[self.input.fragment]
                .runtime_mut()
                .admit_local_fore_input(&self.input.port, 0, &self.encoded[..bytes])?;
            if result != (conduit_kernel::scheduler::RemoteIngressOutcome::Accepted { sequence: 0 })
            {
                return Ok(());
            }
            self.face = self.bound_face.take();
        }
        if self.show.is_some() {
            return Ok(());
        }
        let face = self.face.as_ref().expect("admitted Mask Face");
        let expected = &self.output_play;
        let requires_pcm = self.has_selected_speaker();
        let mut decoded = None;
        active[self.output.fragment]
            .runtime_mut()
            .deliver_local_fore(
                &self.output.port,
                ConnectionTrack::Payload,
                |_, sequence, bytes| {
                    decoded = Some(if sequence == 0 {
                        decode_selected_show(
                            bytes,
                            face,
                            expected,
                            &self.planned,
                            self.artifact_play.as_ref(),
                        )
                        .and_then(|result| {
                            if requires_pcm && result.1.is_none() {
                                return Err(
                                    "selected speaker Show has no PCM artifact receipt".into()
                                );
                            }
                            Ok(result)
                        })
                    } else {
                        Err("selected Mask Show has an unexpected sequence".into())
                    });
                    decoded.as_ref().is_some_and(Result::is_ok)
                },
            )?;
        if let Some(decoded) = decoded {
            let (show, artifact) = decoded?;
            self.show = Some(show);
            self.artifact = artifact;
        }
        Ok(())
    }

    fn bind_semantics(
        &self,
        active: &mut CommittedMemberFragments,
        face: &Face,
        property: Option<&ReaderCommand>,
    ) -> Result<(), String> {
        let mut placements = self
            .planned
            .plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements);
        let direct = placements
            .clone()
            .any(|placement| placement.kind_id.as_str() == conduit_face::DIRECT_FACE_WORDING_KIND);
        let generated = placements.any(|placement| {
            placement.kind_id.as_str() == conduit_face::FACE_TO_GENERATIVE_REQUEST_KIND
        });
        if !direct && !generated {
            return Ok(());
        }
        if (direct && generated) || self.input.fragment != self.output.fragment {
            return Err(
                "selected spoken Mask semantics require one exact coordinator fragment".into(),
            );
        }
        let fragment = active
            .get_mut(self.input.fragment)
            .ok_or("selected Mask input fragment is no longer active")?;
        let subject = face
            .subjects
            .iter()
            .find(|subject| subject.role == conduit_face::FaceRole::Body)
            .ok_or("spoken Mask Face has no Body subject")?
            .identity
            .clone();
        let play = self.output_play.active_play_id.as_str();
        let prepared_sign = format!("sign/{play}/prepared").into();
        let available_sign = format!("sign/{play}/available").into();
        let target = "artifact/cohort-spoken-opening".into();
        if direct {
            let prepared =
                conduit_std_host::direct_spoken_mask_runtime::DirectSpokenMaskPreparation::new(
                    face.clone(),
                    self.planned.clone(),
                    subject,
                    target,
                    prepared_sign,
                    available_sign,
                )?;
            let prepared = match property {
                Some(command) => prepared.select_property_reading(command)?,
                None => prepared,
            };
            let prepared = match &self.artifact_play {
                Some(play) => prepared.with_artifact_play(play.clone()),
                None => prepared,
            };
            fragment.bind_direct_spoken_mask(prepared)
        } else {
            let request = conduit_face::GenerativePresenterRequest::from_face(
                format!("request/{play}"),
                conduit_std_host::hosted_local_model::finite_face_wording_presenter_policy(),
                face.clone(),
                None,
                conduit_face::GenerativePresenterBounds::reviewed_default(),
            )
            .map_err(|error| format!("prepare selected Mask Presenter request: {error:?}"))?;
            fragment.bind_generative_spoken_mask(
                conduit_std_host::spoken_mask_runtime::SpokenMaskPreparation {
                    request,
                    face: face.clone(),
                    planned_mask: self.planned.clone(),
                    front_subject: subject,
                    target_subject: target,
                    prepared_sign,
                    available_sign,
                },
            )
        }
    }

    pub(super) fn speaks_direct_properties(&self) -> bool {
        if self.played.is_some() {
            return false;
        }
        self.has_selected_speaker()
            && self
                .planned
                .plan
                .fragments
                .iter()
                .flat_map(|fragment| &fragment.placements)
                .any(|placement| {
                    placement.kind_id.as_str() == conduit_face::DIRECT_FACE_WORDING_KIND
                })
    }

    fn has_selected_speaker(&self) -> bool {
        self.planned
            .plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .any(|placement| {
                placement.implementation_id.as_str()
                    == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
            })
    }

    pub(super) fn awaits_speaker(&self) -> bool {
        self.played.is_none() && self.artifact.is_some() && self.has_selected_speaker()
    }

    pub(super) fn confirm_speaker(
        &mut self,
        received: impl Iterator<Item = FragmentPlaybackCompletion>,
    ) -> Result<bool, String> {
        let (None, Some(artifact)) = (&self.played, &self.artifact) else {
            return Ok(false);
        };
        let mut playback = received.filter(|completion| {
            Some(&completion.play) == self.speaker_play.as_ref()
                && self.planned.plan.fragments.iter().any(|fragment| {
                    fragment.host_id == completion.play.host_id
                        && fragment.boot_id == completion.play.boot_id
                        && fragment.placements.iter().any(|placement| {
                            placement.placement_id == completion.placement
                                && placement.implementation_id.as_str()
                                    == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
                        })
                })
        });
        let Some(completion) = playback.next() else {
            return Ok(false);
        };
        if playback.next().is_some()
            || completion.frames != u64::from(artifact.frames)
            || completion.pcm_sha256 != artifact.content_sha256
        {
            return Err("played PCM differs from the selected spoken Mask artifact".into());
        }
        self.played = Some(completion);
        Ok(true)
    }

    pub(super) fn receipt(&self) -> Option<serde_json::Value> {
        let show = self.show.as_ref()?;
        Some(serde_json::json!({
            "show": show.show_id,
            "face": show.face_id,
            "face_revision": show.face_revision,
            "artifact": self.artifact,
            "speaker": self.played,
        }))
    }

    pub(super) fn acknowledged_occurrence(&self) -> Option<(&Face, &MaskShow)> {
        if self.has_selected_speaker() && self.played.is_none() {
            return None;
        }
        Some((self.face.as_ref()?, self.show.as_ref()?))
    }
}

fn decode_selected_show(
    bytes: &[u8],
    face: &Face,
    play: &ActivePlayIdentity,
    planned: &conduit_face::PlannedMaskPlot,
    artifact_play: Option<&ActivePlayIdentity>,
) -> Result<(MaskShow, Option<conduit_face::SpokenMaskArtifactReceipt>), String> {
    let (show, artifact) =
        if let Ok(result) = serde_json::from_slice::<DirectArtifactAcknowledgedSpokenShow>(bytes) {
            match artifact_play {
                Some(play) => result.validate_with_artifact_play(face, play),
                None => result.validate(face),
            }
            .map_err(|error| format!("selected direct Mask artifact: {error:?}"))?;
            (result.show, Some(result.artifact))
        } else if let Ok(result) = serde_json::from_slice::<ArtifactAcknowledgedSpokenShow>(bytes) {
            result
                .validate_owner_artifact(face)
                .map_err(|error| format!("selected generated Mask artifact: {error:?}"))?;
            (result.show, Some(result.artifact))
        } else {
            (
                serde_json::from_slice::<MaskShow>(bytes)
                    .map_err(|error| format!("selected Mask Show: {error}"))?,
                None,
            )
        };
    show.validate(face)
        .map_err(|error| format!("validate selected Mask Show: {error:?}"))?;
    if show.planned_mask != *planned
        || show.show.active_play_id != play.active_play_id
        || show.show.plan_id != play.plan_id
        || show.show.host_id != play.host_id
        || show.show.boot_id != play.boot_id
        || show.show.lifecycle != conduit_face::ManifestationLifecycle::Available
    {
        return Err("selected Mask Show differs from its available fragment Play".into());
    }
    Ok((show, artifact))
}
