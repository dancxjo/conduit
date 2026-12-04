//! Complete Face and contribution-basis parity through the private ordinal wire.
//! These are codec/constructor tests, not delivery or physical Show evidence.
use super::*;
use conduit_core::{
    CheckedValueContract, QUANTITY_ENCODED_LEN, QUANTITY_INFO_ID, Quantity, SignId, Unit, kind_id,
};
use conduit_face::{
    FaceAction, FaceActionArgument, FaceActionAvailability, FaceCompositionKind,
    FaceCompositionRelation, FaceDisclosure, FaceDisclosureLevel, FaceProperty, FacePropertyValue,
    FaceRelationship, FaceRelationshipKind, FaceTemporalFact, FaceTemporalRole, FaceText,
    TemporalInstant, TemporalReference, TemporalScale,
};

fn rich_command() -> Command {
    let Command::PatchbayPublish {
        slot,
        body,
        mut basis,
        face,
        ..
    } = fixture()
    else {
        unreachable!()
    };
    let mut face_basis = face.basis;
    let sign = SignId::from("sign/ordinal-face/observation");
    face_basis.sign_ids.push(sign.clone());
    let root = face.subjects[0].identity.clone();
    let detail = "subject/ordinal-face/detail";
    let mut subjects = face.subjects;
    subjects.push(FaceSubject {
        identity: detail.into(),
        role: FaceRole::Semantic(kind_id("test/physical-reading@1")),
        name: "Physical reading".into(),
    });
    let contract = CheckedValueContract::new(
        kind_id(QUANTITY_INFO_ID),
        QUANTITY_ENCODED_LEN as u32,
        vec![],
    )
    .unwrap();
    let properties = vec![
        FaceProperty {
            subject: detail.into(),
            name: "quantity".into(),
            value: FacePropertyValue::TypedValue {
                contract: contract.clone(),
                bytes: Quantity::new(21, Unit::Celsius).encode().to_vec(),
            },
        },
        FaceProperty {
            subject: root.clone(),
            name: "contract".into(),
            value: FacePropertyValue::ValueContract(contract.clone()),
        },
    ];
    let actions = [
        FaceActionAvailability::Available,
        FaceActionAvailability::Unavailable {
            reason_code: "test/unavailable".into(),
            explanation: "No current route".into(),
        },
        FaceActionAvailability::Refused {
            reason_code: "test/refused".into(),
            explanation: "Owner refused".into(),
        },
    ]
    .into_iter()
    .enumerate()
    .map(|(i, availability)| FaceAction {
        identity: alloc::format!("action/ordinal-face/{i}"),
        intent: "test/set-quantity@1".into(),
        target: detail.into(),
        name: "Set quantity".into(),
        arguments: vec![FaceActionArgument {
            name: "reading".into(),
            value_name: "Reading".into(),
            contract: contract.clone(),
        }],
        disclosure: FaceDisclosureLevel::CurrentAction,
        availability,
    })
    .collect();
    let reference = TemporalReference {
        identity: "reference/ordinal-face".into(),
        instant: TemporalInstant {
            ticks: 1000,
            scale: TemporalScale::Milliseconds,
            clock_basis: "clock/ordinal-face".into(),
            resolution_ticks: 1,
            uncertainty_ticks: 1,
        },
    };
    let mut instant = reference.instant.clone();
    instant.ticks = 900;
    let fact = FaceTemporalFact::new(
        detail.into(),
        FaceTemporalRole::Observation,
        Some(sign),
        instant,
        &reference,
    )
    .unwrap();
    let rich = Face::new_with_semantics_and_temporal(
        17,
        face_basis,
        subjects,
        vec![FaceRelationship {
            source: root.clone(),
            target: detail.into(),
            kind: FaceRelationshipKind::Semantic(kind_id("test/describes@1")),
        }],
        properties,
        vec![FaceText {
            subject: detail.into(),
            text: "Quoted \"reading\"\nnext line".into(),
        }],
        actions,
        vec![FaceDisclosure {
            subject: detail.into(),
            level: FaceDisclosureLevel::ExactProvenance,
        }],
        vec![reference],
        vec![fact],
    )
    .unwrap()
    .with_composition(vec![
        FaceCompositionRelation::new(
            "composition/ordinal-face/group".into(),
            FaceCompositionKind::Group,
            root.clone(),
            detail.into(),
        )
        .unwrap(),
        FaceCompositionRelation::new(
            "composition/ordinal-face/semantic".into(),
            FaceCompositionKind::semantic("test/rhetoric@1".into()).unwrap(),
            detail.into(),
            root,
        )
        .unwrap(),
    ])
    .unwrap();
    basis.required_interaction_context = Some(rich.interaction_context.identity.clone());
    let show = mask_fixture::available_mask_show(&rich);
    Command::PatchbayPublish {
        slot,
        body,
        basis,
        face: rich,
        show,
    }
}
fn value_of(command: &Command) -> ciborium::Value {
    let encoded = encode_command(command).unwrap();
    assert!(encoded.starts_with(MAGIC));
    ciborium::de::from_reader(&encoded[MAGIC.len()..]).unwrap()
}
fn ordinal_mut(value: &mut ciborium::Value, ordinal: u64) -> &mut ciborium::Value {
    &mut value
        .as_map_mut()
        .unwrap()
        .iter_mut()
        .find(|(key, _)| {
            key.as_integer()
                .is_some_and(|n| u64::try_from(n) == Ok(ordinal))
        })
        .unwrap()
        .1
}
fn reencode(value: &ciborium::Value) -> Vec<u8> {
    let mut bytes = MAGIC.to_vec();
    ciborium::ser::into_writer(value, &mut bytes).unwrap();
    bytes
}
#[test]
fn complete_face_basis_and_acknowledged_show_preserve_typed_and_public_json_values() {
    let command = rich_command();
    let Command::PatchbayPublish {
        face, show, basis, ..
    } = &command
    else {
        unreachable!()
    };
    face.validate().unwrap();
    show.validate(face).unwrap();
    let public = serde_json::to_vec(&command).unwrap();
    let decoded = Workspace::new()
        .unwrap()
        .decode_command(&encode_command(&command).unwrap())
        .unwrap();
    let Command::PatchbayPublish {
        face: actual,
        show: actual_show,
        basis: actual_basis,
        ..
    } = &decoded
    else {
        unreachable!()
    };
    assert_eq!(actual, face);
    assert_eq!(actual_basis, basis);
    assert_eq!(actual_show, show);
    actual.validate().unwrap();
    actual_show.validate(actual).unwrap();
    assert_eq!(serde_json::to_vec(&decoded).unwrap(), public);
    // The custom rhetorical serializer order differs from its Rust field
    // declaration. Full typed equality above includes both semantic and unit
    // composition variants, all temporal facts and every physical contract.
    assert_eq!(actual.composition.len(), 2);
    assert_eq!(actual.temporal_facts.len(), 1);
    assert!(matches!(
        actual.actions[1].availability,
        FaceActionAvailability::Unavailable { .. }
    ));
    assert!(matches!(
        actual.actions[2].availability,
        FaceActionAvailability::Refused { .. }
    ));
}
#[test]
fn text_and_numeric_duplicates_cannot_replace_face_or_contribution_basis_fields() {
    let command = rich_command();
    for (container, ordinal, name) in [("face", 0, "identity"), ("basis", 0, "checked_plot_id")] {
        let mut value = value_of(&command);
        let record = field_mut(&mut value, container);
        let original = ordinal_mut(record, ordinal).clone();
        record
            .as_map_mut()
            .unwrap()
            .push((ciborium::Value::Text(name.into()), original));
        let bytes = reencode(&value);
        assert_eq!(super::super::preflight(&bytes), Ok(()));
        assert_eq!(
            Workspace::new().unwrap().decode_command(&bytes).err(),
            Some(Refusal::Malformed)
        );
    }
}
#[test]
fn ordinal_rhetorical_wire_keeps_the_existing_checked_constructor_refusals() {
    let command = rich_command();
    let mut value = value_of(&command);
    // Face composition is field6. Rhetorical relation serialization declares
    // identity/source/target/kind, so kind is field3 despite Rust member order.
    let composition = ordinal_mut(field_mut(&mut value, "face"), 6);
    let relation = &mut composition.as_array_mut().unwrap()[1];
    *ordinal_mut(relation, 3) = ciborium::Value::Map(vec![(
        ciborium::Value::Integer(7u64.into()),
        ciborium::Value::Text("".into()),
    )]);
    let bytes = reencode(&value);
    assert_eq!(super::super::preflight(&bytes), Ok(()));
    assert_eq!(
        Workspace::new().unwrap().decode_command(&bytes).err(),
        Some(Refusal::Malformed)
    );
    let Command::PatchbayPublish { face, .. } = &command else {
        unreachable!()
    };
    let mut json = serde_json::to_value(face).unwrap();
    json["composition"][1]["kind"] = serde_json::json!({"Semantic":""});
    assert!(serde_json::from_value::<Face>(json).is_err());
}
