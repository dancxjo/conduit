use conduit_core::{
    CapabilityOffer, ConfigurationValue, HostAdvertisement, HostId, HostProfileId, OfferGeneration,
    StructuredInfoValue, PROTOCOL_VERSION,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot, parse_syntax_document, ProfileCatalog,
    StartupCatalog,
};

pub const CIVIL_FORM: &str = r#"plot meeting {
  expand: time/expand-recurrence({ excluded_ordinals: [unused(empty), unused(empty), unused(empty), unused(empty)], fold_policy: "earlier", gap_policy: "skip", identity: "recurrence/weekly-meeting", maximum_occurrences: 3, maximum_results: 2, resolutions: [unique({ instant: { basis: "utc", resolution_ticks: 1, scale: "seconds", ticks: 100 }, local_date: "2026-03-02", local_time: "09:00:00", ordinal: 0, rule_set: "tzdb/2026a", zone: "America/Los_Angeles" }), unique({ instant: { basis: "utc", resolution_ticks: 1, scale: "seconds", ticks: 300 }, local_date: "2026-03-16", local_time: "09:00:00", ordinal: 2, rule_set: "tzdb/2026a", zone: "America/Los_Angeles" }), unused(empty), unused(empty), unused(empty), unused(empty), unused(empty), unused(empty)], rule: civil_weekdays({ excluded_dates: [exclude("2026-03-09"), unused(empty), unused(empty), unused(empty)], first_date: "2026-03-02", local_time: "09:00:00", rule_set: "tzdb/2026a", weekdays: 1, zone: "America/Los_Angeles" }), until: civil_date("2026-03-16"), window: wall({ end: { basis: "utc", resolution_ticks: 1, scale: "seconds", ticks: 300 }, start: { basis: "utc", resolution_ticks: 1, scale: "seconds", ticks: 100 } }) })
}
"#;

#[test]
fn civil_recurrence_is_checked_and_planned_as_one_exact_typed_request() {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_semantic_catalog::install_recurrence_catalogs(&mut startup, &mut profile).unwrap();
    let parsed = parse_syntax_document(CIVIL_FORM);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let checked = check_syntax_document(&parsed, &startup).unwrap();
    let expanded = expand_canonical_plot(&checked, "meeting", &profile).unwrap();
    let offer = common::recurrence_proof_offer();
    let host = host(offer);
    let placements =
        conduit_planner::default_expanded_placements(&expanded, core::slice::from_ref(&host))
            .unwrap();
    let plan = conduit_planner::plan_expanded_canonical(
        &expanded,
        core::slice::from_ref(&host),
        &placements,
        &[],
    )
    .unwrap();
    let ConfigurationValue::Structured(request) =
        &plan.fragments[0].placements[0].configuration[0].value
    else {
        panic!("planned recurrence request must remain structured Info")
    };
    let decoded = StructuredInfoValue::from_canonical_bytes(request.canonical_value()).unwrap();
    assert_eq!(
        decoded.value_type(),
        &conduit_semantic_catalog::recurrence_request_type()
    );
}

fn host(offer: CapabilityOffer) -> HostAdvertisement {
    HostAdvertisement {
        declared_name: None,
        protocol_version: PROTOCOL_VERSION,
        host_id: HostId::from("host/recurrence"),
        boot_id: conduit_core::BootId::from("boot/recurrence"),
        offer_generation: OfferGeneration(1),
        profile: HostProfileId::from("std/recurrence-proof@1"),
        bases: vec![],
        resources: vec![],
        planner_capabilities: vec![],
        capabilities: vec![offer],
    }
}
mod common;

#[test]
fn checked_annual_form_preserves_typed_zone_and_midday() {
    use conduit_plot::rust_binding::NativeRustBinding;
    use conduit_time::{AnnualRequest, AnnualResolution};
    let source = r#"plot appointment {
  resolve: time/resolve-annual({ boundary: at_time({ time: { hour: 12, minute: 0, nanosecond: 0, second: 0 }, zone: { identity: "America/Vancouver", rule_set: "tzdb/2026b" } }), count: 1, excluded_mask: 0, first_ordinal: 0, fuel: 1, label: { calendar_identity: "gregorian", day: 1, month_code: "12", rule_set_identity: "gregorian/v1", year: 2026 } })
}
"#;
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    conduit_semantic_catalog::install_recurrence_catalogs(&mut startup, &mut profile).unwrap();
    let parsed = parse_syntax_document(source);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let checked = check_syntax_document(&parsed, &startup).unwrap();
    let expanded = expand_canonical_plot(&checked, "appointment", &profile).unwrap();
    let ConfigurationValue::Structured(config) = &expanded.gears[0].configuration[0].value else {
        panic!()
    };
    let value = StructuredInfoValue::from_canonical_bytes(config.canonical_value()).unwrap();
    let request = AnnualRequest::from_structured(value).unwrap();
    let batch = request.resolve().unwrap();
    let AnnualResolution::Unique(v) = batch.occurrences().as_slice()[0].resolution() else {
        panic!()
    };
    assert_eq!(v.instant().ticks, 1_796_151_600_000_000_000);
}
