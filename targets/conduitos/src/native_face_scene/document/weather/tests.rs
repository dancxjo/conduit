use super::summary;
use crate::native_face_scene::tests::face;
use alloc::vec;
use conduit_core::{CheckedValueContract, Quantity, TEMPERATURE_INFO_ID, Unit, kind_id};
use conduit_face::{Face, FaceProperty, FacePropertyValue, FaceRole, FaceSubject, FaceText};

fn reading(availability: &str) -> Face {
    let mut result = face(8);
    let subject = FaceSubject {
        identity: "weather".into(),
        role: FaceRole::Semantic(kind_id("weather/conditions")),
        name: "Conditions".into(),
    };
    let value = Quantity::from_decimal(6700, -3, Unit::Celsius)
        .unwrap()
        .encode();
    let contract =
        CheckedValueContract::new(kind_id(TEMPERATURE_INFO_ID), value.len() as u32, vec![])
            .unwrap();
    for (name, value) in [
        ("availability", FacePropertyValue::Text(availability.into())),
        ("location", FacePropertyValue::Text("Seattle".into())),
        ("conditions", FacePropertyValue::Text("Cloudy".into())),
        (
            "temperature",
            FacePropertyValue::TypedValue {
                contract,
                bytes: value.to_vec(),
            },
        ),
    ] {
        result.properties.push(FaceProperty {
            subject: subject.identity.clone(),
            name: name.into(),
            value,
        });
    }
    result.text.push(FaceText {
        subject: subject.identity.clone(),
        text: "Seattle: 6.7 °C, Cloudy.".into(),
    });
    result.subjects.push(subject);
    result
}

#[test]
fn renders_the_selected_temperature_unit_without_changing_canonical_face_content() {
    let face = reading("fresh");
    let original = face.clone();
    let subject = face.subjects.last().unwrap();
    assert_eq!(
        summary(&face, subject, Some(Unit::Fahrenheit)).as_deref(),
        Some("Seattle: 44.1 °F, Cloudy.")
    );
    assert_eq!(face, original);
}

#[test]
fn stale_weather_keeps_its_warning_in_the_selected_unit() {
    let face = reading("stale");
    let text = summary(&face, face.subjects.last().unwrap(), Some(Unit::Fahrenheit)).unwrap();
    assert!(text.contains("44.1 °F"), "{text}");
    assert!(
        text.contains("out of date") || text.contains("stale"),
        "{text}"
    );
}

#[test]
fn unavailable_unknown_and_untyped_weather_leave_the_authored_wording_in_charge() {
    for availability in ["unavailable", "unknown"] {
        let face = reading(availability);
        assert!(summary(&face, face.subjects.last().unwrap(), Some(Unit::Fahrenheit)).is_none());
    }
    let mut face = reading("fresh");
    face.properties.retain(|p| p.name != "temperature");
    face.properties.push(FaceProperty {
        subject: "weather".into(),
        name: "temperature-celsius-milli".into(),
        value: FacePropertyValue::Signed(6700),
    });
    assert!(summary(&face, face.subjects.last().unwrap(), Some(Unit::Fahrenheit)).is_none());
}

#[test]
fn picture_frame_preparation_reserves_localized_weather_wording() {
    use crate::native_face_scene::NativeFaceScene;

    let mut face = reading("stale");
    for action in &mut face.actions {
        action.arguments.clear();
    }
    face.properties.push(FaceProperty {
        subject: "weather".into(),
        name: "attribution".into(),
        value: FacePropertyValue::Text("Open-Meteo modeled current conditions".into()),
    });
    let ordinary =
        NativeFaceScene::picture_frame_preparation_memory(&face, 1024, 600, false).unwrap();
    let localized =
        NativeFaceScene::picture_frame_preparation_memory(&face, 1024, 600, true).unwrap();
    assert!(localized.retained_bytes > ordinary.retained_bytes);
    assert!(localized.preparation_peak_bytes > ordinary.preparation_peak_bytes);
}

#[test]
fn one_weather_face_supports_three_coordinates_and_a_whole_unit_overlay() {
    let mut face = reading("fresh");
    let property = face
        .properties
        .iter_mut()
        .find(|p| p.name == "temperature")
        .unwrap();
    let FacePropertyValue::TypedValue { bytes, .. } = &mut property.value else {
        panic!()
    };
    *bytes = Quantity::from_decimal(198, -1, Unit::Celsius)
        .unwrap()
        .encode()
        .to_vec();
    face.text.last_mut().unwrap().text = "Seattle: 19.8 °C, Cloudy.".into();
    let basis = face.basis.clone();
    let face = face.with_basis(basis).unwrap();
    let original = face.clone();
    let subject = face.subjects.last().unwrap();
    for (unit, full, compact) in [
        (Unit::Celsius, "Seattle: 19.8 °C, Cloudy.", "20°C · Cloudy"),
        (
            Unit::Fahrenheit,
            "Seattle: 67.6 °F, Cloudy.",
            "68°F · Cloudy",
        ),
        (Unit::Kelvin, "Seattle: 292.95 K, Cloudy.", "293K · Cloudy"),
    ] {
        assert_eq!(summary(&face, subject, Some(unit)).as_deref(), Some(full));
        assert_eq!(
            super::overlay(&face, subject, Some(unit)).as_deref(),
            Some(compact)
        );
        assert_eq!(face, original);
    }
    assert!(summary(&face, subject, Some(Unit::Percent)).is_none());
}
