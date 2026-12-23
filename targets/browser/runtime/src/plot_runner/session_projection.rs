//! Exact pending platform effect descriptions from the active plan.
use super::*;

impl TourSession {
    pub(super) fn project_pending_effect(
        &mut self,
        index: usize,
    ) -> Result<TourHostEffect, String> {
        let pending = self
            .pending
            .get(index)
            .ok_or("pending browser effect is absent")?;
        let (fragment, placement) =
            placement_in_fragments(&self.fragments, pending.request.node)
                .ok_or_else(|| "Host effect has no planned placement".to_string())?;
        match &pending.effect {
            engine::BrowserHostEffect::AudioCue => Ok(TourHostEffect::AudioCue(Box::new(
                super::audio::describe(self, placement, pending.request.request.0),
            ))),
            engine::BrowserHostEffect::BodyDocument => {
                let document = self.scheduler.documents[usize::from(pending.request.node.0)]
                    .as_ref()
                    .ok_or("missing prepared document")?;
                Ok(TourHostEffect::BodyDocument(Box::new(
                    protocol::DocumentEffect {
                        schema: "conduit.browser/body-document-effect@1",
                        effect_kind: "body-document",
                        source_document_id: fragment.source_document_id.as_str().into(),
                        checked_plot_id: fragment.checked_plot_id.as_str().into(),
                        expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                        plan_id: fragment.plan_id.as_str().into(),
                        fragment_id: fragment.fragment_id.as_str().into(),
                        active_play_id: self.active_play_id.as_str().into(),
                        placement_id: placement.placement_id.as_str().into(),
                        host_id: self.host_id.as_str().into(),
                        boot_id: self.boot_id.as_str().into(),
                        request_sequence: pending.request.request.0,
                        gear_id: placement.gear_id.as_str().into(),
                        maximum_output_bytes: document.maximum + 8,
                        candidate_hex: document.proposal().map(hex_bytes),
                        source_interaction: self.source_interaction.clone(),
                    },
                )))
            }
            engine::BrowserHostEffect::AudioCapture => Ok(TourHostEffect::AudioIo(Box::new(
                protocol::TourAudioIoEffect {
                    schema: "conduit.browser/pcm-audio-effect@1",
                    effect_kind: "audio-capture",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: Some(
                        conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                            + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32,
                    ),
                    maximum_gain_millionths: None,
                    frame_hex: None,
                    source_interaction: self.source_interaction.clone(),
                },
            ))),
            engine::BrowserHostEffect::PcmPlayback { frame } => Ok(TourHostEffect::AudioIo(
                Box::new(protocol::TourAudioIoEffect {
                    schema: "conduit.browser/pcm-audio-effect@1",
                    effect_kind: if frame.is_some() {
                        "pcm-playback"
                    } else {
                        "pcm-playback-drain"
                    },
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: None,
                    maximum_gain_millionths: Some(
                        crate::installed_browser::audio_io::MAXIMUM_SAFE_GAIN_MILLIONTHS,
                    ),
                    frame_hex: frame.as_ref().map(|frame| hex_bytes(frame)),
                    source_interaction: self.source_interaction.clone(),
                }),
            )),
            engine::BrowserHostEffect::PitchTone { hertz } => Ok(TourHostEffect::PitchTone(
                Box::new(super::audio::describe_pitch(
                    self,
                    placement,
                    pending.request.request.0,
                    *hertz,
                )),
            )),
            engine::BrowserHostEffect::Snapshot { .. } => {
                let request = engine::resource_effect::describe(&self.scheduler, pending)?;
                Ok(TourHostEffect::Snapshot(Box::new(
                    protocol::SnapshotEffect {
                        schema: "conduit.browser/resource-effect@1",
                        effect_kind: request.effect_kind,
                        source_document_id: fragment.source_document_id.as_str().into(),
                        checked_plot_id: fragment.checked_plot_id.as_str().into(),
                        expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                        plan_id: fragment.plan_id.as_str().into(),
                        fragment_id: fragment.fragment_id.as_str().into(),
                        active_play_id: self.active_play_id.as_str().into(),
                        placement_id: placement.placement_id.as_str().into(),
                        host_id: self.host_id.as_str().into(),
                        boot_id: self.boot_id.as_str().into(),
                        request_sequence: pending.request.request.0,
                        key: request.key.into(),
                        record: request.record.map(<[u8]>::to_vec),
                        source_interaction: self.source_interaction.clone(),
                    },
                )))
            }
            engine::BrowserHostEffect::Timer { duration_millis } => {
                Ok(TourHostEffect::Timer(Box::new(TourTimerEffect {
                    schema: "conduit.tour/timer-effect@1",
                    effect_kind: "timer",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    duration_millis: *duration_millis,
                    source_interaction: self.source_interaction.clone(),
                })))
            }
            engine::BrowserHostEffect::PointerEvent => {
                Ok(TourHostEffect::PointerEvent(Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.browser/pointer-event-effect@1",
                    effect_kind: "pointer-event",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: crate::installed_browser::MAXIMUM_BROWSER_VALUE_BYTES
                        as u32,
                    source_interaction: self.source_interaction.clone(),
                    choice: None,
                })))
            }
            engine::BrowserHostEffect::ClockObservation
            | engine::BrowserHostEffect::WallpaperClock => Ok(TourHostEffect::ClockObservation(
                Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.browser/clock-observation-effect@1",
                    effect_kind: if matches!(
                        pending.effect,
                        engine::BrowserHostEffect::WallpaperClock
                    ) {
                        "wallpaper-clock"
                    } else {
                        "clock-observation"
                    },
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: 8,
                    source_interaction: self.source_interaction.clone(),
                    choice: None,
                }),
            )),
            engine::BrowserHostEffect::CivilClockObservation => Ok(
                TourHostEffect::CivilClockObservation(Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.browser/civil-clock-observation-effect@1",
                    effect_kind: "civil-clock-observation",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: crate::browser_civil_clock::CIVIL_CLOCK_REPLY_BYTES
                        as u32,
                    source_interaction: self.source_interaction.clone(),
                    choice: None,
                })),
            ),
            engine::BrowserHostEffect::KeyEvent => {
                Ok(TourHostEffect::KeyEvent(Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.tour/key-event-effect@1",
                    effect_kind: "key-event",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: conduit_human::KEY_EVENT_ENCODED_LEN as u32,
                    source_interaction: self.source_interaction.clone(),
                    choice: None,
                })))
            }
            engine::BrowserHostEffect::ButtonTransition => Ok(TourHostEffect::ButtonTransition(
                Box::new(TourButtonTransitionEffect {
                    schema: "conduit.tour/button-transition-effect@1",
                    effect_kind: "button-transition",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: conduit_semantic_catalog::BUTTON_TRANSITION_MAXIMUM_BYTES,
                    source_interaction: self.source_interaction.clone(),
                }),
            )),
            engine::BrowserHostEffect::TextEditor(document) => Ok(
                TourHostEffect::ApplicationEvent(Box::new(TourKeyEventEffect {
                    editor: Some(crate::installed_browser::text_editor::EditorDocument {
                        revision: document.revision.clone(),
                        text: document.text.clone(),
                        label: document.label.clone(),
                    }),
                    schema: "conduit.browser/text-editor-effect@1",
                    effect_kind: "text-editor",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: conduit_semantic_catalog::MAXIMUM_TEXT_EDIT_BYTES,
                    source_interaction: self.source_interaction.clone(),
                    choice: self.scheduler.saved_choices[usize::from(pending.request.node.0)]
                        .clone(),
                })),
            ),
            engine::BrowserHostEffect::ApplicationEvent => Ok(TourHostEffect::ApplicationEvent(
                Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.browser/application-event-effect@1",
                    effect_kind: if self.scheduler.saved_choices
                        [usize::from(pending.request.node.0)]
                    .is_some()
                    {
                        "saved-choice"
                    } else {
                        "application-event"
                    },
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: if self.scheduler.saved_choices
                        [usize::from(pending.request.node.0)]
                    .is_some()
                    {
                        conduit_semantic_catalog::SAVED_CHOICE_MAXIMUM_ID_BYTES
                    } else {
                        conduit_face::MAX_APPLICATION_EVENT_ENCODED_BYTES as u32
                    },
                    source_interaction: self.source_interaction.clone(),
                    choice: self.scheduler.saved_choices[usize::from(pending.request.node.0)]
                        .clone(),
                }),
            )),
            engine::BrowserHostEffect::StemPrepare => {
                Ok(TourHostEffect::StemPrepare(Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.stem/prepare-effect@1",
                    effect_kind: "stem-prepare",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: conduit_body_make::stem_runtime::STEM_OUTCOME_BYTES
                        as u32,
                    source_interaction: self.source_interaction.clone(),
                    choice: None,
                })))
            }
            engine::BrowserHostEffect::TutorialPresenterRequest => Ok(
                TourHostEffect::TutorialPresenterRequest(Box::new(TourKeyEventEffect {
                    editor: None,
                    schema: "conduit.plot/tutorial-presenter-request-effect@1",
                    effect_kind: "tutorial-presenter-request",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    request_sequence: pending.request.request.0,
                    maximum_output_bytes: conduit_ai::MAXIMUM_LLM_INPUT_BYTES as u32,
                    source_interaction: self.source_interaction.clone(),
                    choice: None,
                })),
            ),
            engine::BrowserHostEffect::Manifestation(manifestation) => {
                let partition = self
                    .fragments
                    .iter()
                    .position(|candidate| {
                        candidate.plan_id == fragment.plan_id
                            && candidate.fragment_id == fragment.fragment_id
                    })
                    .ok_or("manifestation partition is absent")?;
                let observation_sequence = pending.request.request.0;
                let face = bind_face(
                    &self.active_play_id,
                    &placement.placement_id,
                    u64::from(observation_sequence),
                );
                use conduit_semantic_catalog::{
                    AMBIENT_HOME_FACE_KIND, RESIDENT_WALLPAPER_FACE_KIND,
                };
                let (display, wallpaper) = match manifestation.kind_id {
                    AMBIENT_HOME_FACE_KIND => {
                        let (time, clock, wallpaper) =
                            crate::installed_browser::ambient_home::decode(
                                &manifestation.canonical_value,
                            )?;
                        (
                            super::manifestation::DecodedManifestation {
                                unit_millis: 0,
                                segments: Vec::new(),
                                text: Some(clock),
                                local_time: Some(time),
                            },
                            Some(wallpaper),
                        )
                    }
                    kind => {
                        let display = decode_manifestation(manifestation)?;
                        let wallpaper = (kind == RESIDENT_WALLPAPER_FACE_KIND)
                            .then(|| {
                                crate::installed_browser::ambient_wallpaper_face::decode(
                                    &manifestation.canonical_value,
                                )
                            })
                            .transpose()?;
                        (display, wallpaper)
                    }
                };
                let effect = TourEffect {
                    schema: "conduit.tour/manifestation-effect@3",
                    effect_kind: "manifestation",
                    source_document_id: fragment.source_document_id.as_str().into(),
                    checked_plot_id: fragment.checked_plot_id.as_str().into(),
                    expanded_plot_id: fragment.expanded_plot_id.as_str().into(),
                    plan_id: fragment.plan_id.as_str().into(),
                    fragment_id: fragment.fragment_id.as_str().into(),
                    active_play_id: self.active_play_id.as_str().into(),
                    face_id: face.face_id.as_str().into(),
                    placement_id: placement.placement_id.as_str().into(),
                    host_id: self.host_id.as_str().into(),
                    boot_id: self.boot_id.as_str().into(),
                    face_kind: manifestation.kind_id.into(),
                    data_label: manifestation.data_label.clone(),
                    insertion_caret: (manifestation.kind_id
                        == conduit_semantic_catalog::TEXT_FACE_KIND
                        && conduit_semantic_catalog::text_face_insertion_caret(
                            &placement.configuration,
                        ))
                    .then_some(true),
                    observation_sequence,
                    realization: self.realization.as_str(),
                    expanded_gears: self
                        .expanded_gears
                        .get(partition)
                        .ok_or("partition Gear evidence is absent")?
                        .clone(),
                    realization_backs: self
                        .realization_backs
                        .get(partition)
                        .ok_or("partition Back evidence is absent")?
                        .clone(),
                    unit_millis: display.unit_millis,
                    segments: display.segments,
                    text: display.text,
                    local_time: display.local_time,
                    wallpaper,
                    application_view: (manifestation.kind_id
                        == conduit_semantic_catalog::APPLICATION_VIEW_FACE_KIND)
                        .then(|| manifestation.canonical_value.clone()),
                    source_interaction: self.source_interaction.clone(),
                };
                self.latest_face = Some(face);
                Ok(TourHostEffect::Manifestation(Box::new(effect)))
            }
        }
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        encoded.push(char::from(DIGITS[usize::from(byte >> 4)]));
        encoded.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    encoded
}
