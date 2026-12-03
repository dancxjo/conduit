//! One semantic encounter with a photo on a Host that supplies only reading.
use crate::test_fixtures::*;
use crate::{ambient_clock_subject_refs, PreparedAmbientFaces};
use alloc::vec;
use conduit_face::{
    render_linear_navigation, FaceAspect, FaceCursor, FaceDepth, FaceNavigation, FacePlace,
    FaceProjection, NavigationAspect, NavigationOperation, NavigationPlace, NavigationState,
    ProjectionItem, ProjectionMembership,
};

#[test]
fn the_linear_reader_can_disclose_photo_provenance_and_return_to_home() {
    let prepared = PreparedAmbientFaces::prepare().unwrap();
    let photo = observed_wallpaper(&prepared, "available", 301_000);
    let civil = clock(&prepared, "fresh", 150, 150);
    let home = face(prepared.home(basis(), &photo, &civil).unwrap());
    let refs = ambient_clock_subject_refs(&basis(), &basis()).unwrap();
    let place = FacePlace::Body;
    let aspect = FaceAspect::Structure;
    let navigation = FaceNavigation::new(
        &home,
        vec![NavigationPlace {
            place,
            root_subject: home.subjects[0].identity.clone(),
            name: home.subjects[0].name.clone(),
            aspects: vec![NavigationAspect {
                aspect,
                focusable_subjects: vec![refs.image.clone(), refs.clock.clone()],
            }],
        }],
        vec![],
    )
    .unwrap();
    let mut members = vec![];
    let mut add = |item, depth| {
        members.push(ProjectionMembership {
            item,
            depth,
            place,
            aspect,
        });
    };
    add(
        ProjectionItem::Subject(refs.image.clone()),
        FaceDepth::Primary,
    );
    add(ProjectionItem::Subject(refs.clock), FaceDepth::Primary);
    for (index, property) in home.properties.iter().enumerate() {
        if property.subject == refs.image {
            add(
                ProjectionItem::Property(index.try_into().unwrap()),
                FaceDepth::Exact,
            );
        }
    }
    let projection = FaceProjection::new(&home, &navigation, members).unwrap();
    let cursor = FaceCursor {
        face: home.identity.clone(),
        navigation: navigation.identity.clone(),
        revision: home.revision,
        place,
        aspect,
        focus: None,
        depth: FaceDepth::Primary,
    };
    let mut state = NavigationState::new(&navigation, cursor, 1).unwrap();
    let read = |cursor: &FaceCursor| {
        render_linear_navigation(&home, &navigation, &projection, cursor).unwrap()
    };
    let overview = read(state.cursor());
    let overview_text = overview.lines.join("\n");
    assert!(overview_text.contains("Mountain light"));
    assert!(overview_text.contains("Date and time"));
    assert!(!overview_text.contains("Example collection"));

    let inspect = NavigationOperation::FocusAndDisclose(refs.image.clone(), FaceDepth::Exact);
    let stale = state.navigate(&home, &navigation, home.revision - 1, inspect.clone());
    assert_eq!(stale, Err(conduit_face::NavigationRefusal::StaleFace));
    assert_eq!(read(state.cursor()), overview);
    state
        .navigate(&home, &navigation, home.revision, inspect)
        .unwrap();
    let detail = read(state.cursor());
    assert_eq!(detail.face_id, overview.face_id);
    let detail_text = detail.lines.join("\n");
    assert!(detail_text.contains("Example collection"));
    assert!(detail_text.contains("Example photographer"));
    assert!(detail_text.contains("CC BY-SA 4.0"));
    assert!(detail_text.contains("content:profile="));
    assert!(home.actions.is_empty());
    assert!(!detail.lines.iter().any(|line| line.starts_with("ACTION ")));
    state
        .navigate(&home, &navigation, home.revision, NavigationOperation::Back)
        .unwrap();
    assert_eq!(read(state.cursor()), overview);
}
