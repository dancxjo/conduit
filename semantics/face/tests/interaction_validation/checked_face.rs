//! The checked owner reuses canonical Show validation, including refusal order.
use super::*;

#[test]
fn existing_face_ownership_moves_without_copying_or_exposing_mutability() {
    let (face, show) = basis();
    let subjects = face.subjects.as_ptr();
    let text = face.text.as_ptr();
    let checked = CheckedFace::validate_existing(face).unwrap();
    assert_eq!(checked.as_face().subjects.as_ptr(), subjects);
    assert_eq!(checked.as_face().text.as_ptr(), text);
    assert_eq!(
        checked.validate_show(&show),
        show.validate(checked.as_face())
    );
    let face = checked.into_face();
    assert_eq!(face.subjects.as_ptr(), subjects);
    assert_eq!(face.text.as_ptr(), text);
}

#[test]
fn existing_invalid_content_is_refused_before_provenance_can_be_retained() {
    let (face, _) = basis();
    for mutation in 0..4 {
        let mut invalid = face.clone();
        match mutation {
            0 => invalid.text[0].text.push('x'),
            1 => invalid.actions[0].arguments[0].contract.maximum_bytes += 1,
            2 => invalid.identity = serde_json::from_str("\"forged\"").unwrap(),
            _ => invalid.subjects.clear(),
        }
        let expected = invalid.validate().unwrap_err();
        assert_eq!(
            CheckedFace::validate_existing(invalid).unwrap_err(),
            expected
        );
    }
}

#[test]
fn checked_and_raw_show_validation_match_across_every_existing_boundary() {
    let (face, show) = basis();
    let checked = CheckedFace::validate_existing(face).unwrap();
    for mutation in 0..22 {
        let mut wrong = show.clone();
        match mutation {
            0 => wrong.show_id = serde_json::from_str("\"show/forged\"").unwrap(),
            1 => wrong.mask_plot.checked_plot_id = "checked/wrong".into(),
            2 => wrong.face_plot = None,
            3 => wrong.face_plan_id = Some("plan/wrong".into()),
            4 => wrong.face_id = serde_json::from_str("\"face/wrong\"").unwrap(),
            5 => wrong.face_revision += 1,
            6 => wrong.planned_mask.plan.plan_id = "plan/wrong".into(),
            7 => wrong.show.face_id = serde_json::from_str("\"face/wrong\"").unwrap(),
            8 => wrong.show.face_revision += 1,
            9 => wrong.show.plan_id = "plan/wrong".into(),
            10 => wrong.show.active_play_id = "play/wrong".into(),
            11 => wrong.show.play_sequence += 1,
            12 => wrong.show.placement_id = "placement/wrong".into(),
            13 => wrong.show.front_subject = "subject/wrong".into(),
            14 => wrong.show.presenter_capability_id = "capability/wrong".into(),
            15 => wrong.show.presenter_implementation_id = "implementation/wrong".into(),
            16 => wrong.show.presenter_artifact_id = "artifact/wrong".into(),
            17 => wrong.show.host_id = "host/wrong".into(),
            18 => wrong.show.boot_id = "boot/wrong".into(),
            19 => wrong.show.offer_generation.0 += 1,
            20 => wrong.show.target_subject = "target/wrong".into(),
            _ => wrong.show.signs.clear(),
        }
        let raw = wrong.validate(checked.as_face());
        assert!(raw.is_err(), "mutation {mutation} must exercise a refusal");
        assert_eq!(checked.validate_show(&wrong), raw, "mutation {mutation}");
    }
    for lifecycle in [
        ManifestationLifecycle::Closed,
        ManifestationLifecycle::Replaced,
    ] {
        let ended = show.transition(lifecycle, "sign/ended".into()).unwrap();
        assert_eq!(
            checked.validate_show(&ended),
            ended.validate(checked.as_face())
        );
    }
    let failed = show
        .fail(ManifestationFailure::DeliveryFailed, "sign/failed".into())
        .unwrap();
    assert_eq!(
        checked.validate_show(&failed),
        failed.validate(checked.as_face())
    );
}
