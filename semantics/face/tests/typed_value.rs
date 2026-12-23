//! Canonical typed values retain exact meaning across Face identity and two Masks.
use conduit_core::{
    kind_id, BoundedResourceRef, CheckedValueContract, Quantity, ResourceClassId, ResourceExtent,
    ResourceLifetime, ResourceSemanticIdentity, ResourceVersionIdentity, Unit, ValueConstraint,
    QUANTITY_ENCODED_LEN, QUANTITY_INFO_ID, TEMPERATURE_INFO_ID,
};
use conduit_face::{
    display_typed_value, plan_face_utterances, render_linear_face, spoken_typed_value, Face,
    FaceBasis, FaceError, FaceProperty, FacePropertyValue, FaceRole, FaceSubject,
    MAX_FACE_VALUE_BYTES,
};
fn contract(kind: &str, maximum: u32) -> CheckedValueContract {
    CheckedValueContract::new(kind_id(kind), maximum, vec![]).unwrap()
}
fn quantity(coefficient: i128, exponent: i16) -> FacePropertyValue {
    FacePropertyValue::TypedValue {
        contract: contract(QUANTITY_INFO_ID, QUANTITY_ENCODED_LEN as u32),
        bytes: Quantity::from_decimal(coefficient, exponent, Unit::Celsius)
            .unwrap()
            .encode()
            .to_vec(),
    }
}
fn face(value: FacePropertyValue) -> Result<Face, FaceError> {
    Face::new_with_semantics(
        7,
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
        vec![FaceSubject {
            identity: "temperature".into(),
            role: FaceRole::Info,
            name: "Temperature".into(),
        }],
        vec![],
        vec![FaceProperty {
            subject: "temperature".into(),
            name: "value".into(),
            value,
        }],
        vec![],
        vec![],
        vec![],
    )
}
#[test]
fn inline_values_admit_only_finite_contracts_and_matching_canonical_bytes() {
    let encoded = Quantity::from_decimal(225, -1, Unit::Celsius)
        .unwrap()
        .encode()
        .to_vec();
    for maximum in [0, MAX_FACE_VALUE_BYTES + 1] {
        assert_eq!(
            face(FacePropertyValue::TypedValue {
                contract: contract(QUANTITY_INFO_ID, maximum),
                bytes: encoded.clone()
            }),
            Err(FaceError::InvalidContent)
        );
    }
    assert!(face(FacePropertyValue::TypedValue {
        contract: contract(QUANTITY_INFO_ID, MAX_FACE_VALUE_BYTES),
        bytes: encoded.clone()
    })
    .is_ok());
    assert_eq!(
        face(FacePropertyValue::TypedValue {
            contract: contract(QUANTITY_INFO_ID, QUANTITY_ENCODED_LEN as u32 - 1),
            bytes: encoded.clone()
        }),
        Err(FaceError::InvalidContent)
    );
    let mut trailing = encoded.clone();
    trailing.push(0);
    assert_eq!(
        face(FacePropertyValue::TypedValue {
            contract: contract(QUANTITY_INFO_ID, QUANTITY_ENCODED_LEN as u32 + 1),
            bytes: trailing
        }),
        Err(FaceError::InvalidContent)
    );
    let mut malformed = encoded;
    malformed[0] = 255;
    assert_eq!(
        face(FacePropertyValue::TypedValue {
            contract: contract(QUANTITY_INFO_ID, QUANTITY_ENCODED_LEN as u32),
            bytes: malformed
        }),
        Err(FaceError::InvalidContent)
    );
    // An exact value may fit the primitive codec and byte ceiling while still
    // violating its declared application contract: this must fail Face admission.
    let constrained = CheckedValueContract::new(
        kind_id(QUANTITY_INFO_ID),
        QUANTITY_ENCODED_LEN as u32,
        vec![ValueConstraint::CanonicalMembership {
            negated: false,
            members: vec![Quantity::from_decimal(21, 0, Unit::Celsius)
                .unwrap()
                .encode()
                .to_vec()],
        }],
    )
    .unwrap();
    assert_eq!(
        face(FacePropertyValue::TypedValue {
            contract: constrained,
            bytes: Quantity::from_decimal(225, -1, Unit::Celsius)
                .unwrap()
                .encode()
                .to_vec()
        }),
        Err(FaceError::InvalidContent)
    );
}
#[test]
fn inline_quantity_and_resource_reference_are_distinct_semantic_contracts() {
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([3; 32]),
        content_profile: kind_id(QUANTITY_INFO_ID),
        access_class: ResourceClassId::from("content/public@1"),
        extent: ResourceExtent {
            bytes: 20,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([4; 32]),
            expires_at: None,
        },
    }
    .encode()
    .unwrap();
    assert!(face(FacePropertyValue::Content(reference.clone())).is_ok());
    assert_eq!(
        face(FacePropertyValue::TypedValue {
            contract: contract(QUANTITY_INFO_ID, MAX_FACE_VALUE_BYTES),
            bytes: reference
        }),
        Err(FaceError::InvalidContent)
    );
    let bytes = Quantity::from_decimal(21, 0, Unit::Celsius)
        .unwrap()
        .encode()
        .to_vec();
    assert_eq!(
        face(FacePropertyValue::Content(bytes)),
        Err(FaceError::InvalidContent)
    );
}
#[test]
fn face_identity_binds_the_value_kind_contract_and_exact_coordinate() {
    let baseline = face(quantity(225, -1)).unwrap();
    assert_ne!(baseline.identity, face(quantity(23, 0)).unwrap().identity);
    let mut changed = quantity(225, -1);
    let FacePropertyValue::TypedValue {
        contract: changed_contract,
        ..
    } = &mut changed
    else {
        unreachable!()
    };
    changed_contract.maximum_bytes += 1;
    assert_ne!(baseline.identity, face(changed).unwrap().identity);
    let bytes = Quantity::new(21, Unit::Celsius).encode().to_vec();
    let unqualified = face(FacePropertyValue::TypedValue {
        contract: contract(QUANTITY_INFO_ID, QUANTITY_ENCODED_LEN as u32),
        bytes: bytes.clone(),
    })
    .unwrap();
    let temperature = face(FacePropertyValue::TypedValue {
        contract: contract(TEMPERATURE_INFO_ID, QUANTITY_ENCODED_LEN as u32),
        bytes,
    })
    .unwrap();
    assert_ne!(unqualified.identity, temperature.identity);
}
#[test]
fn serde_and_postcard_preserve_the_new_value_and_existing_reference_variants() {
    let reference = BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest([3; 32]),
        content_profile: kind_id(QUANTITY_INFO_ID),
        access_class: ResourceClassId::from("content/public@1"),
        extent: ResourceExtent {
            bytes: 20,
            items: Some(1),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([4; 32]),
            expires_at: None,
        },
    }
    .encode()
    .unwrap();
    assert_eq!(
        postcard::to_allocvec(&FacePropertyValue::Flag(true)).unwrap(),
        vec![5, 1]
    );
    assert_eq!(
        postcard::to_allocvec(&FacePropertyValue::Content(reference.clone())).unwrap()[0],
        7
    );
    assert_eq!(postcard::to_allocvec(&quantity(-35, -1)).unwrap()[0], 8);
    for original in [
        face(quantity(-35, -1)).unwrap(),
        face(FacePropertyValue::Flag(true)).unwrap(),
        face(FacePropertyValue::Content(reference)).unwrap(),
    ] {
        let json = serde_json::to_vec(&original).unwrap();
        let decoded: Face = serde_json::from_slice(&json).unwrap();
        decoded.validate().unwrap();
        assert_eq!(decoded, original);
        let binary = postcard::to_allocvec(&original).unwrap();
        let decoded: Face = postcard::from_bytes(&binary).unwrap();
        decoded.validate().unwrap();
        assert_eq!(decoded, original);
    }
}
#[test]
fn graphical_and_spoken_wording_keep_exact_negative_and_extreme_decimals() {
    for (coefficient, exponent, number) in [
        (225, -1, "22.5".to_owned()),
        (-35, -1, "-3.5".to_owned()),
        (-1, -2, "-0.01".to_owned()),
        (0, -128, "0".to_owned()),
        (1, 128, format!("1{}", "0".repeat(128))),
        (-1, -128, format!("-0.{}1", "0".repeat(127))),
        (10_i128.pow(38) - 1, 0, "9".repeat(38)),
    ] {
        let value = quantity(coefficient, exponent);
        let FacePropertyValue::TypedValue { contract, bytes } = &value else {
            unreachable!()
        };
        assert_eq!(display_typed_value(contract, bytes), format!("{number} °C"));
        assert_eq!(
            spoken_typed_value(contract, bytes),
            format!("{number} degrees Celsius")
        );
        let face = face(value).unwrap();
        let linear = render_linear_face(&face).unwrap();
        assert!(linear
            .lines
            .iter()
            .any(|line| line.contains(&format!("{number} °C"))));
        let spoken = plan_face_utterances(&face).unwrap();
        assert!(spoken
            .clauses
            .iter()
            .any(|clause| clause.text.contains(&format!("{number} degrees Celsius"))));
        assert_eq!(spoken.source_face_identity, face.identity.as_str());
        assert_eq!(spoken.source_face_revision, 7);
    }
}

#[test]
fn physical_units_and_dimension_specific_quantities_have_semantic_wording() {
    let unit_contract = contract(
        conduit_core::UNIT_INFO_ID,
        conduit_core::UNIT_ENCODED_LEN as u32,
    );
    for symbol in ["kHz", "°C"] {
        let bytes = Unit::resolve(symbol).unwrap().encode();
        assert_eq!(display_typed_value(&unit_contract, &bytes), symbol);
    }
    let frequency_contract = contract(conduit_core::FREQUENCY_INFO_ID, QUANTITY_ENCODED_LEN as u32);
    let frequency = Quantity::parse_plot_literal("1kHz").unwrap();
    assert_eq!(
        display_typed_value(&frequency_contract, &frequency.encode()),
        "1 kHz"
    );
    assert_eq!(
        display_typed_value(&frequency_contract, &Quantity::new(1, Unit::Meter).encode()),
        "Invalid typed value"
    );
}

#[test]
fn regional_temperature_changes_only_display_coordinates() {
    use conduit_face::{display_typed_value_for_temperature as render, TemperatureDisplayUnit::*};
    for (input, expected) in [
        ("6.8°C", "44.2 °F"),
        ("-40°C", "-40.0 °F"),
        ("0°C", "32.0 °F"),
        ("273.15K", "32.0 °F"),
    ] {
        let q = Quantity::parse_plot_literal(input).unwrap();
        let c = contract(
            conduit_core::TEMPERATURE_INFO_ID,
            QUANTITY_ENCODED_LEN as u32,
        );
        let bytes = q.encode();
        assert_eq!(render(&c, &bytes, Fahrenheit), expected);
        assert_eq!(Quantity::decode(&bytes).unwrap(), q);
    }
    let c = contract(
        conduit_core::TEMPERATURE_INFO_ID,
        QUANTITY_ENCODED_LEN as u32,
    );
    assert_eq!(
        render(
            &c,
            &Quantity::parse_plot_literal("32.81°F").unwrap().encode(),
            Celsius
        ),
        "0.5 °C"
    );
    let f = contract(conduit_core::FREQUENCY_INFO_ID, QUANTITY_ENCODED_LEN as u32);
    let bytes = Quantity::parse_plot_literal("1kHz").unwrap().encode();
    assert_eq!(
        render(&f, &bytes, Fahrenheit),
        display_typed_value(&f, &bytes)
    );
    assert_eq!(render(&c, &bytes, Fahrenheit), "Invalid typed value");
}

#[test]
fn temperature_reading_retains_point_identity_and_refuses_delta_coordinates() {
    use conduit_core::QuantityRole;
    use conduit_face::{QuantityFormatRefusal as R, TemperatureDisplayUnit::*, TemperatureReading};
    let contract = contract(QUANTITY_INFO_ID, QUANTITY_ENCODED_LEN as u32);
    let original = face(quantity(198, -1)).unwrap();
    let before = original.clone();
    let FacePropertyValue::TypedValue { bytes, .. } = &original.properties[0].value else {
        panic!()
    };
    for (unit, expected, coordinate) in [
        (Celsius, "19.8 °C", 198),
        (Kelvin, "292.95 K", 29295),
        (Fahrenheit, "67.6 °F", 676),
    ] {
        let reading =
            TemperatureReading::from_property(&contract, bytes, unit, unit.decimal_places())
                .unwrap();
        assert_eq!(reading.to_string(), expected);
        assert_eq!(reading.coordinate(), coordinate);
        assert_eq!(reading.unit(), unit);
        assert_eq!(reading.decimal_places(), unit.decimal_places());
        assert_eq!(
            conduit_face::display_typed_value_for_temperature(&contract, bytes, unit),
            expected
        );
    }
    assert_eq!(original, before);
    let delta = Quantity::from_decimal_role(1, 0, Unit::Celsius, QuantityRole::Delta).unwrap();
    for value in [delta, Quantity::new(1, Unit::Percent)] {
        assert_eq!(
            TemperatureReading::from_property(&contract, &value.encode(), Fahrenheit, 1),
            Err(R::UnsupportedQuantity)
        );
    }
    assert_eq!(
        TemperatureReading::from_property(&contract, bytes, Celsius, 10),
        Err(R::DecimalPlaces)
    );
    for (input, expected) in [
        ("-0.004°C", "0.00 °C"),
        ("-0.005°C", "-0.01 °C"),
        ("-40°C", "-40.00 °C"),
    ] {
        let value = Quantity::parse_plot_literal(input).unwrap();
        assert_eq!(
            TemperatureReading::from_property(&contract, &value.encode(), Celsius, 2)
                .unwrap()
                .to_string(),
            expected
        );
    }
}
