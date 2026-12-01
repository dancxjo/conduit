use super::*;
use crate::spoken_face_mask::{ReaderCommand, SpokenFaceSession};
use conduit_face::{Face, FaceBasis, FaceContributionBasis, FacePropertyValue};

#[path = "../../../../../semantics/face/tests/common/mod.rs"]
mod mask_fixture;

#[test]
fn ambient_clock_and_wallpaper_refresh_silently() {
    let zone = "America/Los_Angeles";
    let mut home = PreparedAmbientHomeObservation::prepare(
        zone,
        "127.0.0.1:80".parse().unwrap(),
        fixture_deck(),
    )
    .unwrap();
    let mut clock = PreparedAmbientClockWire::prepare(zone, "Weather unavailable").unwrap();
    let faces = conduit_semantic_catalog::PreparedAmbientFaces::prepare().unwrap();
    let basis = FaceContributionBasis {
        checked_plot_id: "checked/test-ambient".into(),
        plan_id: "plan/test-ambient".into(),
        active_play_id: "play/test-ambient".into(),
        required_interaction_context: None,
    };
    let mut observe = |revision, now| {
        let sample = clock.encode(now).unwrap();
        home.clock_bytes[..sample.len()].copy_from_slice(sample);
        let bytes = home.compose(sample.len()).unwrap();
        let fragment = faces
            .home_canonical_observation(basis.clone(), bytes)
            .unwrap();
        Face::new_with_semantics(
            revision,
            FaceBasis {
                body_id: None,
                wake_id: None,
                source_document_id: Some("source/test-ambient".into()),
                checked_plot_id: Some(basis.checked_plot_id.clone()),
                expanded_plot_id: Some("expanded/test-ambient".into()),
                plan_id: Some(basis.plan_id.clone()),
                active_play_id: Some(basis.active_play_id.clone()),
                sign_ids: Vec::new(),
            },
            fragment.subjects,
            fragment.relationships,
            fragment.properties,
            fragment.text,
            fragment.actions,
            fragment.disclosures,
        )
        .and_then(|face| face.with_composition(fragment.composition))
        .unwrap()
    };
    let initial = observe(1, 100_000);
    let show = mask_fixture::available_mask_show(&initial);
    let mut reader = SpokenFaceSession::new(initial.clone(), show.clone()).unwrap();
    reader
        .command(&initial, &show, ReaderCommand::ReadAll, 1)
        .unwrap();
    let original = reader.take_text_readout().unwrap().unwrap().clauses;
    let wallpaper = |face: &Face| {
        face.properties
            .iter()
            .find_map(|property| match &property.value {
                FacePropertyValue::Content(bytes) => Some(bytes.clone()),
                _ => None,
            })
            .expect("Ambient Face must retain its wallpaper resource")
    };
    let original_wallpaper = wallpaper(&initial);
    for (revision, time) in [(2, 160_000), (3, 400_000)] {
        let updated = observe(revision, time);
        assert_eq!(initial.subjects, updated.subjects);
        assert_eq!(wallpaper(&updated) == original_wallpaper, revision == 2);
        let show = mask_fixture::available_mask_show(&updated);
        reader
            .refresh_silently(updated.clone(), show.clone())
            .unwrap();
        assert!(reader.next_segment().unwrap().is_none());
        assert!(reader.take_text_readout().unwrap().is_none());
        reader
            .command(&updated, &show, ReaderCommand::ReadAll, revision)
            .unwrap();
        let readout = reader.take_text_readout().unwrap().unwrap().clauses;
        assert_ne!(readout, original);
        let readout = readout.join(" ");
        assert!(readout.contains(zone));
        let time = updated
            .properties
            .iter()
            .find_map(|property| match &property.value {
                FacePropertyValue::Text(time) if property.name == "local-time" => Some(time),
                _ => None,
            })
            .expect("Ambient Face must retain its local time");
        assert!(readout.contains(time));
    }
}
