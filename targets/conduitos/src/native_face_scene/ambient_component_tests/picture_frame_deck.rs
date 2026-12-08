use super::*;

#[test]
fn picture_frame_controls_keep_their_last_page_across_observation_changes() {
    let mut face = picture_fixture();
    let extras = ["a-field", "ambient/test/unmatched"];
    face.subjects
        .retain(|subject| !extras.contains(&subject.identity.as_str()));
    face.relationships
        .retain(|relation| !extras.contains(&relation.target.as_str()));
    face.text
        .retain(|text| !extras.contains(&text.subject.as_str()));
    face.actions
        .retain(|action| !extras.contains(&action.target.as_str()));
    for (identity, name, role) in [
        ("fixture/home", "Home", FaceRole::Document),
        ("fixture/wallpaper", "Wallpaper", FaceRole::Document),
        (
            "fixture/provenance",
            "Contribution provenance",
            FaceRole::Plot,
        ),
    ] {
        face.subjects.push(FaceSubject {
            identity: identity.into(),
            name: name.into(),
            role,
        });
    }
    for (source, target) in [
        ("fixture/home", "fixture/wallpaper"),
        ("fixture/home", CLOCK),
        ("fixture/wallpaper", IMAGE),
    ] {
        face.relationships.push(FaceRelationship {
            source: source.into(),
            target: target.into(),
            kind: FaceRelationshipKind::Contains,
        });
    }
    face.relationships.push(FaceRelationship {
        source: "fixture/provenance".into(),
        target: IMAGE.into(),
        kind: FaceRelationshipKind::Describes,
    });
    let before = refresh(face)
        .with_composition(vec![
            FaceCompositionRelation::new(
                "fixture/home-wallpaper".into(),
                FaceCompositionKind::Subordinate,
                "fixture/wallpaper".into(),
                "fixture/home".into(),
            )
            .unwrap(),
            FaceCompositionRelation::new(
                "fixture/home-clock".into(),
                FaceCompositionKind::Associate,
                CLOCK.into(),
                "fixture/home".into(),
            )
            .unwrap(),
        ])
        .unwrap();
    let expression = picture_frame_expression().unwrap();
    let prepare = |face| {
        NativeFaceScene::prepare_picture_frame(face, 1024, 600, true, &expression, None).unwrap()
    };
    let mut scene = prepare(before.clone());
    let last = scene.pages() - 1;
    assert_eq!(last, 2);
    assert!(
        scene
            .primary
            .iter()
            .all(|row| row.text != "Home" && row.text != "Contribution provenance")
    );
    for label in ["Home", "Contribution provenance"] {
        assert!(scene.details.iter().any(|row| row.text.contains(label)));
    }
    assert!(
        scene
            .primary
            .iter()
            .any(|row| row.page == 1 && row.text == "Weather")
    );
    assert!(
        scene
            .primary
            .iter()
            .all(|row| !row.text.contains("photographer and license"))
    );
    assert!(
        scene
            .details
            .iter()
            .any(|row| row.text.contains("photographer and license"))
    );
    assert!(
        scene
            .primary
            .iter()
            .any(|row| row.page == last && row.control.is_some())
    );
    assert!(
        scene
            .primary
            .iter()
            .filter(|row| row.control.is_some())
            .all(|row| row.page == last)
    );
    for _ in 0..last {
        scene.turn_page(true);
    }
    let position = scene.reading_position().unwrap();
    let composition = before.composition.clone();
    let mut updated = before;
    updated.revision += 1;
    updated
        .properties
        .iter_mut()
        .find(|property| property.name == "local-time")
        .unwrap()
        .value = FacePropertyValue::Text("19:46:00".into());
    let mut replacement = prepare(refresh(updated).with_composition(composition).unwrap());
    assert!(replacement.restore_reading_position(position));
    assert_eq!(replacement.page(), replacement.pages() - 1);
}
