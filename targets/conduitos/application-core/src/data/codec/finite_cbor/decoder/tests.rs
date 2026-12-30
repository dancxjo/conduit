use super::*;
use alloc::{string::String, vec, vec::Vec};
use serde::{Deserialize, Serialize};

#[test]
fn binary16_all_bit_patterns_match_independent_decoder_or_refuse_nonfinite() {
    for bits in 0..=u16::MAX {
        let [hi, lo] = bits.to_be_bytes();
        let bytes = [0xf9, hi, lo];
        let reference: f32 = ciborium::de::from_reader(bytes.as_slice()).unwrap();
        let actual = decode::<f32>(&bytes);
        if reference.is_finite() {
            assert_eq!(actual.unwrap().to_bits(), reference.to_bits());
        } else {
            assert!(actual.is_err());
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Choice {
    Unit,
    Newtype(u128),
    Tuple(i128, bool),
    Struct { name: String, bytes: Vec<u8> },
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Record {
    choice: Choice,
    optional: Option<Choice>,
    pair: (char, u64),
    floats: [f64; 3],
}
#[test]
fn nested_models_match_independent_decoder_and_reject_every_truncation() {
    for choice in [
        Choice::Unit,
        Choice::Newtype(u128::MAX),
        Choice::Tuple(i128::MIN, true),
        Choice::Struct {
            name: "λ \n".into(),
            bytes: vec![0, 23, 24, 255],
        },
    ] {
        let value = Record {
            choice,
            optional: Some(Choice::Unit),
            pair: ('λ', u64::MAX),
            floats: [0.0, -0.0, 1.25],
        };
        let mut bytes = Vec::new();
        ciborium::ser::into_writer(&value, &mut bytes).unwrap();
        assert_eq!(decode::<Record>(&bytes).unwrap(), value);
        let reference: Record = ciborium::de::from_reader(bytes.as_slice()).unwrap();
        assert_eq!(decode::<Record>(&bytes).unwrap(), reference);
        for length in 0..bytes.len() {
            assert!(decode::<Record>(&bytes[..length]).is_err());
        }
        bytes.push(0);
        assert!(decode::<Record>(&bytes).is_err());
    }
}

#[test]
fn preflight_and_typed_skip_share_the_exact_container_depth_bound() {
    for arrays in [63, 64] {
        let mut bytes = vec![0xa1, 0x61, b'x'];
        bytes.extend(core::iter::repeat_n(0x81, arrays));
        bytes.push(0);
        let checked = super::super::preflight::validate(&bytes, 256 * 1024);
        let decoded = decode::<serde::de::IgnoredAny>(&bytes);
        if arrays == 63 {
            assert!(checked.is_ok());
            assert!(decoded.is_ok());
        } else {
            assert!(checked.is_err());
            assert!(decoded.is_err());
        }
    }
}

#[test]
fn ordinal_identifiers_preserve_normal_schema_errors_and_enum_payloads() {
    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Fields {
        choice: Choice,
        count: u64,
    }
    use ciborium::Value as V;
    fn uint(n: u64) -> V {
        V::Integer(n.into())
    }
    fn bytes(value: V) -> Vec<u8> {
        let mut bytes = Vec::new();
        ciborium::ser::into_writer(&value, &mut bytes).unwrap();
        bytes
    }
    let unit = || V::Map(vec![(uint(0), V::Null)]);
    let record = |choice| V::Map(vec![(uint(0), choice), (uint(1), uint(42))]);
    for (encoded, choice) in [
        (unit(), Choice::Unit),
        (V::Map(vec![(uint(1), uint(77))]), Choice::Newtype(77)),
        (
            V::Map(vec![(
                V::Text("Tuple".into()),
                V::Array(vec![uint(9), V::Bool(true)]),
            )]),
            Choice::Tuple(9, true),
        ),
    ] {
        let value = record(encoded);
        assert_eq!(
            decode::<Fields>(&bytes(value)).unwrap(),
            Fields { choice, count: 42 }
        );
    }
    // A numeric unit discriminant cannot invent a required payload, and an
    // unknown discriminant retains the ordinary enum's unknown-variant refusal.
    for choice in [
        uint(0),
        uint(1),
        uint(2),
        uint(3),
        uint(99),
        V::Map(vec![(uint(0), uint(7))]),
        V::Map(vec![(uint(1), V::Null)]),
        V::Map(vec![(uint(2), V::Null)]),
        V::Map(vec![(uint(3), V::Null)]),
        V::Map(vec![(uint(99), V::Null)]),
    ] {
        assert!(decode::<Fields>(&bytes(record(choice))).is_err());
    }
    let mut value = record(unit());
    value
        .as_map_mut()
        .unwrap()
        .push((V::Text("choice".into()), unit()));
    assert!(decode::<Fields>(&bytes(value)).is_err());
    assert!(decode::<Fields>(&bytes(V::Map(vec![(uint(0), unit())]))).is_err());
    assert!(
        decode::<Fields>(&bytes(V::Map(vec![
            (uint(0), unit()),
            (uint(1), uint(42)),
            (uint(99), uint(5))
        ])))
        .is_err()
    );
}

#[test]
fn enum_map_charges_one_level_and_restores_it_even_on_visitor_error() {
    fn read(bytes: &[u8], depth: usize) -> Result<Choice, Error> {
        let mut decoder = Decoder {
            bytes,
            at: 0,
            depth,
        };
        let result = Choice::deserialize(&mut decoder);
        assert_eq!(decoder.depth, depth);
        if result.is_ok() {
            assert_eq!(decoder.at, bytes.len());
        }
        result
    }

    // A text unit has no container. An ordinal and its payload share one map.
    assert_eq!(read(b"\x64Unit", 64).unwrap(), Choice::Unit);
    let wrapped = [0xa1, 1, 7];
    assert_eq!(read(&wrapped, 63).unwrap(), Choice::Newtype(7));
    assert!(read(&wrapped, 64).is_err());
    for malformed in [
        &[0xa0][..],         // empty map
        &[0xa2, 1, 7, 1, 8], // two entries
        &[0x81, 1],          // array instead of map
        &[0xa1, 9, 7],       // unknown variant
        &[0xa1, 1],          // missing payload
        &[0xa1, 1, 0xf6],    // wrong payload
    ] {
        assert!(read(malformed, 63).is_err());
    }
}

#[test]
fn enum_keys_accept_names_and_unsigned_ordinals_only() {
    for bytes in [
        &b"\xa1\x64Unit\xf6"[..],
        &[0xa1, 0, 0xf6],
        &[0xa1, 0x18, 0, 0xf6],
    ] {
        assert_eq!(decode::<Choice>(bytes).unwrap(), Choice::Unit);
    }
    for bytes in [
        &[0xa1, 0x20, 0xf6][..],      // negative
        &[0xa1, 0xc2, 0x41, 0, 0xf6], // tagged positive bignum
        &[0xa1, 0x41, 0, 0xf6],       // byte string
        &[0xa1, 0x61, 0xff, 0xf6],    // invalid UTF-8
        &[0xa1, 0x18],                // truncated ordinal
    ] {
        assert!(decode::<Choice>(bytes).is_err());
    }
}
