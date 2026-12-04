//! Real production value families preserve exact equality while projecting only
//! each query key, never a fingerprint candidate's key. This measures calls,
//! not string bytes, cycles, wall time or native RTC headroom.
extern crate std;
use super::*;
use alloc::{format, string::String};
use conduit_face::{FacePropertyValue, FaceRelationshipKind, FaceRole};
use core::cell::Cell;
std::thread_local! { static PROJECTIONS: Cell<usize> = const {Cell::new(0)}; }
fn projected() {
    PROJECTIONS.with(|n| n.set(n.get() + 1));
}
fn subject_key(value: &FaceSubject) -> (&str, &str) {
    projected();
    (&value.identity, "")
}
fn relationship_key(value: &FaceRelationship) -> (&str, &str) {
    projected();
    (&value.source, &value.target)
}
fn property_key(value: &FaceProperty) -> (&str, &str) {
    projected();
    (&value.subject, &value.name)
}
// Finite pigeonhole search over the actual16-bit projection fingerprint. A
// fixed suffix exercises each production two-string projection independently.
fn colliding_keys(suffix: &str) -> (String, String) {
    let mut first = alloc::vec![None;usize::from(u16::MAX)+1];
    for number in 0..=u32::from(u16::MAX) + 1 {
        let key = format!("identity/{number}");
        let fp = usize::from(fingerprint((&key, suffix)));
        if let Some(prior) = first[fp] {
            return (format!("identity/{prior}"), key);
        }
        first[fp] = Some(number);
    }
    unreachable!("more keys than fingerprints")
}
fn parity<T: PartialEq + core::fmt::Debug>(
    values: &[T],
    queries: &[T],
    key: fn(&T) -> (&str, &str),
) {
    let index = Index::<_, 8>::new(values, key).unwrap();
    for query in queries {
        PROJECTIONS.with(|n| n.set(0));
        assert_eq!(index.contains(query), values.contains(query), "{query:?}");
        assert_eq!(
            PROJECTIONS.with(Cell::get),
            1,
            "only the query key is projected, even for exact or colliding candidates"
        );
        PROJECTIONS.with(|n| n.set(0));
        assert_eq!(
            index.contains_all(core::slice::from_ref(query)),
            values.contains(query)
        );
        assert_eq!(PROJECTIONS.with(Cell::get), 1);
    }
    PROJECTIONS.with(|n| n.set(0));
    assert!(index.contains_all(values));
    assert_eq!(PROJECTIONS.with(Cell::get), values.len());
}
#[test]
fn subjects_keep_identity_role_name_and_collision_parity() {
    let (left, right) = colliding_keys("");
    let original = FaceSubject {
        identity: left.clone(),
        role: FaceRole::Document,
        name: "original".into(),
    };
    let mut changed_role = original.clone();
    changed_role.role = FaceRole::Body;
    let mut changed_name = original.clone();
    changed_name.name = "changed".into();
    let mut absent_name = original.clone();
    absent_name.name = "absent".into();
    let mut colliding = original.clone();
    colliding.identity = right;
    let values = [original.clone(), changed_name.clone(), original.clone()];
    parity(
        &values,
        &[original, changed_role, changed_name, absent_name, colliding],
        subject_key,
    );
}
#[test]
fn relationships_keep_endpoints_kind_and_collision_parity() {
    let (left, right) = colliding_keys("target");
    let original = FaceRelationship {
        source: left,
        target: "target".into(),
        kind: FaceRelationshipKind::Contains,
    };
    let mut changed_kind = original.clone();
    changed_kind.kind = FaceRelationshipKind::Connects;
    let mut changed_target = original.clone();
    changed_target.target = "other".into();
    let mut colliding = original.clone();
    colliding.source = right;
    let values = [original.clone(), changed_kind.clone(), original.clone()];
    // A same-key kind absent from the index must still refuse.
    let mut absent_kind = original.clone();
    absent_kind.kind = FaceRelationshipKind::Observes;
    parity(
        &values,
        &[
            original,
            changed_kind,
            changed_target,
            colliding,
            absent_kind,
        ],
        relationship_key,
    );
}
#[test]
fn properties_keep_subject_name_value_variant_and_collision_parity() {
    let (left, right) = colliding_keys("reading");
    let original = FaceProperty {
        subject: left,
        name: "reading".into(),
        value: FacePropertyValue::Count(7),
    };
    let mut changed_value = original.clone();
    changed_value.value = FacePropertyValue::Count(8);
    let mut absent_value = original.clone();
    absent_value.value = FacePropertyValue::Count(9);
    let mut changed_variant = original.clone();
    changed_variant.value = FacePropertyValue::Signed(7);
    let mut changed_name = original.clone();
    changed_name.name = "other".into();
    let mut colliding = original.clone();
    colliding.subject = right;
    let values = [original.clone(), changed_value.clone(), original.clone()];
    parity(
        &values,
        &[
            original,
            changed_value,
            absent_value,
            changed_variant,
            changed_name,
            colliding,
        ],
        property_key,
    );
}
