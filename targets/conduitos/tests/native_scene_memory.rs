#![cfg(feature = "native-compositor-core")]
//! Actual allocator controls for the closed Scene policy, including generated
//! provenance construction and row relocation rather than a formula mirror.
use conduit_face::*;
use conduitos::native_face_scene::NativeFaceScene;
#[path = "../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;
fn face(items: usize) -> Face {
    let subjects = (0..items)
        .map(|i| FaceSubject {
            identity: format!("subject/{i}"),
            role: FaceRole::Document,
            name: "A fairly long default document title with wrapping".repeat(2),
        })
        .collect();
    Face::new_with_semantics(
        1,
        FaceBasis {
            body_id: None,
            wake_id: None,
            source_document_id: None,
            checked_plot_id: None,
            expanded_plot_id: None,
            plan_id: None,
            active_play_id: None,
            sign_ids: vec![],
        },
        subjects,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![],
    )
    .unwrap()
}
#[test]
fn preparation_and_two_page_frames_fit_closed_policy_without_census_allocations() {
    for items in [1, 64, 1024] {
        let face = face(items);
        let (bound, census) = allocation_probe::observe(|| {
            NativeFaceScene::default_preparation_memory(&face, 640, 480)
        });
        let bound = bound.unwrap();
        assert_eq!((census.allocations, census.reallocations), (0, 0));
        // Face was funded by its caller and is moved into the Scene here.
        let (scene, observed) = allocation_probe::observe(|| {
            NativeFaceScene::prepare_with_input(face, 640, 480, false)
        });
        let scene = scene.unwrap();
        assert!(
            observed.peak_bytes <= bound.preparation_peak_bytes,
            "{items} {observed:?} {bound:?}"
        );
        let ((first, second), frames) =
            allocation_probe::observe(|| (scene.frame().unwrap(), scene.frame_at_page(0).unwrap()));
        assert!(
            frames.peak_bytes <= bound.frame_scratch_bytes,
            "{frames:?} {bound:?}"
        );
        drop((first, second));
    }
}

extern crate alloc;
#[path = "../src/native_face_scene/fixture.rs"]
#[allow(dead_code)] // Shared fixture also supplies provider helpers to renderer tests.
mod fixture;

fn rich_face() -> Face {
    use conduit_core::*;
    let identity = "i".repeat(MAX_FACE_ID_BYTES);
    let mut original = face(1);
    original.subjects[0] = FaceSubject {
        identity: identity.clone(),
        role: FaceRole::Semantic(kind_id(&format!("k/{}", "k".repeat(MAX_FACE_ID_BYTES - 2)))),
        name: "N".repeat(MAX_FACE_TEXT_BYTES),
    };
    let content = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([7; 32]),
        content_profile: kind_id(&"p".repeat(MAXIMUM_RESOURCE_REFERENCE_IDENTITY_BYTES)),
        access_class: ResourceClassId::from("a".repeat(MAXIMUM_RESOURCE_REFERENCE_IDENTITY_BYTES)),
        extent: ResourceExtent {
            bytes: MAXIMUM_REFERENCED_BYTES,
            items: Some(u64::MAX),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([8; 32]),
            expires_at: None,
        },
    };
    let family = QuantityFamilyDefinition::new(
        &"F".repeat(DEFINITION_NAME_BYTES),
        DimensionDefinition::DIMENSIONLESS,
        QuantityRoles::Linear,
    )
    .unwrap();
    let unit = Unit::from_definition(
        UnitDefinition::new(
            family,
            &"u".repeat(UNIT_MAX_SOURCE_BYTES),
            1,
            0,
            1,
            0,
            PrefixPolicy::NONE,
        )
        .unwrap(),
    );
    let mut properties = vec![
        FaceProperty {
            subject: identity.clone(),
            name: "escaped".into(),
            value: FacePropertyValue::Text("\0\n\t\"\\".repeat(MAX_FACE_TEXT_BYTES / 5)),
        },
        FaceProperty {
            subject: identity.clone(),
            name: "content".into(),
            value: FacePropertyValue::Content(content.encode().unwrap()),
        },
    ];
    for exponent in [-QUANTITY_MAX_EXPONENT, QUANTITY_MAX_EXPONENT] {
        properties.push(FaceProperty {
            subject: identity.clone(),
            name: format!("quantity/{exponent}"),
            value: FacePropertyValue::TypedValue {
                contract: CheckedValueContract::new(
                    kind_id(QUANTITY_INFO_ID),
                    QUANTITY_ENCODED_LEN as u32,
                    vec![],
                )
                .unwrap(),
                bytes: Quantity::from_decimal(-(10_i128.pow(38) - 1), exponent, unit)
                    .unwrap()
                    .encode()
                    .to_vec(),
            },
        });
    }
    let availability = [
        FaceActionAvailability::Available,
        FaceActionAvailability::Unavailable {
            reason_code: "r".repeat(MAX_FACE_ID_BYTES),
            explanation: "E".repeat(MAX_FACE_REASON_BYTES),
        },
        FaceActionAvailability::Refused {
            reason_code: "r".repeat(MAX_FACE_ID_BYTES),
            explanation: "E".repeat(MAX_FACE_REASON_BYTES),
        },
    ];
    let actions = availability
        .into_iter()
        .enumerate()
        .map(|(i, availability)| FaceAction {
            identity: format!("action/{i}"),
            intent: "test/noarg".into(),
            target: identity.clone(),
            name: "A".repeat(MAX_FACE_ID_BYTES),
            arguments: vec![],
            disclosure: FaceDisclosureLevel::CurrentAction,
            availability,
        })
        .collect();
    let reference = TemporalReference {
        identity: "t".repeat(MAX_FACE_ID_BYTES),
        instant: TemporalInstant {
            ticks: u64::MAX - 10_000,
            scale: TemporalScale::Nanoseconds,
            clock_basis: "c".repeat(MAX_FACE_ID_BYTES),
            resolution_ticks: 1,
            uncertainty_ticks: 10,
        },
    };
    let mut source = reference.instant.clone();
    source.ticks -= 100;
    let temporal_sign = SignId::from("s".repeat(MAX_FACE_ID_BYTES));
    original.basis.sign_ids.push(temporal_sign.clone());
    let fact = FaceTemporalFact::new(
        identity.clone(),
        FaceTemporalRole::Observation,
        Some(temporal_sign),
        source,
        &reference,
    )
    .unwrap();
    Face::new_with_semantics_and_temporal(
        1,
        original.basis,
        original.subjects,
        vec![],
        properties,
        vec![FaceText {
            subject: identity.clone(),
            text: "multiline\n".repeat(100),
        }],
        actions,
        vec![FaceDisclosure {
            subject: identity,
            level: FaceDisclosureLevel::ExactProvenance,
        }],
        vec![reference],
        vec![fact],
    )
    .unwrap()
}

#[test]
fn allowed_semantic_actions_quantity_content_temporal_and_details_fit_observed_peak() {
    let face = rich_face();
    let show = fixture::show(&face);
    let (bound, census) = allocation_probe::observe(|| {
        NativeFaceScene::default_preparation_memory(&face, 1920, 1080)
    });
    let bound = bound.unwrap();
    assert_eq!((census.allocations, census.reallocations), (0, 0));
    let (scene, observed) =
        allocation_probe::observe(|| NativeFaceScene::prepare_with_input(face, 1920, 1080, true));
    let mut scene = scene.unwrap();
    assert!(
        observed.peak_bytes <= bound.preparation_peak_bytes,
        "{observed:?} {bound:?}"
    );
    let notice = "n".repeat(96);
    let ((first, second), frames) = allocation_probe::observe(|| {
        scene.set_local_notice(&notice).unwrap();
        scene
            .key(
                conduit_human::KeyEvent::new(
                    59,
                    conduit_human::KeyTransition::Pressed,
                    conduit_human::KeyModifiers::NONE,
                )
                .unwrap(),
                &show,
                1,
            )
            .unwrap();
        assert!(scene.showing_details());
        (scene.frame().unwrap(), scene.frame_at_page(0).unwrap())
    });
    assert!(
        frames.peak_bytes <= bound.frame_scratch_bytes + 96,
        "{frames:?} {bound:?}"
    );
    drop((first, second));
}

#[test]
fn picture_frame_structure_preparation_and_interaction_fit_the_admission() {
    use conduit_core::{CheckedValueContract, ValueConstraint};

    let original: Face = serde_json::from_str(include_str!(
        "../../../proof/conformance/face-waist/domain-derived/patchbay-face.json"
    ))
    .unwrap();
    let mut actions = original.actions;
    let gear = original
        .subjects
        .iter()
        .find(|subject| subject.role == FaceRole::Gear)
        .unwrap()
        .identity
        .clone();
    let mut argument =
        FaceActionArgument::text("subject".into(), "Subject".into(), 1, 256).unwrap();
    let mut constraints = argument.contract.constraints;
    constraints.push(ValueConstraint::CanonicalMembership {
        members: vec![gear.as_bytes().to_vec()],
        negated: false,
    });
    argument.contract =
        CheckedValueContract::new(argument.contract.value_kind, 256, constraints).unwrap();
    actions.push(FaceAction {
        identity: "patchbay.edit".into(),
        intent: "patchbay/edit-subject@1".into(),
        target: gear.clone(),
        name: "Edit a subject".into(),
        arguments: vec![argument],
        disclosure: FaceDisclosureLevel::CurrentAction,
        availability: FaceActionAvailability::Available,
    });
    let face = Face::new_with_semantics(
        original.revision,
        original.basis,
        original.subjects,
        original.relationships,
        original.properties,
        original.text,
        actions,
        original.disclosures,
    )
    .unwrap();
    let wire = serde_json::to_vec(&face).unwrap();
    let (shape, preparse) = allocation_probe::observe(|| {
        conduit_face::json_model_preflight::native_face_json_shape(&wire)
    });
    assert_eq!((preparse.allocations, preparse.reallocations), (0, 0));
    let decoded_bound =
        conduit_face::json_model_preflight::face_model_preparation_bytes(shape.unwrap()).unwrap();
    let (decoded, allocation) =
        allocation_probe::observe(|| serde_json::from_slice::<Face>(&wire).unwrap());
    assert_eq!(decoded, face);
    assert!(allocation.peak_bytes <= decoded_bound);

    let look = picture_frame_expression().unwrap();
    let (memory, census) = allocation_probe::observe(|| {
        NativeFaceScene::picture_frame_preparation_memory(&face, 1024, 600, true)
    });
    assert_eq!((census.allocations, census.reallocations), (0, 0));
    let memory = memory.unwrap();
    let (scene, preparation) = allocation_probe::observe(|| {
        NativeFaceScene::prepare_picture_frame(face, 1024, 600, true, &look, None)
    });
    let mut scene = scene.unwrap();
    assert!(preparation.peak_bytes <= memory.preparation_peak_bytes);
    let (face_id, revision) = (scene.face().identity.clone(), scene.face().revision);
    let (_, input) = allocation_probe::observe(|| {
        scene.show_diagram(true);
        assert!(scene.diagram_refusal().is_none());
        scene.frame().unwrap();
        scene.inspect_subject(&face_id, revision, &gear).unwrap();
        scene.frame().unwrap();
    });
    assert!(input.peak_bytes <= memory.frame_scratch_bytes);
    assert_eq!(
        scene.graph_navigation().unwrap().1.focus.as_deref(),
        Some(gear.as_str())
    );
    assert_eq!(scene.face().identity, face_id);
}
