use conduit_core::{
    ExactNumericWork, MathematicalValue, NumericalAlgorithm, ObservationKind,
    PreparedNumericalRealization, StructuredInfoValue, StructuredInfoValueShape,
};
const SOURCE: &str = include_str!("../../../plots/numerics/main.conduit");
#[test]
fn ordinary_product_source_retains_exact_meaning_through_selected_std_receipts() {
    let mut output = vec![];
    let execution = conduit::execute_hosted_plot(SOURCE, &mut output).unwrap();
    assert!(conduit_core::verify_plan(&execution.plan));
    let mut receipts = vec![];
    let mut named_receipts = vec![];
    for observation in &execution.observations {
        if let ObservationKind::ValuePresented { label, value } = &observation.kind {
            assert!(observation.plan_id.is_some());
            assert!(observation.active_play_id.is_some());
            let receipt = StructuredInfoValue::from_canonical_bytes(&value.encoded).unwrap();
            assert_eq!(
                receipt.value_type(),
                &conduit_semantic_catalog::numerical_result_type()
            );
            let StructuredInfoValueShape::Record(fields) = receipt.shape() else {
                panic!("receipt Type");
            };
            let field = fields.iter().find(|f| f.name() == "source").unwrap();
            let StructuredInfoValueShape::Leaf(encoded) = field.value().shape() else {
                panic!("source Type");
            };
            let source =
                MathematicalValue::decode(encoded, &mut ExactNumericWork::new(100_000_000))
                    .unwrap();
            assert_eq!(
                source,
                MathematicalValue::parse_literal("0.3", &mut ExactNumericWork::new(100_000_000))
                    .unwrap()
            );
            named_receipts.push((label.as_str(), receipt.clone()));
            receipts.push(receipt);
        }
    }
    assert_eq!(receipts.len(), 2);
    let mut labels: Vec<_> = named_receipts.iter().map(|(label, _)| *label).collect();
    labels.sort_unstable();
    assert_eq!(
        labels,
        ["Approximate numerical result", "Exact numerical result"]
    );
    let gears = execution
        .plan
        .fragments
        .iter()
        .flat_map(|f| &f.placements)
        .filter(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND);
    for gear in gears {
        let certificate = PreparedNumericalRealization::from_property(
            &gear.realization_properties[0],
            &mut ExactNumericWork::new(100_000_000),
        )
        .unwrap();
        if gear.gear_id.as_str().ends_with("/exact") {
            assert_eq!(certificate.algorithm(), NumericalAlgorithm::ExactRational);
        } else {
            assert_eq!(
                certificate.algorithm(),
                NumericalAlgorithm::Binary64 {
                    rounding: conduit_core::Binary64Rounding::NearestTiesEven
                }
            );
        }
        let expected_label = if gear.gear_id.as_str().ends_with("/exact") {
            "Exact numerical result"
        } else {
            "Approximate numerical result"
        };
        assert!(named_receipts.contains(&(
            expected_label,
            conduit_semantic_catalog::numerical_result_value(&certificate).unwrap()
        )));
        assert!(execution
            .advertisements
            .iter()
            .flat_map(|h| &h.capabilities)
            .any(|offer| offer.capability_id == gear.capability_id));
    }
}
#[test]
fn symbolic_or_negative_error_bound_refuses_without_play_or_output() {
    for request in [
        "{value:pi,maximum-error:0}",
        "{value:0.3,maximum-error:pi}",
        "{value:0.3,maximum-error:-1}",
    ] {
        let source = format!("plot refuse {{\n value: math/realize(request={request})\n}}\n");
        let mut output = vec![];
        assert!(conduit::execute_hosted_plot(&source, &mut output).is_err());
        assert!(output.is_empty());
    }
}

#[test]
fn symbolic_pi_runs_through_the_product_with_a_selected_enclosed_certificate() {
    let source = "plot pi-projection {\n value: math/realize(request={value:pi,maximum-error:0.000000000001})\n shown: face/numerical-result(\"Pi projection\")\n value.result >> shown.input\n}.\n";
    let mut output = vec![];
    let execution = conduit::execute_hosted_plot(source, &mut output).unwrap();
    assert!(conduit_core::verify_plan(&execution.plan));
    let gear = execution
        .plan
        .fragments
        .iter()
        .flat_map(|f| &f.placements)
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
        .unwrap();
    let prepared = PreparedNumericalRealization::from_property(
        &gear.realization_properties[0],
        &mut ExactNumericWork::new(100_000_000),
    )
    .unwrap();
    assert_eq!(
        prepared.algorithm(),
        NumericalAlgorithm::EnclosedBinary64 {
            rounding: conduit_core::Binary64Rounding::NearestTiesEven,
        }
    );
    assert_eq!(
        prepared.source(),
        &MathematicalValue::parse_literal("pi", &mut ExactNumericWork::new(100_000_000)).unwrap()
    );
    assert!(prepared.source().as_rational().is_none());
    let expected = conduit_semantic_catalog::numerical_result_value(&prepared).unwrap();
    let presented: Vec<_> = execution
        .observations
        .iter()
        .filter_map(|observation| {
            if let ObservationKind::ValuePresented { label, value } = &observation.kind {
                assert_eq!(label, "Pi projection");
                assert!(observation.plan_id.is_some());
                assert!(observation.active_play_id.is_some());
                Some(StructuredInfoValue::from_canonical_bytes(&value.encoded).unwrap())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(presented, vec![expected]);
}

#[test]
fn finite_specimen_runs_through_the_actual_cli_without_stdin_cancellation() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plots/numerics/main.conduit");
    let report =
        std::env::temp_dir().join(format!("conduit-numerical-cli-{}.json", std::process::id()));
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("run")
        .arg(path)
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout
            .lines()
            .any(|line| line.starts_with("plan ") && line.ends_with(" complete")),
        "{stdout}"
    );
    let snapshot: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    let observations: Vec<conduit_core::Observation> =
        serde_json::from_value(snapshot["observations"].clone()).unwrap();
    assert_eq!(
        observations
            .iter()
            .filter(|o| matches!(o.kind, ObservationKind::ValuePresented { .. }))
            .count(),
        2
    );
    std::fs::remove_file(report).unwrap();
    assert!(!stdout.contains("OperatorRequested"), "{stdout}");
}

#[test]
fn missing_numerical_result_name_refuses_before_play() {
    let source = SOURCE.replace(
        "face/numerical-result(\"Exact numerical result\")",
        "face/numerical-result",
    );
    assert_ne!(source, SOURCE);
    let mut output = vec![];
    assert!(conduit::execute_hosted_plot(&source, &mut output).is_err());
    assert!(output.is_empty());
}

fn demand_source(value: &str, legacy: &str, demand: &str) -> String {
    format!("plot main {{\n value: math/realize(request={{value:{value},maximum-error:{legacy}}}{demand})\n show: face/numerical-result(\"Numerical requirement\")\n value.result >> show.input\n}}.\n")
}
fn explicit_demand(
    precision: &str,
    range: &str,
    representation: &str,
    rounding: &str,
    overflow: &str,
    repro: &str,
    work: u64,
    backing: u64,
) -> String {
    format!(",numerical-demand=explicit({{precision:{precision},range:{range},representation:{representation},rounding:{rounding},overflow:{overflow},reproducibility:{repro},budget:{{work:{work},backing:{backing}}}}})")
}
#[test]
fn ordinary_checked_demand_selects_and_replays_all_supported_realizations() {
    use conduit_core::*;
    let exact = NumericalAlgorithm::ExactRational;
    let ieee = NumericalAlgorithm::Binary64 {
        rounding: Binary64Rounding::NearestTiesEven,
    };
    let enclosure = NumericalAlgorithm::EnclosedBinary64 {
        rounding: Binary64Rounding::NearestTiesEven,
    };
    for (value, legacy, policy, expected) in [
        (
            "0.3",
            "1",
            ",numerical-demand=precision-only(exact(empty))".to_string(),
            exact,
        ),
        (
            "0.3",
            "1",
            explicit_demand(
                "absolute(0.000000000000001)",
                "represented({lower:0,upper:1})",
                "binary64(empty)",
                "nearest_ties_even(empty)",
                "refuse(empty)",
                "canonical-certificate-replay(empty)",
                100_000_000,
                2_000_000,
            ),
            ieee,
        ),
        (
            "0.3",
            "1",
            explicit_demand(
                "inherited(empty)",
                "represented({lower:0,upper:1})",
                "outward_i64(empty)",
                "any(empty)",
                "refuse(empty)",
                "canonical-certificate-replay(empty)",
                100_000_000,
                2_000_000,
            ),
            NumericalAlgorithm::OutwardI64,
        ),
        (
            "pi",
            "0.000000000001",
            explicit_demand(
                "inherited(empty)",
                "represented({lower:3,upper:4})",
                "enclosed_binary64(empty)",
                "nearest_ties_even(empty)",
                "refuse(empty)",
                "canonical-certificate-replay(empty)",
                100_000_000,
                2_000_000,
            ),
            enclosure,
        ),
    ] {
        let source = demand_source(value, legacy, &policy);
        let mut output = vec![];
        let run = conduit::execute_hosted_plot(&source, &mut output).unwrap();
        assert!(verify_plan(&run.plan));
        let gear = run
            .plan
            .fragments
            .iter()
            .flat_map(|f| &f.placements)
            .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
            .unwrap();
        let mut work = ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK);
        let (request, demand) = conduit_semantic_catalog::numerical_realize_configuration(
            gear.kind_contract_revision.as_str(),
            &gear.configuration,
            &mut work,
        )
        .unwrap();
        assert!(matches!(demand, NumericalDemandPolicy::Explicit(_)));
        let cert =
            PreparedNumericalRealization::from_property(&gear.realization_properties[0], &mut work)
                .unwrap();
        assert_eq!(cert.algorithm(), expected);
        demand.admits(&request, &cert, &mut work).unwrap();
        assert!(run.observations.iter().any(|o|matches!(&o.kind,ObservationKind::ValuePresented{value,..} if value.encoded==conduit_semantic_catalog::numerical_result_value(&cert).unwrap().canonical_bytes().unwrap())));
    }
}
#[test]
fn unavailable_or_conflicting_policies_refuse_before_play() {
    let default = |precision, range, representation, rounding, overflow, repro| {
        explicit_demand(
            precision,
            range,
            representation,
            rounding,
            overflow,
            repro,
            100_000_000,
            2_000_000,
        )
    };
    let inherit = "inherited(empty)";
    let range = "unrestricted(empty)";
    let any = "any(empty)";
    let refuse = "refuse(empty)";
    let replay = "canonical-certificate-replay(empty)";
    for (policy, reason) in [
        (
            ",numerical-demand=precision-only(relative(0.1))".to_string(),
            "UnsupportedPrecision",
        ),
        (
            ",numerical-demand=precision-only(ulps({reference:binary64(empty),maximum:1}))"
                .to_string(),
            "UnsupportedPrecision",
        ),
        (
            ",numerical-demand=precision-only(absolute(2))".to_string(),
            "ConflictingPrecision",
        ),
        (
            default(
                inherit,
                "dynamic-input-domain({lower:0,upper:1})",
                any,
                any,
                refuse,
                replay,
            ),
            "UnsupportedDomain",
        ),
        (
            default(
                inherit,
                "represented({lower:0,upper:0})",
                any,
                any,
                refuse,
                replay,
            ),
            "Range",
        ),
        (
            default(inherit, range, "fixed_point(empty)", any, refuse, replay),
            "Algorithm",
        ),
        (
            default(
                inherit,
                range,
                "binary64(empty)",
                "toward_zero(empty)",
                refuse,
                replay,
            ),
            "Rounding",
        ),
        (
            default(inherit, range, any, any, "wrap(empty)", replay),
            "UnsupportedOverflow",
        ),
        (
            default(inherit, range, any, any, "saturate(empty)", replay),
            "UnsupportedOverflow",
        ),
        (
            default(
                inherit,
                range,
                any,
                any,
                refuse,
                "cross-host-execution(empty)",
            ),
            "UnsupportedReproducibility",
        ),
    ] {
        let source = demand_source("0.3", "1", &policy);
        let mut output = vec![];
        let error = conduit::execute_hosted_plot(&source, &mut output)
            .map(|_| ())
            .expect_err("unsupported demand must refuse");
        assert!(error.contains(reason), "expected {reason}: {error}");
        assert!(output.is_empty());
    }
}
