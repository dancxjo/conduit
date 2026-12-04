//! Owned admission and borrowed route checks keep the same Plan/Mask refusals.
use super::*;
use conduit_body::{BodyBiographyEvidence, BodyLifecycleSession, BodyMembership};
use conduit_face::{LocalOwnerMaskRouteError, LocalOwnerMaskRouteSeal};

#[test]
fn borrowed_route_checks_preserve_owned_admission_and_tampered_plan_refusals() {
    let (planned, host) = plan_mask_with_host(
        "plot browser (\n >> face: Face\n interaction: FaceInteraction...| >>\n show: Show >>\n) {\n output: web/dom\n input: web/input\n face >> output.face\n output.show >> show\n input.interaction >> interaction\n}\n",
        "browser",
    );
    let body = Body::born(
        planned.mask.plot_identity.source_document_id.clone(),
        planned.mask.plot_identity.checked_plot_id.clone(),
        1,
        SignId::from("sign/borrowed-mask-check"),
    )
    .unwrap();
    let body_id = body.body_id.clone();
    let membership = BodyMembership::new(body_id.clone()).unwrap();
    let evidence = BodyBiographyEvidence::born(body, membership, "Mask check".into()).unwrap();
    let session = BodyLifecycleSession::open(evidence).unwrap();
    let face = Face::new(
        1,
        FaceBasis {
            body_id: Some(body_id),
            wake_id: None,
            source_document_id: None,
            checked_plot_id: None,
            expanded_plot_id: None,
            plan_id: None,
            active_play_id: None,
            sign_ids: vec![],
        },
        vec![FaceSubject {
            identity: "mask/check".into(),
            role: FaceRole::Plot,
            name: "Mask check".into(),
        }],
        vec![],
        vec![],
        vec![],
    )
    .unwrap();
    assert_eq!(
        PlannedMaskPlot::admit(&planned.mask, &planned.plan).unwrap(),
        planned
    );
    let sealed = LocalOwnerMaskRouteSeal::seal_lulled(&session, &face, &host, &planned).unwrap();
    sealed.validate_current(&session, &face, &host).unwrap();
    for mutation in 0..7 {
        let mut changed = planned.clone();
        let expected = match mutation {
            0 => {
                changed.plan.plan_id = "plan/forged".into();
                MaskPlotError::StalePlan
            }
            1 => {
                changed.mask.plot_identity.source_document_id = "source/other".into();
                MaskPlotError::StalePlan
            }
            2 => {
                changed.mask.plot_identity.checked_plot_id = "checked/other".into();
                MaskPlotError::StalePlan
            }
            3 => {
                changed.mask.plot_identity.expanded_plot_id = "expanded/other".into();
                MaskPlotError::StalePlan
            }
            4 => {
                changed.mask.face_input.gear_id = "missing-face-gear".into();
                MaskPlotError::MissingPlannedBoundary
            }
            5 => {
                changed.mask.interaction_output.front_port_id = "missing-interaction".into();
                MaskPlotError::MissingPlannedBoundary
            }
            _ => {
                changed.mask.show_output.gear_port_id = "missing-show".into();
                MaskPlotError::MissingPlannedBoundary
            }
        };
        assert_eq!(
            PlannedMaskPlot::admit(&changed.mask, &changed.plan),
            Err(expected),
            "mutation {mutation}"
        );
        let mut tampered = sealed.clone();
        tampered.planned_mask = changed;
        assert_eq!(
            tampered.verify_seal(),
            Err(LocalOwnerMaskRouteError::InvalidMaskPlan),
            "mutation {mutation}"
        );
    }
    // Plan/Mask refusal still precedes the later host-fragment mismatch.
    let mut wrong_host = sealed;
    wrong_host.owner_offer.host_id = "host/other".into();
    assert_eq!(
        wrong_host.verify_seal(),
        Err(LocalOwnerMaskRouteError::RemoteLineRequired)
    );
    wrong_host.planned_mask.mask.face_input.gear_id = "missing-face-gear".into();
    assert_eq!(
        wrong_host.verify_seal(),
        Err(LocalOwnerMaskRouteError::InvalidMaskPlan)
    );
}
