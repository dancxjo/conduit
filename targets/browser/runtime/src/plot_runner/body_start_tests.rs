//! Deterministic Host observations; no DOM acquisition or physical claim.
use super::*;
#[path = "body_start_fixture.rs"]
mod fixture;
pub(in crate::plot_runner) use fixture::{request, request_from_sources};

#[test]
fn dormant_complete_workset_owns_preparation_without_polling_or_publishing_start() {
    let request = request();
    let expected_plots = request.plan.plots.len();
    assert!(expected_plots > 1);
    let play = conduit_body::BodyPlayIdentity::bind(&request.plan, request.play_sequence);
    let prepared = prepare_dormant(request).unwrap();
    assert_eq!(prepared.play, play);
    assert_eq!(prepared.session.fragments.len(), expected_plots);
    assert!(prepared.session._resource_admissions.is_some());
    assert!(prepared.session.pending.is_empty());
    assert!(prepared.session.latest_face.is_none());
    assert_eq!(prepared.session.timer_completions, 0);
    assert_eq!(prepared.session.manifestation_completions, 0);
    let signs = serde_json::to_value(prepared.session.kernel_signs()).unwrap();
    assert_eq!(
        signs["prepared_storage"]["partitions"]
            .as_array()
            .unwrap()
            .len(),
        expected_plots
    );
    assert!(
        signs["prepared_storage"]["reserved_storage_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    #[cfg(feature = "creche-surface")]
    {
        assert!(crate::plot_runner::workspace::require_empty().is_ok());
        assert!(crate::plot_runner::workspace::require_started(&play).is_err());
    }
    // Dropping the private allocation is neither admission nor a started Play.
    drop(prepared);
    #[cfg(feature = "creche-surface")]
    assert!(crate::plot_runner::workspace::require_started(&play).is_err());
    let (session, started) = prepare_dormant(fixture::request())
        .unwrap()
        .start()
        .unwrap();
    assert_eq!(started.play, play);
    assert!(matches!(started.progress, TourProgress::Effect(_)));
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn checked_tutorial_plot_projects_current_body_truth_inside_its_admitted_play() {
    let request = request_from_sources(&[include_str!("../../../../../plots/tour/main.conduit")]);
    let body_id = request.plan.body_id.clone();
    let (mut session, started) = prepare(request).unwrap();
    let mut progress = started.progress;
    let effect = loop {
        let TourProgress::Effect(effect) = progress else {
            panic!("resident Tutorial stopped before its application view")
        };
        match *effect {
            TourHostEffect::ApplicationEvent(_) => {
                progress = session.advance_with_output(&[0]).unwrap();
            }
            TourHostEffect::Manifestation(effect) => break effect,
            _ => progress = session.advance().unwrap(),
        }
    };
    assert_eq!(
        effect.face_kind,
        conduit_semantic_catalog::APPLICATION_VIEW_FACE_KIND
    );
    let view = conduit_face::ApplicationView::decode(
        effect
            .application_view
            .as_deref()
            .expect("resident Tutorial carries its encoded semantic view"),
    )
    .unwrap();
    assert!(view.nodes.iter().any(|node| {
        node.text.contains("Lifecycle evidence")
            && node.text.contains("Not yet fulfilled")
            && node.text.contains("Repair a real failed Wake")
            && node.text.contains("Admit another host")
            && node.text.contains("You can keep exploring")
    }));
    assert!(view
        .actions
        .iter()
        .any(|action| action.id == "body.use-current"));
    assert!(view
        .nodes
        .iter()
        .any(|node| node.text.contains("Explore this Body")));
    assert!(view
        .nodes
        .iter()
        .any(|node| node.text.contains("Try the current Plot")));
    assert_eq!(session.active_play_id, started.play.active_play_id);
    assert_eq!(started.play.body_id, body_id);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn ordinary_five_plot_body_is_not_confined_to_the_single_plot_gear_table() {
    let sources = (0..5)
        .map(|index| format!("plot body_{index} {{\n message: text/literal(\"hello\")\n first: text/upper\n second: text/upper\n result: face/text(\"Message\")\n message >> first >> second >> result\n}}\n"))
        .collect::<Vec<_>>();
    let source_refs = sources.iter().map(String::as_str).collect::<Vec<_>>();
    let request = request_from_sources(&source_refs);
    let placements = request
        .plan
        .plots
        .iter()
        .flat_map(|plot| &plot.plan.fragments)
        .map(|fragment| fragment.placements.len())
        .sum::<usize>();
    assert!(placements > crate::installed_browser::MAXIMUM_BROWSER_PLOT_GEARS);
    assert!(placements <= crate::installed_browser::MAXIMUM_BROWSER_GEARS);
    let (session, started) = prepare(request).unwrap();
    assert_eq!(session.fragments.len(), 5);
    assert_eq!(started.play.wake_id, started.wake_at_start.wake_id);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn living_button_keeps_the_completed_clock_and_telegraph_in_one_body_play() {
    let request = request_from_sources(&[
        include_str!("../../../../../plots/button-across-room/main.conduit"),
        include_str!("../../../../../plots/clock/main.conduit"),
        include_str!("../../../../../plots/desk-telegraph/main.conduit"),
    ]);
    let original = request.plan.clone();
    let (mut session, started) = prepare(request).unwrap();
    assert!(started.play.validate_for(&original));
    let mut progress = started.progress;
    let mut transitions = 0_u64;
    let mut ticks = Vec::new();
    let mut levels = Vec::new();
    let mut telegraph = false;
    let mut keys = 0_usize;
    loop {
        match progress {
            TourProgress::Effect(effect) => {
                let output = match *effect {
                    TourHostEffect::ButtonTransition(_) => {
                        let bytes = conduit_semantic_catalog::button_transition_value(
                            "button/primary",
                            transitions.is_multiple_of(2),
                            transitions,
                        )
                        .unwrap()
                        .canonical_bytes()
                        .unwrap();
                        transitions += 1;
                        Some(bytes)
                    }
                    TourHostEffect::Timer(timer) => {
                        assert_eq!(timer.duration_millis, 1000);
                        None
                    }
                    TourHostEffect::KeyEvent(_) => {
                        let (usage, transition) = match keys {
                            0 => (0x04, conduit_human::KeyTransition::Pressed),
                            1 => (0x04, conduit_human::KeyTransition::Released),
                            2 => (0x28, conduit_human::KeyTransition::Pressed),
                            3 => (0x28, conduit_human::KeyTransition::Released),
                            extra if extra.is_multiple_of(2) => {
                                (0x04, conduit_human::KeyTransition::Pressed)
                            }
                            _ => (0x04, conduit_human::KeyTransition::Released),
                        };
                        keys += 1;
                        Some(
                            conduit_human::KeyEvent::new(
                                usage,
                                transition,
                                conduit_human::KeyModifiers::NONE,
                            )
                            .unwrap()
                            .encode()
                            .to_vec(),
                        )
                    }
                    TourHostEffect::Manifestation(value) => {
                        assert_eq!(value.active_play_id, started.play.active_play_id.as_str());
                        assert!(original
                            .plots
                            .iter()
                            .any(|part| part.plan.plan_id.as_str() == value.plan_id));
                        match value.face_kind.as_str() {
                            conduit_semantic_catalog::TICK_FACE_KIND => {
                                ticks.push(value.text.unwrap())
                            }
                            conduit_semantic_catalog::INDICATOR_STATE_FACE_KIND => {
                                levels.push(value.text.unwrap())
                            }
                            "face/text" => {
                                assert_eq!(value.text.as_deref(), Some("a"));
                                telegraph = true;
                            }
                            _ => panic!("unexpected manifestation"),
                        }
                        None
                    }
                    _ => panic!("unexpected effect"),
                };
                progress = match output {
                    Some(bytes) => session.advance_with_output(&bytes).unwrap(),
                    None => session.advance().unwrap(),
                };
                if transitions >= 2 && ticks.len() >= 5 && levels.len() >= 2 && telegraph {
                    break;
                }
            }
            TourProgress::Waiting {
                disposition,
                active_play_id,
                pending_effects,
                ..
            } => {
                assert_eq!(disposition, "quiescent_awaiting_input");
                assert_eq!(active_play_id, started.play.active_play_id.as_str());
                assert_eq!(pending_effects, 0);
                panic!("standing Body became quiescent before its acceptance observations");
            }
            _ => panic!("unexpected progress"),
        }
    }
    assert!(transitions >= 2);
    assert!(ticks.len() >= 5);
    assert!(ticks
        .iter()
        .enumerate()
        .all(|(index, tick)| tick == &index.to_string()));
    assert!(levels.len() >= 2);
    assert!(levels.iter().enumerate().all(|(index, level)| level
        == if index.is_multiple_of(2) {
            "true"
        } else {
            "false"
        }));
    assert!(telegraph);
    assert_eq!(
        session
            .fragments
            .iter()
            .map(|part| &part.plan_id)
            .collect::<Vec<_>>(),
        original
            .plots
            .iter()
            .map(|part| &part.plan.plan_id)
            .collect::<Vec<_>>()
    );
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[test]
fn canonical_firefly_and_unrelated_text_remain_in_one_body_play_until_stop() {
    let request = request_from_sources(&[
        include_str!("../../../../../plots/firefly-choir/main.conduit"),
        "plot unrelated {\n message: text/literal(\"unrelated workload\")\n show: face/text(\"Message\")\n message >> show\n}.\n",
    ]);
    let original = request.plan.clone();
    let (mut session, started) = prepare(request).unwrap();
    assert!(started.play.validate_for(&original));
    assert_eq!(original.plots.len(), 2);

    let mut progress = started.progress;
    let mut pulses = Vec::new();
    let mut rhythms = Vec::new();
    let mut unrelated = false;
    let receipt = loop {
        match progress {
            TourProgress::Effect(effect) => {
                match *effect {
                    TourHostEffect::Timer(timer) => assert_eq!(timer.duration_millis, 240),
                    TourHostEffect::Manifestation(value) => {
                        assert_eq!(value.active_play_id, started.play.active_play_id.as_str());
                        assert!(original
                            .plots
                            .iter()
                            .any(|part| part.plan.plan_id.as_str() == value.plan_id));
                        match value.face_kind.as_str() {
                            conduit_semantic_catalog::PULSE_FACE_KIND => {
                                pulses.push(value.text.unwrap())
                            }
                            conduit_semantic_catalog::RHYTHM_FACE_KIND => {
                                rhythms.push(value.text.unwrap())
                            }
                            "face/text" => {
                                assert_eq!(value.text.as_deref(), Some("unrelated workload"));
                                unrelated = true;
                            }
                            _ => panic!("unexpected manifestation"),
                        }
                    }
                    _ => panic!("unexpected effect"),
                }
                progress = session.advance().unwrap();
                if pulses.len() >= 5 && rhythms.len() >= 5 && unrelated {
                    assert_eq!(session.fragments.len(), 2);
                    break session.cancel().unwrap();
                }
            }
            TourProgress::Receipt(receipt) => {
                panic!("standing Firefly ended before Stop: {receipt:?}");
            }
            _ => panic!("unexpected progress"),
        }
    };

    assert_eq!(receipt.disposition, "cancelled");
    assert_eq!(receipt.active_play_id, started.play.active_play_id.as_str());
    assert_eq!(pulses.len(), 5);
    assert_eq!(rhythms.len(), 5);
    assert!(unrelated);
}

#[test]
fn canonical_signal_garden_and_unrelated_text_complete_in_one_body_play() {
    let request = request_from_sources(&[
        include_str!("../../../../../plots/signal-garden/main.conduit"),
        "plot unrelated {\n message: text/literal(\"unrelated workload\")\n show: face/text(\"Message\")\n message >> show\n}.\n",
    ]);
    let original = request.plan.clone();
    let (mut session, started) = prepare(request).unwrap();
    assert!(started.play.validate_for(&original));
    assert_eq!(original.plots.len(), 2);

    let mut progress = started.progress;
    let mut garden = false;
    let mut unrelated = false;
    loop {
        match progress {
            TourProgress::Effect(effect) => {
                let TourHostEffect::Manifestation(value) = *effect else {
                    panic!("deterministic Garden source must not request a host effect")
                };
                assert_eq!(value.active_play_id, started.play.active_play_id.as_str());
                assert!(original
                    .plots
                    .iter()
                    .any(|part| part.plan.plan_id.as_str() == value.plan_id));
                match value.face_kind.as_str() {
                    conduit_semantic_catalog::GARDEN_STATE_FACE_KIND => {
                        assert_eq!(
                            value.text.as_deref(),
                            Some("garden step 1 · vitality 0.600000 · activity 0.400000")
                        );
                        garden = true;
                    }
                    "face/text" => {
                        assert_eq!(value.text.as_deref(), Some("unrelated workload"));
                        unrelated = true;
                    }
                    _ => panic!("unexpected manifestation"),
                }
                progress = session.advance().unwrap();
            }
            TourProgress::Receipt(receipt) => {
                assert_eq!(receipt.disposition, "completed");
                assert_eq!(receipt.active_play_id, started.play.active_play_id.as_str());
                assert_eq!(receipt.manifestation_completions, 2);
                break;
            }
            _ => panic!("unexpected progress"),
        }
    }

    assert!(garden);
    assert!(unrelated);
    assert_eq!(session.fragments.len(), 2);
}

#[test]
fn unchanged_canonical_clock_uses_installed_browser_tick_face() {
    let source = include_str!("../../../../../plots/clock/main.conduit");
    let (mut session, effect) =
        TourSession::prepare("clock-browser", "clock-boot", source, 1).unwrap();
    let mut progress = TourProgress::Effect(Box::new(effect));
    let mut ticks = Vec::new();
    let mut waits = 0;
    let receipt = loop {
        match progress {
            TourProgress::Effect(effect) => {
                match *effect {
                    TourHostEffect::Timer(timer) => {
                        assert_eq!(timer.duration_millis, 1000);
                        waits += 1;
                    }
                    TourHostEffect::Manifestation(value) => {
                        assert_eq!(value.face_kind, conduit_semantic_catalog::TICK_FACE_KIND);
                        ticks.push(value.text.unwrap());
                    }
                    _ => panic!("unexpected clock effect"),
                }
                progress = session.advance().unwrap();
                if ticks.len() == 5 {
                    break session.cancel().unwrap();
                }
            }
            TourProgress::Receipt(receipt) => {
                panic!("standing clock ended before Stop: {receipt:?}");
            }
            _ => panic!("unexpected clock progress"),
        }
    };
    assert_eq!(receipt.disposition, "cancelled");
    assert_eq!(waits, 5);
    assert_eq!(ticks, ["0", "1", "2", "3", "4"]);
    let malformed = crate::installed_browser::BrowserManifestation {
        data_label: Some("Clock tick".into()),
        kind_id: conduit_semantic_catalog::TICK_FACE_KIND,
        canonical_value: vec![0; 7],
    };
    assert!(decode_manifestation(&malformed).is_err());
}

#[test]
fn exact_body_starts_one_existing_browser_session_and_preserves_partition_identity() {
    let request = request();
    let original = request.plan.clone();
    let (mut session, started) = prepare(request).unwrap();
    assert!(started.play.validate_for(&original));
    assert_eq!(session.active_play_id, started.play.active_play_id);
    assert_eq!(
        session
            ._resource_admissions
            .as_ref()
            .unwrap()
            .admissions()
            .len(),
        2
    );
    assert_eq!(
        started.wake_at_start.lifecycle,
        conduit_body::WakeLifecycle::Playing
    );
    let mut progress = started.progress;
    let mut seen = Vec::new();
    loop {
        match progress {
            TourProgress::Effect(effect) => {
                let TourHostEffect::Manifestation(effect) = *effect else {
                    panic!("unexpected effect")
                };
                assert_eq!(effect.active_play_id, started.play.active_play_id.as_str());
                assert!(original
                    .plots
                    .iter()
                    .any(|part| part.plan.plan_id.as_str() == effect.plan_id));
                seen.push(effect.plan_id);
                progress = session.advance().unwrap();
            }
            TourProgress::Receipt(receipt) => {
                assert_eq!(receipt.disposition, "completed");
                assert_eq!(receipt.active_play_id, started.play.active_play_id.as_str());
                let sign = bind_sign(
                    &session.host_id,
                    &session.boot_id,
                    Some(&session.active_play_id),
                    2,
                );
                assert_eq!(receipt.terminal_sign_id, sign.sign_id.as_str());
                break;
            }
            _ => panic!("unexpected progress"),
        }
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 2);
    assert_eq!(
        session
            .fragments
            .iter()
            .map(|part| &part.plan_id)
            .collect::<Vec<_>>(),
        original
            .plots
            .iter()
            .map(|part| &part.plan.plan_id)
            .collect::<Vec<_>>()
    );
}

#[test]
fn missing_and_stale_observations_or_workload_refuse_before_body_start() {
    let mut missing = request();
    missing.observations.clear();
    assert!(prepare(missing)
        .err()
        .unwrap()
        .contains("MissingObservation"));
    let mut stale = request();
    for observation in &mut stale.observations {
        observation.boot_id = "stale".into();
    }
    assert!(prepare(stale).is_err());
    let mut changed = request();
    changed.plan.workload_revision += 1;
    assert!(prepare(changed).err().unwrap().contains("StaleWorkload"));
}

#[test]
fn two_play_scoped_frequency_cells_install_in_one_body_and_cancel() {
    let first = "plot first {\n frequency: keep Frequency(440Hz) for this play\n tone: audio/continuous-tone\n cadence: time/every(freq = 40ms)\n cadence.tick >> tone.cadence\n frequency >> tone.frequency\n}\n";
    let second = "plot second {\n frequency: keep Frequency(660Hz) for this play\n tone: audio/continuous-tone\n cadence: time/every(freq = 40ms)\n cadence.tick >> tone.cadence\n frequency >> tone.frequency\n}\n";
    let request = request_from_sources(&[first, second]);
    assert_eq!(
        request
            .plan
            .plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .flat_map(|part| &part.states)
            .count(),
        2
    );
    let (session, started) = prepare(request).unwrap();
    assert_eq!(session.active_play_id, started.play.active_play_id);
    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
}

#[path = "audio_filter_tests.rs"]
mod audio_filter_tests;

#[cfg(feature = "creche-surface")]
mod checked_buffered_render {
    use super::*;
    use crate::installed_browser::audio_io;

    // Real library-equivalent selected checked Source, ordinary Workspace
    // planner (including its output-only authority), and actual Body start.
    // Observations below are deterministic acquired-provider inputs; this is
    // not a physical browser/device proof.
    fn selected_request(buffered: bool, sequence: u64) -> BodyStartRequest {
        let source =
            include_str!("../../../../../proof/browser/fixtures/filtered-instrument.conduit");
        let source = if buffered {
            source.replace("audio/continuous-play", "audio/buffered-continuous-play")
        } else {
            source.to_owned()
        };
        selected_request_for(&source, "making", buffered, sequence)
    }
    fn selected_request_for(
        source: &str,
        entry: &str,
        buffered: bool,
        sequence: u64,
    ) -> BodyStartRequest {
        let bundle = serde_json::json!({
            "schema":"conduit.creche/reviewed-plot-bundle@2",
            "plots":[{"slug":entry, "entry":entry, "face_profile":1, "source":source}]
        })
        .to_string();
        let reviewed = crate::creche::body_face_inventory(&bundle).unwrap();
        assert_eq!(reviewed.len(), 1);
        let body = conduit_body::Body::born(
            reviewed[0].source_document_id.as_str().into(),
            reviewed[0].checked_plot_id.as_str().into(),
            1,
            "sign/buffered-born".into(),
        )
        .unwrap();
        let mut history = conduit_body::BodyBiographyEvidence::born(
            body.clone(),
            conduit_body::BodyMembership::new(body.body_id.clone()).unwrap(),
            "Buffered checked Body".into(),
        )
        .unwrap();
        let host = crate::installed_browser::membership_advertisement(
            "browser/audio-owner".into(),
            "boot/audio-owner".into(),
        );
        assert!(!host
            .capabilities
            .contains(&audio_io::buffered_playback_offer()));
        assert!(!host
            .resources
            .iter()
            .any(|r| r.class_id.as_str() == audio_io::BUFFERED_PLAY_RESOURCE));
        let plots = crate::creche::plan_workspace_plots(
            &history,
            &bundle,
            std::slice::from_ref(&host),
            &host.host_id,
            &host.boot_id,
            &[],
            crate::creche::PlanningAuthority {
                browser_audio: crate::creche::BrowserAudioAuthority::Output,
            },
        )
        .unwrap();
        let (body, wake) = body.wake(1, "sign/buffered-wake".into()).unwrap();
        history
            .append_wake(
                body,
                wake.clone(),
                history.records.last().unwrap().sequence + 1,
            )
            .unwrap();
        let plan = conduit_body::BodyPlan::seal(&wake, plots).unwrap();
        let mut demands = BTreeMap::new();
        for binding in plan
            .plots
            .iter()
            .flat_map(|p| &p.plan.fragments)
            .flat_map(|f| &f.placements)
            .flat_map(|g| &g.resources)
        {
            let units = demands
                .entry((binding.pool_id.clone(), binding.class_id.clone()))
                .or_insert(0_u32);
            *units = units.checked_add(binding.units).unwrap();
        }
        let observations = demands
            .into_iter()
            .enumerate()
            .map(|(index, ((pool_id, class_id), units))| {
                if class_id.as_str() == audio_io::BUFFERED_PLAY_RESOURCE {
                    assert!(buffered);
                    assert_eq!(pool_id.as_str(), audio_io::BUFFERED_PLAY_POOL);
                    assert_eq!(units, audio_io::BUFFERED_PLAY_BYTES);
                } else {
                    assert!(host.resources.iter().any(|r| r.pool_id == pool_id
                        && r.class_id == class_id
                        && r.capacity_units >= units));
                }
                conduit_core::ResourceObservation {
                    host_id: host.host_id.clone(),
                    boot_id: host.boot_id.clone(),
                    offer_generation: host.offer_generation,
                    pool_id,
                    class_id,
                    health: conduit_core::ResourceHealth::Ready,
                    unreserved_units: units,
                    utilized_units: 0,
                    sign_id: format!("sign/actual-provider-{sequence}-{index}").into(),
                }
            })
            .collect();
        BodyStartRequest {
            foreground_checked_plot_id: plan.plots[0].plot.checked_plot_id.as_str().into(),
            source: bundle,
            wake,
            plan,
            play_sequence: sequence,
            local_host_id: host.host_id,
            local_boot_id: host.boot_id,
            externally_managed_plan_ids: Vec::new(),
            wallpaper: None,
            observations,
            body_evidence: Some(history),
            owner_face_revision: None,
        }
    }
    fn render_observation(
        request: &mut BodyStartRequest,
    ) -> &mut conduit_core::ResourceObservation {
        request
            .observations
            .iter_mut()
            .find(|r| r.class_id.as_str() == audio_io::BUFFERED_PLAY_RESOURCE)
            .unwrap()
    }
    fn first_two_pcm(
        request: BodyStartRequest,
        buffered: bool,
    ) -> (
        conduit_body::BodyPlayIdentity,
        conduit_body::BodyBiographyEvidence,
    ) {
        let mut history = request.body_evidence.clone().unwrap();
        let (mut session, started) = prepare(request).unwrap();
        history
            .append_wake(
                history.body.clone(),
                started.wake_at_start.clone(),
                history.last_sequence() + 1,
            )
            .unwrap();
        let mut progress = started.progress;
        let mut frames = 0;
        for _ in 0..32 {
            let TourProgress::Effect(effect) = progress else {
                panic!("checked audio Body stopped before actual pending effect")
            };
            match *effect {
                TourHostEffect::AudioIo(effect) => {
                    assert_eq!(effect.effect_kind, "pcm-playback");
                    assert_eq!(
                        effect.render_profile,
                        buffered.then_some(audio_io::BUFFERED_PLAY_PROFILE)
                    );
                    assert_eq!(effect.active_play_id, started.play.active_play_id.as_str());
                    assert_eq!(effect.request_sequence, frames);
                    let hex = effect.frame_hex.expect("actual PCM frame");
                    assert_eq!(hex.len(), (29 + 4000) * 2);
                    let bytes: Vec<u8> = (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                        .collect();
                    let (frame, _) = conduit_audio::PcmFrameHeader::decode_frame(&bytes).unwrap();
                    assert_eq!(frame.frame_count, 2000);
                    frames += 1;
                    if frames == 2 {
                        break;
                    }
                }
                TourHostEffect::Timer(effect) => assert_eq!(effect.duration_millis, 40),
                _ => panic!("unexpected checked audio effect"),
            }
            progress = session.advance().unwrap();
        }
        assert_eq!(frames, 2);
        let terminal = session.cancel().unwrap();
        assert_eq!(
            terminal.active_play_id,
            started.play.active_play_id.as_str()
        );
        assert_eq!(terminal.disposition, "cancelled");
        let wake = started
            .wake_at_start
            .lull(format!("sign/buffered-lull/{}", started.play.wake_id.as_str()).into())
            .unwrap();
        let body = history
            .body
            .retain_after_lull(
                &wake,
                format!("sign/buffered-retained/{}", started.play.wake_id.as_str()).into(),
            )
            .unwrap();
        history
            .append_wake(body, wake, history.last_sequence() + 1)
            .unwrap();
        (started.play, history)
    }
    #[test]
    fn actual_workspace_planner_and_body_start_render_selected_profile_then_retire_and_reenter() {
        let (first, retained) = first_two_pcm(selected_request(true, 7), true);
        // Restored current history, not a new fixture Body: the old proposed
        // Wake must not start again once the owner retains its Lull.
        let mut stale = selected_request(true, 7);
        let restored: conduit_body::BodyBiographyEvidence =
            serde_json::from_slice(&serde_json::to_vec(&retained).unwrap()).unwrap();
        assert_eq!(restored.body_id, first.body_id);
        stale.body_evidence = Some(restored.clone());
        let error = prepare(stale)
            .err()
            .expect("retired current-history Wake refused");
        assert!(error.contains("startup history"), "{error:?}");
        let mut new_history = restored;
        let (body, wake) = new_history
            .body
            .wake(2, "sign/buffered-wake-again".into())
            .unwrap();
        new_history
            .append_wake(body, wake.clone(), new_history.last_sequence() + 1)
            .unwrap();
        let mut next = selected_request(true, 8);
        next.plan = conduit_body::BodyPlan::seal(&wake, next.plan.plots).unwrap();
        next.wake = wake;
        next.body_evidence = Some(new_history);
        let (successor, _) = first_two_pcm(next, true);
        assert_eq!(first.body_id, successor.body_id);
        assert_ne!(first.wake_id, successor.wake_id);
        assert_ne!(first.active_play_id, successor.active_play_id);
        let (legacy, _) = first_two_pcm(selected_request(false, 9), false);
        assert_ne!(successor.active_play_id, legacy.active_play_id);
    }

    #[test]
    fn canonical_authored_theremin_admits_actual_checked_local_producer_closure() {
        let source = include_str!("../../../../../plots/pocket-theremin/main.conduit");
        let (session, started) = prepare(selected_request_for(
            source,
            "phone-two-axis-controller",
            true,
            12,
        ))
        .unwrap();
        assert!(matches!(
            started.progress,
            TourProgress::Effect(_) | TourProgress::Waiting { .. }
        ));
        assert_eq!(session.cancel().unwrap().disposition, "cancelled");
    }
    #[test]
    fn direct_tour_refuses_buffered_profile_but_keeps_existing_tour() {
        let source =
            include_str!("../../../../../proof/browser/fixtures/filtered-instrument.conduit");
        let buffered = source.replace("audio/continuous-play", "audio/buffered-continuous-play");
        let error = TourSession::prepare("browser/audio-owner", "boot/audio-owner", &buffered, 7)
            .err()
            .expect("no direct Tour buffered authority");
        assert!(error.contains("not direct Tour"), "{error}");
        let (legacy, _) = TourSession::prepare(
            "browser/audio-owner",
            "boot/audio-owner",
            include_str!("../../../../../plots/clock/main.conduit"),
            8,
        )
        .unwrap();
        assert_eq!(legacy.cancel().unwrap().disposition, "cancelled");
    }

    #[test]
    fn independently_resealed_forged_upstream_gain_refuses() {
        let mut request = selected_request(true, 7);
        let original = &request.plan.plots[0].plan;
        let mut fragments = original.fragments.clone();
        let producer = fragments[0]
            .placements
            .iter_mut()
            .find(|p| p.kind_id.as_str() == "scalar/literal")
            .unwrap();
        let value = producer
            .configuration
            .iter_mut()
            .find(|c| c.key == "value")
            .unwrap();
        assert_eq!(value.value, conduit_core::ConfigurationValue::I64(500000));
        value.value = conduit_core::ConfigurationValue::I64(500001);
        let forged = conduit_core::seal_plan_with_activation_entries(
            conduit_core::PlotIdentity {
                source_document_id: original.source_document_id.clone(),
                checked_plot_id: original.checked_plot_id.clone(),
                expanded_plot_id: original.expanded_plot_id.clone(),
            },
            original.completion_policy,
            original.realization_backs.clone(),
            original.activations.clone(),
            fragments,
        );
        assert!(conduit_core::verify_plan(&forged));
        assert_ne!(forged.plan_id, original.plan_id);
        let mut plots = request.plan.plots.clone();
        plots[0].plan = forged;
        request.plan = conduit_body::BodyPlan::seal(&request.wake, plots).unwrap();
        let error = prepare(request)
            .err()
            .expect("forged producer configuration refused");
        assert!(
            error.contains("planned Gear differs from selected Source"),
            "{error:?}"
        );
    }

    #[test]
    fn independently_resealed_forged_buffered_input_cord_refuses() {
        let mut request = selected_request(true, 7);
        let original = &request.plan.plots[0].plan;
        let mut fragments = original.fragments.clone();
        let fragment = &mut fragments[0];
        let sink = fragment
            .placements
            .iter()
            .find(|p| audio_io::is_buffered_placement(p))
            .unwrap()
            .placement_id
            .clone();
        let cord = fragment
            .connections
            .iter_mut()
            .find(|c| c.sink_placement_id == sink)
            .unwrap();
        let old_id = cord.connection_id.clone();
        let mut forged_id = old_id.as_str().to_owned();
        let last = forged_id.pop().unwrap();
        forged_id.push(if last == 'a' { 'b' } else { 'a' });
        cord.connection_id = forged_id.into();
        let new_id = cord.connection_id.clone();
        for sign in &mut fragment.expected_sign {
            if let conduit_core::ExpectedSign::ConnectionTerminal(id) = sign {
                if *id == old_id {
                    *id = new_id.clone();
                }
            }
        }
        for terminal in &mut fragment.expected_terminals {
            if let conduit_core::ExpectedTerminal::ConnectionCompleted(id) = terminal {
                if *id == old_id {
                    *id = new_id.clone();
                }
            }
        }
        let forged = conduit_core::seal_plan_with_activation_entries(
            conduit_core::PlotIdentity {
                source_document_id: original.source_document_id.clone(),
                checked_plot_id: original.checked_plot_id.clone(),
                expanded_plot_id: original.expanded_plot_id.clone(),
            },
            original.completion_policy,
            original.realization_backs.clone(),
            original.activations.clone(),
            fragments,
        );
        assert!(conduit_core::verify_plan(&forged));
        assert_ne!(forged.plan_id, original.plan_id);
        let mut plots = request.plan.plots.clone();
        plots[0].plan = forged;
        request.plan = conduit_body::BodyPlan::seal(&request.wake, plots).unwrap();
        let error = prepare(request).err().expect("forged input Cord refused");
        assert!(
            error.contains("input Cord differs from selected Source"),
            "{error:?}"
        );
    }

    #[test]
    fn checked_body_start_refuses_missing_short_stale_foreign_or_unselected_render_capacity() {
        for case in [
            "missing",
            "short",
            "stale",
            "foreign",
            "unselected",
            "missing-source",
            "stale-source",
            "duplicate",
            "wrong-class",
            "over-capacity",
            "utilized",
            "external",
        ] {
            let mut request = selected_request(case != "unselected", 7);
            match case {
                "missing" => request
                    .observations
                    .retain(|r| r.class_id.as_str() != audio_io::BUFFERED_PLAY_RESOURCE),
                "short" => render_observation(&mut request).unreserved_units -= 1,
                "stale" => render_observation(&mut request).offer_generation.0 += 1,
                "foreign" => render_observation(&mut request).boot_id = "foreign/old".into(),
                "unselected" => request
                    .observations
                    .push(render_observation(&mut selected_request(true, 7)).clone()),
                "missing-source" => request.source.clear(),
                "stale-source" => request.source = request.source.replace("500000", "500001"),
                "duplicate" => {
                    let mut duplicate = render_observation(&mut request).clone();
                    duplicate.unreserved_units -= 1;
                    request.observations.push(duplicate);
                }
                "wrong-class" => render_observation(&mut request).class_id = "foreign/class".into(),
                "over-capacity" => render_observation(&mut request).unreserved_units += 1,
                "utilized" => render_observation(&mut request).utilized_units = 1,
                "external" => request
                    .externally_managed_plan_ids
                    .push(request.plan.plots[0].plan.plan_id.clone()),
                _ => unreachable!(),
            }
            let error = prepare(request).err().expect("refused before effects");
            let expected = match case {
                "missing" => "MissingObservation",
                "short" => "Overcommitted",
                "stale" | "foreign" => "StaleObservation",
                "unselected" => "observation without selected local demand",
                "missing-source" => "parse reviewed plot inventory: incomplete plot",
                "stale-source" => "selected Source is absent or stale",
                "duplicate" | "wrong-class" | "over-capacity" | "utilized" => {
                    "observation is ambiguous or exceeds admitted capacity"
                }
                "external" => "requires the locally owned checked Body start",
                _ => unreachable!(),
            };
            assert!(error.contains(expected), "{case}: {error:?}");
        }
    }
}
