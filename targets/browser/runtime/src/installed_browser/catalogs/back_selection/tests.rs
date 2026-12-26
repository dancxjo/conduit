use super::*;
use crate::installed_browser::FaceProfile;

fn checked(
    source: &str,
    face: FaceProfile,
) -> (CheckedSyntaxDocument, StartupCatalog, ProfileCatalog) {
    let (startup, profile) = crate::installed_browser::catalogs_for_face(face).unwrap();
    let syntax = conduit_plot::parse_syntax_document_with_glyph_notations(source, &startup);
    let checked =
        conduit_plot::check_syntax_document_with_literal_constructors(&syntax, &startup, &profile)
            .unwrap();
    (checked, startup, profile)
}

#[test]
fn full_registered_back_families_retain_exact_transitive_morse_owners() {
    let source = include_str!("../../../../../../../plots/morse-network/main.conduit");
    let (document, startup, profile) = checked(source, FaceProfile::Annotation);
    assert!(checked_requires_full_backs(&document, &profile));
    let full = backs(&startup, &profile).unwrap();
    let mut kinds = std::collections::BTreeSet::new();
    for family in BACK_FAMILIES {
        for kind in family.kinds {
            assert!(kinds.insert(*kind));
            let definition = full
                .checked_definition(&conduit_core::kind_id(kind))
                .unwrap();
            assert_eq!(definition.realization.kind_id.as_str(), *kind);
            assert_eq!(
                definition.realization.checked_plot_id,
                definition.plot.checked_plot_id
            );
        }
    }
    let expected: Vec<_> = kinds.into_iter().collect();
    assert!(full.has_exact_kinds(&expected));
    assert!(!full.has_exact_kinds(&expected[..expected.len() - 1]));
    let mut substituted = expected.clone();
    substituted[0] = "missing/unsupported";
    assert!(!full.has_exact_kinds(&substituted));
    substituted[0] = substituted[1];
    assert!(!full.has_exact_kinds(&substituted));
    // Each immutable installed face profile historically used this complete
    // registry; a missing/malformed static family must be caught even when
    // an ordinary primitive-only Source avoids its preparation.
    for face in [
        FaceProfile::Quantity,
        FaceProfile::NormalizedDurations,
        FaceProfile::PatternComparison,
    ] {
        let (startup, profile) = crate::installed_browser::catalogs_for_face(face).unwrap();
        assert!(backs(&startup, &profile)
            .unwrap()
            .has_exact_kinds(&expected));
    }

    // Actual composite Back transitively calls another registered Back.
    let expanded = conduit_plot::expand_canonical_plot_for_authoring_with_backs(
        &document,
        "morse_network",
        &profile,
        &full,
    )
    .unwrap();
    assert!(expanded
        .expanded
        .realization_backs
        .iter()
        .any(|back| back.kind_id.as_str() == conduit_text::TEXT_MORSE_KIND));
    assert!(expanded
        .expanded
        .realization_backs
        .iter()
        .any(|back| back.kind_id.as_str() == conduit_text::TEXT_MORSE_SYMBOLS_KIND));
}

#[test]
fn checked_nested_synthesized_and_activation_forms_keep_full_back_catalogue() {
    let nested = concat!(
        include_str!("../../../../../../../plots/quantity-range-map/main.conduit"),
        r#"
plot readout {
 input: scalar/literal(value = 500000)
 map: quantity-range-map
 wrap: structured-info/wrap-quantity
 show: face/quantity("Measured quantity")
 input.value >> map.control
 map.quantity >> wrap.in
 wrap.out >> show.input
}."#
    );
    let (document, startup, profile) = checked(nested, FaceProfile::Quantity);
    assert!(checked_requires_full_backs(&document, &profile));
    let full = backs(&startup, &profile).unwrap();
    assert!(
        conduit_plot::expand_canonical_plot_with_backs(&document, "readout", &profile, &full)
            .is_ok()
    );

    let literal = include_str!("../../../../../../../plots/hello/main.conduit");
    let (document, startup, profile) = checked(literal, FaceProfile::Annotation);
    assert!(document
        .plots
        .iter()
        .flat_map(|plot| &plot.cords)
        .flat_map(|cord| &cord.stages)
        .any(|stage| matches!(stage, CheckedCordStage::Literal { .. })));
    assert!(checked_requires_full_backs(&document, &profile));
    let full = backs(&startup, &profile).unwrap();
    assert!(
        conduit_plot::expand_canonical_plot_with_backs(&document, "hello", &profile, &full).is_ok()
    );

    let thermostat = include_str!("../../../../../../../plots/thermostat/main.conduit");
    let (document, _, profile) = checked(thermostat, FaceProfile::Annotation);
    assert!(document
        .plots
        .iter()
        .flat_map(|plot| &plot.gears)
        .any(|gear| gear.activation.is_some()));
    assert!(checked_requires_full_backs(&document, &profile));
}
