//! Shared finite declarations for repository-owned adapter proof fixtures.
use conduit_language::*;
use conduit_plot::rust_binding::BoundedSequence;

pub(crate) fn request(language: &str) -> LanguageRequest {
    LanguageRequest::new(
        LanguageId::new(language.into()).unwrap(),
        None,
        LanguageVarietyPolicy::LanguageSufficient,
    )
    .unwrap()
}

pub(crate) fn fixture_coverage(
    artifact: &str,
    private_name: &str,
    language: &str,
) -> LanguageCoverage {
    let language = LanguageId::new(language.into()).unwrap();
    let row = LanguageMappingDeclaration::new(
        LanguageExternalIdentity::new(artifact.into(), private_name.into()).unwrap(),
        language.clone(),
        None,
    )
    .unwrap();
    LanguageCoverage::new(
        artifact.into(),
        BoundedSequence::try_from_iter([language]).unwrap(),
        BoundedSequence::try_from_iter([row]).unwrap(),
        "supplied-fixture@1".into(),
        BoundedSequence::try_from_iter([]).unwrap(),
        false,
    )
    .unwrap()
}

#[test]
fn language_refusals_keep_distinct_finite_host_call_details() {
    use super::HostedLanguageRefusal as H;
    let refusals = [
        H::Coverage(LanguageCoverageRefusal::Undeclared),
        H::Coverage(LanguageCoverageRefusal::Language),
        H::Coverage(LanguageCoverageRefusal::Variety),
        H::Coverage(LanguageCoverageRefusal::MissingVariety),
        H::Coverage(LanguageCoverageRefusal::VarietyLanguage),
        H::Coverage(LanguageCoverageRefusal::MalformedDeclaration),
        H::Coverage(LanguageCoverageRefusal::Bound),
        H::Configuration,
        H::Mapping,
        H::Artifact,
    ];
    for (index, refusal) in refusals.iter().enumerate() {
        assert!(refusal.host_detail() > 0);
        assert!(refusals[..index]
            .iter()
            .all(|previous| previous.host_detail() != refusal.host_detail()));
        let failure =
            crate::hosted_speech_synthesis::EspeakFailure::Language(*refusal).host_failure();
        assert_eq!(failure.0, conduit_kernel::HostCallDisposition::Denied);
        assert_eq!(failure.1.detail, refusal.host_detail());
    }
}

#[test]
fn language_request_decode_matches_owned_binding_and_reduces_preparation_allocations() {
    use conduit_plot::rust_binding::NativeRustBinding;
    let language = LanguageId::new("language/english".into()).unwrap();
    let variety = LanguageVariety::new(
        VarietyId::new("variety/english-test".into()).unwrap(),
        language.clone(),
    )
    .unwrap();
    for original in [
        request("language/english"),
        LanguageRequest::new(language, Some(variety), LanguageVarietyPolicy::ExactVariety).unwrap(),
    ] {
        let bytes = original.clone().encode().unwrap();
        let probe = crate::allocation_probe::begin();
        let classic = LanguageRequest::decode(&bytes).unwrap();
        let owned_bytes = probe.finish_bytes();
        let probe = crate::allocation_probe::begin();
        let required = language_request_backing_bytes(&bytes).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        let probe = crate::allocation_probe::begin();
        let checked = decode_language_request(&bytes).unwrap();
        let checked_bytes = probe.finish_bytes();
        assert_eq!(checked_bytes, required);
        assert_eq!(checked, classic);
        assert_eq!(checked, original);
        assert!(
            checked_bytes < owned_bytes,
            "{checked_bytes} >= {owned_bytes}"
        );
        println!("language request decode requested_heap: previous={owned_bytes} borrowed={checked_bytes}");
    }
    let other = LanguageId::new("language/english".into())
        .unwrap()
        .encode()
        .unwrap();
    assert!(decode_language_request(&other).is_err());
}

#[test]
fn language_request_preflight_refuses_invalid_names_under_the_exact_schema() {
    use conduit_core::{
        validate_canonical_structured_value, BorrowedStructuredValue as Field,
        PreparedLinkedStructuredComposer,
    };
    use conduit_plot::rust_binding::NativeRustBinding;
    let bytes = request("language/english").encode().unwrap();
    let canonical = validate_canonical_structured_value(&bytes).unwrap();
    let variety = Field::Canonical(canonical.record_field("variety").unwrap().unwrap());
    let policy = Field::Canonical(canonical.record_field("variety_policy").unwrap().unwrap());
    let mut output = [0; 4096];
    let composer =
        PreparedLinkedStructuredComposer::new(canonical.type_bytes(), output.len()).unwrap();
    let oversized = [b'x'; LanguageId::MAXIMUM_BYTES + 1];
    for name in [&[][..], &oversized[..]] {
        let malformed = composer
            .encode_into(
                Field::Record(&[Field::Leaf(name), variety, policy]),
                &mut output,
            )
            .unwrap();
        assert!(LanguageRequest::decode(malformed).is_err());
        assert!(decode_language_request(malformed).is_err());
        assert!(language_request_backing_bytes(malformed).is_err());
    }
}
