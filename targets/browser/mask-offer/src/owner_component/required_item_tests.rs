//! Actual Todo projector plus checked Source/Plan; no installed owner effect claim.
use super::*;
use conduit_core::*;
use conduit_face::*;
#[path = "../../../../../plots/todo/face/tests/common/face.rs"]
mod todo;

fn owner_host() -> HostAdvertisement {
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from("browser/required-item"),
        boot_id: BootId::from("boot/required-item"),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("browser/required-item"),
        bases: vec![],
        resources: vec![resource_offer("browser/face", FACE_RESOURCE_CLASS, 1)],
        planner_capabilities: vec![],
        capabilities: vec![owner_component_offer().unwrap()],
    }
}

#[test]
fn required_item_roots_bind_the_real_todo_slot_and_exact_back_in_both_looks() {
    let host = owner_host();
    let face = todo::face(1, 1, true);
    let unchanged = face.clone();
    let mut plans = Vec::new();
    for look in [ComponentMaskLook::Compact, ComponentMaskLook::Spacious] {
        let (planned, configuration) = crate::planned_mask_configuration(
            &host,
            TODO_COMPONENT_MASK_SOURCE,
            todo_component_mask_root(look, TodoComponentRecipe::RequiredItem),
            Some(crate::OwnerCarrierForeLimits {
                face_bytes: 60 * 1024,
                show_bytes: 60 * 1024,
            }),
        )
        .unwrap();
        let configuration = configuration.unwrap();
        assert_eq!(
            crate::configured_mask_configuration(&host, &planned).unwrap(),
            Some(configuration.clone())
        );
        let recipe = conduit_core::StructuredInfoValue::from_canonical_bytes(
            configuration.recipe.canonical_value(),
        )
        .unwrap();
        let prepared = prepare_component_recipe(recipe.clone(), &face).unwrap();
        let item = face
            .subjects
            .iter()
            .position(|subject| subject.identity == "todo/item/task-1")
            .unwrap();
        assert_eq!(prepared.subject_regions[item], Some(0));
        assert_eq!(prepared.reading, plan_face_utterances(&face).unwrap());
        assert_eq!(face, unchanged);
        assert_eq!(
            planned.show_placement().artifact_id,
            owner_component_offer().unwrap().implementation.artifact_id
        );
        // The one-way Source action disappears in the completed projection.
        // Its required contract must refuse; the enclosing renderer separately
        // exposes its declared generic-reading fallback, never a forged slot.
        assert_eq!(
            prepare_component_recipe(recipe, &todo::face(0, 1, true)).err(),
            Some(ComponentRecipeRefusal::SlotAction)
        );
        plans.push(planned.plan.plan_id);
    }
    assert_ne!(plans[0], plans[1]);
    assert!(crate::planned_mask(
        &host,
        TODO_COMPONENT_MASK_SOURCE,
        "todo-mask-required-item-unknown"
    )
    .is_err());
}

#[test]
fn required_pair_keeps_distinct_actions_on_one_current_face_and_show() {
    let host = owner_host();
    let face = todo::face(3, 3, true);
    for look in [
        ComponentMaskLook::Compact,
        ComponentMaskLook::Spacious,
        ComponentMaskLook::CompactEditorial,
        ComponentMaskLook::SpaciousPhosphor,
    ] {
        let root = todo_component_mask_root(look, TodoComponentRecipe::RequiredPair);
        let (planned, configuration) = crate::planned_mask_configuration(
            &host,
            TODO_COMPONENT_MASK_SOURCE,
            root,
            Some(crate::OwnerCarrierForeLimits {
                face_bytes: 60 * 1024,
                show_bytes: 60 * 1024,
            }),
        )
        .unwrap();
        assert_eq!(
            crate::configured_mask_configuration(&host, &planned).unwrap(),
            configuration
        );
        let recipe = StructuredInfoValue::from_canonical_bytes(
            configuration.unwrap().recipe.canonical_value(),
        )
        .unwrap();
        let prepared = prepare_component_recipe(recipe.clone(), &face).unwrap();
        use conduit_plot::rust_binding::{BoundedSequence, NativeRustBinding};
        let first = prepared.recipe.regions().iter().next().unwrap();
        let duplicate =
            ComponentRegionInfo::new(0, "duplicate".into(), 1, first.selector().clone()).unwrap();
        let overlapping = ComponentRecipeInfo::new(
            12,
            "test/duplicate-pair@1".into(),
            1,
            720,
            BoundedSequence::try_from_iter([first.clone(), duplicate]).unwrap(),
            1,
        )
        .unwrap()
        .into_structured()
        .unwrap();
        assert_eq!(
            prepare_component_recipe(overlapping, &face).err(),
            Some(ComponentRecipeRefusal::OverlappingSlots)
        );
        let terminal = planned.show_placement();
        let play = bind_active_play(
            &planned.plan.plan_id,
            &terminal.host_id,
            &terminal.boot_id,
            1,
        );
        let show = MaskShow::prepared(
            &planned,
            &face,
            play,
            face.subjects[0].identity.clone(),
            "browser/owner".into(),
            "sign/pair/prepared".into(),
        )
        .unwrap()
        .transition(
            ManifestationLifecycle::Available,
            "sign/pair/available".into(),
        )
        .unwrap();
        show.show
            .validate_against_mask_topology(&face, &planned.plan)
            .unwrap();
        assert_eq!(prepared.recipe.regions().len(), 2);
        for i in 1..=3 {
            let item = format!("todo/item/task-{i}");
            let index = face
                .subjects
                .iter()
                .position(|s| s.identity == item)
                .unwrap();
            assert_eq!(prepared.subject_regions[index], (i <= 2).then_some(i - 1));
            if i == 3 {
                continue;
            }
            let action = format!("todo.complete.task-{i}");
            let interaction =
                FaceInteraction::new(&face, &show, &action, &item, vec![], i as u64).unwrap();
            interaction.validate_against(&face, &show).unwrap();
            assert_eq!(interaction.face_revision, face.revision);
            assert_eq!(interaction.show_id, show.show_id.as_str());
            assert_eq!(interaction.action_id, action);
            assert_eq!(interaction.target, item);
            assert_eq!(
                FaceInteraction::new(
                    &face,
                    &show,
                    &action,
                    &format!("todo/item/task-{}", 3 - i),
                    vec![],
                    4
                ),
                Err(FaceInteractionRefusal::WrongTarget)
            );
        }
        assert_eq!(
            prepare_component_recipe(recipe.clone(), &todo::face(1, 1, true)).err(),
            Some(ComponentRecipeRefusal::MissingSlot)
        );
        assert_eq!(
            prepare_component_recipe(recipe, &todo::face(1, 2, true)).err(),
            Some(ComponentRecipeRefusal::SlotAction)
        );
    }
}

#[test]
fn registered_patchbay_recipe_places_each_source_gear_in_the_gear_region() {
    let face: Face = serde_json::from_str(include_str!(
        "../../../../../proof/conformance/face-waist/domain-derived/patchbay-face.json"
    ))
    .unwrap();
    let host = owner_host();
    let (planned, configuration) = crate::planned_mask_configuration(
        &host,
        PATCHBAY_COMPONENT_MASK_SOURCE,
        patchbay_component_mask_root(ComponentMaskLook::Compact),
        Some(crate::OwnerCarrierForeLimits {
            face_bytes: 60 * 1024,
            show_bytes: 60 * 1024,
        }),
    )
    .unwrap();
    assert_eq!(
        crate::configured_mask_configuration(&host, &planned).unwrap(),
        configuration
    );
    // This complete domain Face exceeds the browser carrier limit. Check only
    // semantic selection here, without pretending to acknowledge delivery.
    let recipe =
        StructuredInfoValue::from_canonical_bytes(configuration.unwrap().recipe.canonical_value())
            .unwrap();
    let prepared = prepare_component_recipe(recipe, &face).unwrap();
    let mut gears = 0;
    for (subject, region) in face.subjects.iter().zip(&prepared.subject_regions) {
        if subject.role == FaceRole::Gear {
            assert_eq!(*region, Some(0));
            gears += 1;
        } else {
            assert_ne!(*region, Some(0));
        }
    }
    assert_eq!(gears, 3);
}
