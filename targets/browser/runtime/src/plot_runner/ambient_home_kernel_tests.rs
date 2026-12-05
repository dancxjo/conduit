//! Exercise the selected Home fixture through the ordinary browser kernel.
use super::*;
use crate::workspace_mask::{BrowserMaskAcknowledgement, BrowserMaskRuntime};
use conduit_body::{
    Body, BodyFaceSelector, BodyMaskChainPlan, BodyMaskTopology, BodyPlan, BodyPlayIdentity,
    BodyPlotPlan, ResidentPlot,
};
use conduit_face::{
    BodyFace, FaceContext, FaceContribution, FaceContributionBasis, FaceContributionRole,
    FaceFocus, ManifestationLifecycle,
};

#[test]
fn the_home_kernel_presents_the_typed_observation_after_its_exact_civil_reply() {
    let plan = crate::installed_browser::ambient_home_route_tests::planned_home();
    let [fragment] = plan.fragments.as_slice() else {
        panic!("expected one local browser fragment");
    };
    let host = crate::installed_browser::membership_advertisement(
        fragment.host_id.clone(),
        fragment.boot_id.clone(),
    );
    let selected = crate::workspace_mask::plan::planned_mask(
        &host,
        crate::workspace_mask::plan::MASK_SOURCE,
        "browser-graphical",
    )
    .unwrap();
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born(
        resident.source_document_id.clone(),
        resident.checked_plot_id.clone(),
        1,
        "sign/home-born".into(),
    )
    .unwrap();
    let (body, wake) = body.wake(1, "sign/home-wake".into()).unwrap();
    let home_face = fragment
        .placements
        .iter()
        .find(|placement| {
            placement.kind_id.as_str() == conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND
        })
        .unwrap();
    let selector = BodyFaceSelector {
        plot: Some(resident.clone()),
        source_placement_id: Some(home_face.placement_id.clone()),
    };
    let body_plan = BodyPlan::seal_with_masks(
        &wake,
        vec![BodyPlotPlan {
            plot: resident.clone(),
            plan: plan.clone(),
        }],
        vec![BodyMaskTopology {
            face: selector.clone(),
            chains: vec![BodyMaskChainPlan {
                stage_placement_ids: selected
                    .plan
                    .fragments
                    .iter()
                    .flat_map(|f| &f.placements)
                    .map(|p| p.placement_id.clone())
                    .collect(),
                plan: selected.plan,
            }],
        }],
    )
    .unwrap();
    let body_play = BodyPlayIdentity::bind(&body_plan, 1);
    let wake = wake
        .body_plan_ready(&body_plan, "sign/home-plan".into())
        .unwrap()
        .body_play_started(&body_plan, &body_play, "sign/home-start".into())
        .unwrap();
    let basis = FaceContributionBasis {
        checked_plot_id: resident.checked_plot_id.clone(),
        plan_id: body_plan.plan_id.clone(),
        active_play_id: body_play.active_play_id,
        required_interaction_context: None,
    };
    let projector = conduit_semantic_catalog::PreparedAmbientFaces::prepare().unwrap();
    let mut previous: Option<(BrowserMaskRuntime, BrowserMaskAcknowledgement)> = None;
    let lowered = lower_plan_fragment(fragment).unwrap();
    validate_envelope(fragment, &lowered, false).unwrap();
    assert_eq!(
        prepare_scheduler(fragment, &lowered).err().as_deref(),
        Some("Ambient Home wallpaper preparation differs from the selected placement")
    );
    let source_placement = fragment
        .placements
        .iter()
        .find(|gear| gear.kind_id.as_str() == conduit_semantic_catalog::AMBIENT_HOME_OBSERVE_KIND)
        .unwrap();
    let deck = serde_json::from_value(serde_json::json!({
        "placement_id": source_placement.placement_id,
        "observation": crate::browser_wallpaper::fixture_deck().to_string()
    }))
    .unwrap();
    let mut scheduler = preparation::prepare_body_scheduler(
        &[(fragment, &lowered)],
        None,
        Some(preparation::ApplicationPreparation {
            plan: &body_plan,
            active_play_id: &basis.active_play_id,
            body_evidence: None,
            source: include_str!("../../../../../plots/ambient-home/main.conduit"),
            foreground_checked_plot_id: basis.checked_plot_id.as_str(),
            wallpaper: Some(&deck),
        }),
    )
    .unwrap();
    let mut reply = [0; crate::browser_civil_clock::CIVIL_CLOCK_REPLY_BYTES];
    reply[..8].copy_from_slice(&1_793_523_600_876_u64.to_le_bytes());
    reply[8..10].copy_from_slice(&(-480_i16).to_le_bytes());
    reply[10..].copy_from_slice(b"2026-11-0101:00:00");
    let mut calls = 0;
    let mut presentations = 0;
    for _ in 0..12 {
        let DriveStatus::Effect(pending) = drive(&mut scheduler, fragment).unwrap() else {
            panic!("standing Ambient Home terminated before presentation");
        };
        match &pending.effect {
            BrowserHostEffect::Timer { .. } => {
                complete_host_effect(&mut scheduler, &pending).unwrap();
            }
            BrowserHostEffect::CivilClockObservation => {
                if calls == 1 {
                    reply[..8].copy_from_slice(&1_793_523_900_876_u64.to_le_bytes());
                    reply[10..].copy_from_slice(b"2026-11-0101:05:00");
                }
                calls += 1;
                assert!(
                    complete_host_effect_with_output(&mut scheduler, &pending, &reply[..27])
                        .is_err()
                );
                complete_host_effect_with_output(&mut scheduler, &pending, &reply).unwrap();
            }
            BrowserHostEffect::Manifestation(home) => {
                assert_eq!(calls, presentations + 1);
                assert_eq!(
                    home.kind_id,
                    conduit_semantic_catalog::AMBIENT_HOME_FACE_KIND
                );
                let (_, clock, wallpaper) =
                    crate::installed_browser::ambient_home::decode(&home.canonical_value).unwrap();
                assert!(clock.contains("Weather unavailable"), "{clock}");
                assert!(matches!(
                    wallpaper,
                    crate::installed_browser::ambient_wallpaper_face::WallpaperPresentation::Available { .. }
                ));
                let record =
                    conduit_core::validate_canonical_structured_value(&home.canonical_value)
                        .unwrap();
                let wallpaper = record.record_field("wallpaper").unwrap().unwrap();
                let selection = wallpaper.variant_payload("available").unwrap().unwrap();
                let image = selection.record_field("image").unwrap().unwrap();
                let read_metadata = |field| {
                    image
                        .record_field(field)
                        .unwrap()
                        .unwrap()
                        .primitive_bytes("value/text")
                        .unwrap()
                };
                assert_eq!(
                    read_metadata("title"),
                    format!("Photo {presentations}").as_bytes()
                );
                assert_eq!(
                    read_metadata("source"),
                    format!("NASA APOD/example-{presentations}").as_bytes()
                );
                assert_eq!(read_metadata("attribution"), b"Observer");
                assert_eq!(
                    read_metadata("license"),
                    b"License not supplied by provider"
                );
                let clock = record.record_field("clock_weather").unwrap().unwrap();
                assert_eq!(
                    clock
                        .record_field("local_time")
                        .unwrap()
                        .unwrap()
                        .primitive_bytes("value/text")
                        .unwrap(),
                    if presentations == 0 {
                        b"01:00:00"
                    } else {
                        b"01:05:00"
                    }
                );
                complete_host_effect(&mut scheduler, &pending).unwrap();
                let contribution = projector
                    .home_canonical_observation(basis.clone(), &home.canonical_value)
                    .unwrap();
                let context = if presentations == 0 {
                    FaceContext::Overview
                } else {
                    FaceContext::Inspection(resident.checked_plot_id.clone())
                };
                let revision = presentations as u64 + 1;
                let face = BodyFace::project(
                    &body,
                    Some(&wake),
                    revision,
                    context,
                    FaceFocus::Body,
                    vec![FaceContribution::from_face(
                        if presentations == 0 {
                            FaceContributionRole::Foreground
                        } else {
                            FaceContributionRole::Inspection
                        },
                        contribution,
                    )],
                )
                .unwrap()
                .face;
                let prior = previous.take().map(|(mut prior, ack)| {
                    prior.retire().unwrap();
                    assert!(prior.acknowledge(&ack).is_err());
                    ack
                });
                let wrong_selector = BodyFaceSelector {
                    plot: Some(resident.clone()),
                    source_placement_id: None,
                };
                assert!(BrowserMaskRuntime::prepare_selected_in_body_plan(
                    body.body_id.clone(),
                    fragment.host_id.clone(),
                    fragment.boot_id.clone(),
                    face.clone(),
                    wake.clone(),
                    body_plan.clone(),
                    &wrong_selector,
                    revision,
                )
                .is_err());
                let (mut mask, effect) = BrowserMaskRuntime::prepare_selected_in_body_plan(
                    body.body_id.clone(),
                    fragment.host_id.clone(),
                    fragment.boot_id.clone(),
                    face,
                    wake.clone(),
                    body_plan.clone(),
                    &selector,
                    revision,
                )
                .unwrap();
                if let Some(prior) = prior {
                    assert_ne!(effect.show_id, prior.show_id);
                    assert_eq!(effect.mask_plan_id, prior.mask_plan_id);
                    assert!(mask.acknowledge(&prior).is_err());
                }
                let ack = BrowserMaskAcknowledgement {
                    show_id: effect.show_id,
                    manifestation_id: effect.manifestation_id,
                    mask_plan_id: effect.mask_plan_id,
                    active_play_id: effect.mask_play.active_play_id,
                    placement_id: effect.placement_id,
                    face_id: effect.face_id,
                    face_revision: effect.face_revision,
                };
                mask.acknowledge(&ack).unwrap();
                assert_eq!(
                    mask.observation().mask_show.show.lifecycle,
                    ManifestationLifecycle::Available
                );
                previous = Some((mask, ack));
                presentations += 1;
                if presentations == 2 {
                    let (mut current, ack) = previous.take().unwrap();
                    current.retire().unwrap();
                    assert!(current.acknowledge(&ack).is_err());
                    scheduler.cancel().unwrap();
                    return;
                }
            }
            _ => panic!("unrelated obligation in the Ambient Home Plan"),
        }
    }
    panic!("missing Ambient Home presentation");
}
