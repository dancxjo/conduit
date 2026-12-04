//! Inspect actual encoded CBOR keys independently of the native decoder.
use super::*;
use alloc::{string::String, vec, vec::Vec};
use ciborium::value::Value;
use serde::Deserialize;
fn encoded<T: Serialize>(value: &T) -> Value {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&Mode(value), &mut bytes).unwrap();
    ciborium::de::from_reader(bytes.as_slice()).unwrap()
}
fn number(n: u32) -> Value {
    Value::Integer(n.into())
}
fn map(v: Value) -> Vec<(Value, Value)> {
    match v {
        Value::Map(entries) => entries,
        _ => panic!("expected CBOR map"),
    }
}
#[derive(Serialize)]
struct Omitted {
    first: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    absent: Option<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    empty: Vec<u8>,
    tail: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    another: Option<u8>,
    last: u8,
}
#[test]
fn omitted_middle_fields_preserve_later_declaration_ordinals() {
    let value = Omitted {
        first: 7,
        absent: None,
        empty: vec![],
        tail: 8,
        another: None,
        last: 9,
    };
    assert_eq!(
        map(encoded(&value)),
        vec![
            (number(0), number(7)),
            (number(3), number(8)),
            (number(5), number(9))
        ]
    );
    let full = Omitted {
        absent: Some(1),
        empty: vec![2],
        another: Some(3),
        ..value
    };
    let entries = map(encoded(&full));
    assert_eq!(
        entries.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
        (0..6).map(number).collect::<Vec<_>>()
    );
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Canonical {
    profile: String,
    canonical_value: Vec<u8>,
    after: bool,
}
#[test]
fn canonical_byte_marker_stays_text_and_advances_ordinal() {
    let entries = map(encoded(&Canonical {
        profile: "profile".into(),
        canonical_value: vec![0, 24, 255],
        after: true,
    }));
    assert_eq!(entries[0].0, number(0));
    assert_eq!(entries[1].0, Value::Text("canonical_value".into()));
    assert_eq!(entries[2], (number(2), Value::Bool(true)));
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Variant {
    Unit,
    Newtype(Canonical),
    Tuple(u8, Canonical),
    Struct { one: u8, nested: Canonical },
}
fn canonical() -> Canonical {
    Canonical {
        profile: "profile".into(),
        canonical_value: vec![1],
        after: false,
    }
}
#[test]
fn numeric_simple_variants_and_named_compound_variants_recurse_without_payload_tree() {
    assert_eq!(map(encoded(&Variant::Unit)), vec![(number(0), Value::Null)]);
    let newtype = map(encoded(&Variant::Newtype(canonical())));
    assert_eq!(newtype[0].0, number(1));
    assert_eq!(map(newtype[0].1.clone())[0].0, number(0));
    let tuple = map(encoded(&Variant::Tuple(7, canonical())));
    assert_eq!(tuple[0].0, Value::Text("Tuple".into()));
    let Value::Array(payload) = &tuple[0].1 else {
        panic!("expected tuple payload")
    };
    assert_eq!(map(payload[1].clone())[0].0, number(0));
    let structure = map(encoded(&Variant::Struct {
        one: 7,
        nested: canonical(),
    }));
    assert_eq!(structure[0].0, Value::Text("Struct".into()));
    let fields = map(structure[0].1.clone());
    assert_eq!(fields[0].0, Value::Text("one".into()));
    assert_eq!(fields[1].0, Value::Text("nested".into()));
    assert_eq!(map(fields[1].1.clone())[0].0, number(0));
}
#[derive(Serialize)]
struct Flat {
    before: u8,
    #[serde(flatten)]
    nested: Canonical,
}
#[test]
fn flatten_falls_back_to_named_map_keys() {
    let entries = map(encoded(&Flat {
        before: 1,
        nested: canonical(),
    }));
    assert_eq!(
        entries.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
        ["before", "profile", "canonical_value", "after"]
            .into_iter()
            .map(|s| Value::Text(s.into()))
            .collect::<Vec<_>>()
    );
}

fn packed<T: Serialize>(value: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    ciborium::ser::into_writer(&Mode(value), &mut bytes).unwrap();
    let length = super::super::packing::compact(&mut bytes).unwrap();
    bytes.truncate(length);
    bytes
}
#[test]
fn every_enum_shape_round_trips_through_the_actual_typed_decoder() {
    for value in [
        Variant::Unit,
        Variant::Newtype(canonical()),
        Variant::Tuple(7, canonical()),
        Variant::Struct {
            one: 7,
            nested: canonical(),
        },
    ] {
        let decoded: Variant = super::super::decoder::decode(&packed(&value)).unwrap();
        assert_eq!(decoded, value);
    }
}
fn physical_configurations() -> Vec<conduit_core::ConfigurationValue> {
    use conduit_core::*;
    let ty = StructuredInfoType::leaf(kind_id("value/count")).unwrap();
    let structured = StructuredInfoValue::leaf(ty.clone(), encode_count(7).to_vec()).unwrap();
    vec![
        ConfigurationValue::Quantity(QuantityConfigurationValue::parse("1kHz").unwrap()),
        ConfigurationValue::Unit(UnitConfigurationValue::parse("Hz").unwrap()),
        ConfigurationValue::TemperatureDifference(
            ExactTemperatureDifferenceConfigurationValue::parse("TemperatureDelta(21, °C)")
                .unwrap(),
        ),
        ConfigurationValue::Structured(
            StructuredConfigurationValue::new(
                ty.profile().unwrap().value_kind().clone(),
                structured.canonical_bytes().unwrap(),
            )
            .unwrap(),
        ),
    ]
}
#[test]
fn physical_and_structured_configuration_custom_constructors_keep_exact_typed_values() {
    for value in physical_configurations() {
        let decoded: conduit_core::ConfigurationValue =
            super::super::decoder::decode(&packed(&value)).unwrap();
        assert_eq!(decoded, value);
        let json = serde_json::to_vec(&value).unwrap();
        let ordinary: conduit_core::ConfigurationValue = serde_json::from_slice(&json).unwrap();
        assert_eq!(decoded, ordinary);
    }
}
#[test]
fn source_only_tampering_keeps_constructor_refusals_without_changing_canonical_bytes() {
    use conduit_core::ConfigurationValue;
    for (value, (source, replacement)) in physical_configurations().into_iter().take(3).zip([
        ("1kHz", "2kHz"),
        ("Hz", "ms"),
        ("TemperatureDelta(21, °C)", "TemperatureDelta(22, °C)"),
    ]) {
        assert_eq!(source.len(), replacement.len());
        let original = packed(&value);
        // Source is serialized after canonical_value. Select its last exact
        // occurrence, leaving any matching bytes inside the canonical payload
        // unchanged. Only the source spelling is replaced, at equal length.
        let start = original
            .windows(source.len())
            .rposition(|part| part == source.as_bytes())
            .unwrap();
        let mut altered = original.clone();
        altered[start..start + source.len()].copy_from_slice(replacement.as_bytes());
        assert_eq!(&altered[..start], &original[..start]);
        assert_eq!(
            &altered[start + source.len()..],
            &original[start + source.len()..]
        );
        assert!(super::super::decoder::decode::<ConfigurationValue>(&altered).is_err());
        let mut json = serde_json::to_value(&value).unwrap();
        let payload = json.as_object_mut().unwrap().values_mut().next().unwrap();
        payload["source"] = serde_json::Value::String(replacement.into());
        assert!(serde_json::from_value::<ConfigurationValue>(json).is_err());
    }
}
