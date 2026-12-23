//! Verify both roots against the exact portable program before replaying values.
use conduit_core::{StructuredInfoType, MAXIMUM_STRUCTURED_CANONICAL_BYTES};
use conduit_plot::{
    rust_binding::{PreparedNativeAdmission, PreparedNativeBounds, PreparedNativeProgress},
    CheckedSyntaxDocument, NativeLawWitness, StartupCatalog,
};

pub fn prepare<'a>(
    checked: &'a CheckedSyntaxDocument,
    catalog: &StartupCatalog,
    name: &str,
    expected: &StructuredInfoType,
) -> PreparedNativeAdmission<'a> {
    let witness = checked
        .native_law_witness(name)
        .or_else(|| catalog.native_law_witness(name))
        .unwrap_or_else(|| panic!("missing declaration for {name}"));
    let material = witness.material().unwrap();
    let verified = NativeLawWitness::verify(&material, expected).unwrap();
    assert_eq!(verified.checked_type(), witness.checked_type());
    if !material.imports.is_empty() {
        let mut detached = material.clone();
        detached.imports.pop();
        assert!(NativeLawWitness::verify(&detached, expected).is_err());
    }
    let mut missing = material;
    if !missing.claimed.invariants.is_empty() {
        missing.claimed.invariants.clear();
        assert!(NativeLawWitness::verify(&missing, expected).is_err());
    } else if !missing.claimed.value_contracts.is_empty() {
        missing.claimed.value_contracts.clear();
        assert!(NativeLawWitness::verify(&missing, expected).is_err());
    }
    let admission = PreparedNativeAdmission::new(
        checked,
        &verified.checked_type().identity,
        PreparedNativeBounds {
            canonical_bytes: MAXIMUM_STRUCTURED_CANONICAL_BYTES,
            scopes: 256,
            invariants: 256,
            contracts: 256,
        },
    )
    .unwrap_or_else(|error| panic!("prepare {name}: {error:?}"));
    assert_eq!(admission.native_type(), verified.checked_type());
    admission
}

pub fn admit(admission: &mut PreparedNativeAdmission<'_>, bytes: &[u8]) {
    admission.begin(bytes).unwrap();
    for _ in 0..8192 {
        if admission.step().unwrap() == PreparedNativeProgress::Admitted {
            assert_eq!(admission.admitted().unwrap().canonical_bytes(), bytes);
            admission.retire_admitted().unwrap();
            return;
        }
    }
    panic!("gesture Native admission exceeded the step bound");
}
