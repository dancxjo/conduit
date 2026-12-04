//! Deterministic typed-decoder work; not a timing or native RTC measurement.
use super::*;
use conduit_face::{FaceProperty, FacePropertyValue, FaceRelationship, FaceRelationshipKind};

#[test]
fn complete_generated_face_removes_named_identifier_work_without_changing_content() {
    let Command::PatchbayPublish { face, .. } = fixture() else {
        unreachable!()
    };
    let subjects: Vec<_> = (0..24)
        .map(|i| FaceSubject {
            identity: alloc::format!("document/decoder-work/{i}"),
            role: FaceRole::Document,
            name: alloc::format!("Decoder work subject {i}"),
        })
        .collect();
    let relationships = subjects[1..]
        .iter()
        .map(|subject| FaceRelationship {
            source: subjects[0].identity.clone(),
            target: subject.identity.clone(),
            kind: FaceRelationshipKind::Contains,
        })
        .collect();
    let properties = (0..128)
        .map(|i| FaceProperty {
            subject: subjects[i % subjects.len()].identity.clone(),
            name: alloc::format!("decoder-work/value/{i}"),
            value: FacePropertyValue::Count(i as u64),
        })
        .collect();
    let face = Face::new_with_semantics(
        1,
        face.basis,
        subjects,
        relationships,
        properties,
        vec![],
        vec![],
        vec![],
    )
    .unwrap();
    face.validate().unwrap();
    let public = serde_json::to_vec(&face).unwrap();
    use super::super::super::finite_cbor::{OrdinalFace, decode_preflighted, encode, text_work};
    let mut plain = vec![0; MAX_PLAN_CBOR_BYTES];
    let mut ordinal = vec![0; MAX_PLAN_CBOR_BYTES];
    let plain_bytes = encode(&face, &mut plain).unwrap();
    let ordinal_bytes = encode(&OrdinalFace(&face), &mut ordinal).unwrap();
    text_work::reset();
    let ordinary: Face = decode_preflighted(&plain[..plain_bytes]).unwrap();
    let plain_work = text_work::read();
    text_work::reset();
    let compact: Face = decode_preflighted(&ordinal[..ordinal_bytes]).unwrap();
    let ordinal_work = text_work::read();
    assert_eq!(ordinary, face);
    assert_eq!(compact, ordinary);
    compact.validate().unwrap();
    assert_eq!(serde_json::to_vec(&compact).unwrap(), public);
    assert!(ordinal_bytes < plain_bytes);
    assert!(ordinal_work.text_bytes < plain_work.text_bytes);
    assert!(ordinal_work.named_identifiers < plain_work.named_identifiers);
    std::println!("generated_face_decode_text ordinary={plain_work:?} ordinal={ordinal_work:?}");
    std::println!("generated_face_wire ordinary={plain_bytes} ordinal={ordinal_bytes}");
}
