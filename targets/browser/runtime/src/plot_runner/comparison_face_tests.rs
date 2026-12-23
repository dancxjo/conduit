//! Ordinary checked timing composition with deterministic platform completions.
use super::*;

#[test]
fn timed_input_compares_through_canonical_nested_plots_until_stop() {
    let source = comparison_source();
    let projection = compact_patchbay::project_with_face(
        &source,
        1,
        false,
        crate::installed_browser::FaceProfile::PatternComparison,
    )
    .unwrap();
    assert!(projection.diagnostics.is_empty());
    let (mut session, _) = TourSession::prepare_with_profile(
        "browser/timing",
        "boot/timing",
        &source,
        1,
        MorseRealization::Direct,
        crate::installed_browser::FaceProfile::PatternComparison,
    )
    .unwrap();
    assert_eq!(
        projection.checked_plot_id,
        session.fragments[0].checked_plot_id.as_str()
    );
    let mut transition = 0_u64;
    let mut clock = 0;
    let times = [100_u64, 150, 200, 250, 500];
    for _ in 0..80 {
        let progress = session.poll_effect().unwrap();
        let progress = match progress {
            TourProgress::Cancellation {
                active_play_id,
                placement_id,
                request_sequence,
                ..
            } => session
                .acknowledge_cancellation(&active_play_id, &placement_id, request_sequence)
                .unwrap(),
            TourProgress::Waiting { .. } => {
                let effect = session
                    .pending
                    .iter()
                    .min_by_key(|effect| match effect.effect {
                        engine::BrowserHostEffect::Manifestation(_) => 0,
                        engine::BrowserHostEffect::ClockObservation => 1,
                        engine::BrowserHostEffect::ButtonTransition => 2,
                        _ => 3,
                    })
                    .unwrap();
                let output = match effect.effect {
                    engine::BrowserHostEffect::ClockObservation => {
                        let bytes = times[clock].to_le_bytes().to_vec();
                        clock += 1;
                        Some(bytes)
                    }
                    engine::BrowserHostEffect::ButtonTransition => {
                        let bytes = conduit_semantic_catalog::button_transition_value(
                            "button/primary",
                            transition.is_multiple_of(2),
                            transition,
                        )
                        .unwrap()
                        .canonical_bytes()
                        .unwrap();
                        transition += 1;
                        Some(bytes)
                    }
                    engine::BrowserHostEffect::Manifestation(_) => None,
                    _ => panic!("completed input must not require firing a deadline"),
                };
                let play = session.active_play_id.as_str().to_owned();
                let placement = session.fragments[0].placements[usize::from(effect.request.node.0)]
                    .placement_id
                    .as_str()
                    .to_owned();
                let request = effect.request.request.0;
                session
                    .complete_effect(&play, &placement, request, output.as_deref())
                    .unwrap()
            }
            progress => progress,
        };
        match progress {
            TourProgress::Effect(effect) => {
                if let TourHostEffect::Manifestation(effect) = *effect {
                    assert_eq!(transition, 5);
                    assert_eq!(clock, 5);
                    let text = effect.text.as_ref().unwrap();
                    assert!(
                        text.contains("matched: true")
                            && text.contains("score_millionths: 1000000"),
                        "{text}"
                    );
                    assert_eq!(session.cancel().unwrap().disposition, "cancelled");
                    return;
                }
            }
            TourProgress::Receipt(receipt) => {
                panic!("standing timing input ended before Stop: {receipt:?}");
            }
            _ => {}
        }
    }
    panic!("timing composition did not manifest before Stop");
}

#[test]
fn canonical_secret_knock_demo_runs_two_attempts_in_one_play() {
    let source = include_str!("../../../../../plots/secret-knock/main.conduit");
    let projection = compact_patchbay::project_with_face(
        source,
        7,
        false,
        crate::installed_browser::FaceProfile::PatternComparison,
    )
    .unwrap();
    assert!(projection.diagnostics.is_empty());
    assert!(projection
        .gears
        .iter()
        .any(|gear| gear.kind_id == conduit_semantic_catalog::TEMPLATE_STORAGE_KIND));
    let (mut session, _) = TourSession::prepare_with_profile(
        "browser/secret-knock",
        "boot/secret-knock",
        source,
        7,
        MorseRealization::Direct,
        crate::installed_browser::FaceProfile::PatternComparison,
    )
    .unwrap();
    let times = [100_u64, 150, 200, 300, 500, 550, 600, 650, 700, 800, 1000];
    let play_id = session.active_play_id.as_str().to_owned();
    let mut transition = 0_u64;
    let mut clock = 0;
    let mut manifested = Vec::new();
    for _ in 0..600 {
        let mut progress = session.poll_effect().unwrap_or_else(|error| {
            panic!(
                "Secret Knock poll failed after transitions={transition} clocks={clock} manifested={manifested:?}: {error}"
            )
        });
        if let TourProgress::Cancellation {
            active_play_id,
            placement_id,
            request_sequence,
            ..
        } = progress
        {
            progress = session
                .acknowledge_cancellation(&active_play_id, &placement_id, request_sequence)
                .unwrap();
        }
        if let TourProgress::Effect(effect) = &progress {
            if let TourHostEffect::Manifestation(face) = &**effect {
                manifested.push(face.text.clone().unwrap());
            }
        }
        if let Some(effect) = session
            .pending
            .iter()
            .filter(|effect| !matches!(effect.effect, engine::BrowserHostEffect::Timer { .. }))
            .min_by_key(|effect| match effect.effect {
                engine::BrowserHostEffect::Manifestation(_) => 0,
                engine::BrowserHostEffect::ClockObservation => 1,
                engine::BrowserHostEffect::ButtonTransition => 2,
                _ => 3,
            })
        {
            let effect_kind = match effect.effect {
                engine::BrowserHostEffect::ClockObservation => "clock",
                engine::BrowserHostEffect::CivilClockObservation => "civil-clock",
                engine::BrowserHostEffect::WallpaperClock => "wallpaper-clock",
                engine::BrowserHostEffect::AudioCue => "audio",
                engine::BrowserHostEffect::ButtonTransition => "button",
                engine::BrowserHostEffect::Manifestation(_) => "manifestation",
                _ => "unexpected",
            };
            let output = match &effect.effect {
                engine::BrowserHostEffect::ClockObservation => {
                    let bytes = times[clock].to_le_bytes().to_vec();
                    clock += 1;
                    Some(bytes)
                }
                engine::BrowserHostEffect::ButtonTransition => {
                    let bytes = conduit_semantic_catalog::button_transition_value(
                        "button/primary",
                        transition.is_multiple_of(2),
                        transition,
                    )
                    .unwrap()
                    .canonical_bytes()
                    .unwrap();
                    transition += 1;
                    Some(bytes)
                }
                engine::BrowserHostEffect::Manifestation(_) => None,
                _ => panic!("Secret Knock requested an unexpected platform effect"),
            };
            let play = session.active_play_id.as_str().to_owned();
            let placement = session.fragments[0].placements[usize::from(effect.request.node.0)]
                .placement_id
                .as_str()
                .to_owned();
            progress = session
                .complete_effect(
                    &play,
                    &placement,
                    effect.request.request.0,
                    output.as_deref(),
                )
                .unwrap_or_else(|error| {
                    panic!(
                        "Secret Knock {effect_kind} effect failed after transitions={transition} clocks={clock} manifested={manifested:?}: {error}"
                    )
                });
        }
        if let TourProgress::Effect(effect) = &progress {
            if let TourHostEffect::Manifestation(face) = &**effect {
                manifested.push(face.text.clone().unwrap());
            }
        }
        if manifested.len() == 2 {
            assert_eq!(session.active_play_id.as_str(), play_id);
            assert_eq!(transition, 11);
            assert_eq!(clock, 11);
            assert!(
                manifested.iter().all(|text| text.contains("matched: true")),
                "{manifested:?}"
            );
            assert_eq!(session.cancel().unwrap().disposition, "cancelled");
            return;
        }
        if let TourProgress::Receipt(receipt) = progress {
            panic!("living Secret Knock ended before Stop: {receipt:?}");
        }
    }
    panic!(
        "canonical Secret Knock demo did not produce two attempts: transitions={transition} clocks={clock} manifested={manifested:?} pending={:?}",
        session.pending.iter().map(|effect| match &effect.effect {
            engine::BrowserHostEffect::StemPrepare => "stem-prepare",
            engine::BrowserHostEffect::ClockObservation => "clock",
            engine::BrowserHostEffect::CivilClockObservation => "civil-clock",
                engine::BrowserHostEffect::WallpaperClock => "wallpaper-clock",
            engine::BrowserHostEffect::AudioCue => "audio",
            engine::BrowserHostEffect::AudioCapture => "audio-capture",
            engine::BrowserHostEffect::PcmPlayback { .. } => "pcm-playback",
            engine::BrowserHostEffect::PitchTone { .. } => "pitch-tone",
            engine::BrowserHostEffect::ButtonTransition => "button",
            engine::BrowserHostEffect::Manifestation(_) => "manifestation",
            engine::BrowserHostEffect::Timer { .. } => "timer",
            engine::BrowserHostEffect::Snapshot { .. } => "snapshot",
            engine::BrowserHostEffect::KeyEvent => "key",
            engine::BrowserHostEffect::PointerEvent => "pointer",
            engine::BrowserHostEffect::BodyDocument => "body-document",
            engine::BrowserHostEffect::TextEditor(_) => "text-editor",
            engine::BrowserHostEffect::ApplicationEvent => "application-event",
            engine::BrowserHostEffect::TutorialPresenterRequest => "tutorial-presenter-request",
        }).collect::<Vec<_>>()
    );
}

fn comparison_source() -> String {
    let source = "plot zz-timing {\n button: input/button\n attempt: time/pressed-button-attempt(maximum-presses = 3, maximum-transitions = 5, timeout-ms = 1000ms)\n derive: derive-intervals\n normalize: normalize-durations\n compare: compare-pattern(metric = \"maximum-absolute-millionths@1\", tolerance-millionths = 0)\n show: face/structured-info(\"Observation\")\n button.transition >> attempt.transition\n attempt.events >> derive.events\n derive.intervals >> normalize.intervals\n normalize.normalized >> compare.candidate\n normalize.normalized >> compare.template\n compare.comparison >> show.input\n}\n";
    let source = source.replacen("\n}\n", "\n}.\n", 1);
    // Import the exact canonical reusable declarations, without the namesake's
    // storage-dependent root. This fixture does not claim full Secret Knock support.
    let canonical = include_str!("../../../../../plots/secret-knock/main.conduit");
    let start = canonical.find("plot normalize-durations (").unwrap();
    let end = canonical.find("# The Gallery entry").unwrap();
    format!("{}\n{source}", &canonical[start..end])
}

#[test]
fn admitted_comparison_adapter_presents_a_distinct_non_match() {
    use crate::installed_browser::{comparison_face, pattern_comparison, FaceProfile};
    use conduit_semantic_catalog::{normalized_value, PatternComparisonInput};
    let (session, _) = TourSession::prepare_with_profile(
        "comparison/host",
        "comparison/boot",
        &comparison_source(),
        2,
        MorseRealization::Direct,
        FaceProfile::PatternComparison,
    )
    .unwrap();
    let placement = session.fragments[0]
        .placements
        .iter()
        .find(|placement| {
            placement.implementation_id.as_str()
                == pattern_comparison::COMPARE_PATTERN_BROWSER_IMPLEMENTATION
        })
        .unwrap();
    let mut codec = pattern_comparison::prepare_codec(placement)
        .unwrap()
        .unwrap();
    let candidate = normalized_value(&[333_333, 1_000_000])
        .unwrap()
        .canonical_bytes()
        .unwrap();
    let template = normalized_value(&[500_000, 1_000_000])
        .unwrap()
        .canonical_bytes()
        .unwrap();
    assert!(codec
        .execute(PatternComparisonInput::Template, &template)
        .unwrap()
        .is_none());
    let output = codec
        .execute(PatternComparisonInput::Candidate, &candidate)
        .unwrap()
        .unwrap();
    let text = comparison_face::text(output).unwrap();
    assert!(text.contains("matched: false"), "{text}");
    assert!(text.contains("score_millionths: 833333"), "{text}");
    assert!(text.contains("tolerance_millionths: 0"), "{text}");
    assert!(text.contains("maximum-absolute-millionths@1"), "{text}");
}
