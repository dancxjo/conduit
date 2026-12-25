use conduit_core::{verify_plan, ConnectionTrack, ObservationKind, PortTemporal};

const SOURCE: &str = include_str!("fixtures/enclosure_comparison.conduit");
const INDEPENDENT_EQUALITY: &str = "mathematical-equality(false)";

// Match the installed Linux executable's ordinary main-thread stack. The
// default Rust test thread is smaller than the nested exact arithmetic frames.
fn run_hosted(source: &str) -> Result<(conduit::HostedPlotExecution, Vec<u8>), String> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn_scoped(scope, || {
                let mut output = Vec::new();
                let run = conduit::execute_hosted_plot(source, &mut output)?;
                Ok((run, output))
            })
            .unwrap()
            .join()
            .unwrap()
    })
}

fn expect_outcome(source: &str, expected: &str) -> conduit::HostedPlotExecution {
    let (run, output) = run_hosted(source).unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(
        output
            .lines()
            .any(|line| line == format!("Enclosure comparison: {expected}")),
        "{output}"
    );
    assert!(verify_plan(&run.plan));
    assert_eq!(run.plan.source_document_id, run.source_document_id);
    assert_eq!(run.plan.expanded_plot_id, run.expanded_plot_id);
    let [fragment] = run.plan.fragments.as_slice() else {
        panic!("expected a single installed fragment");
    };
    let comparator = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == "math/compare-enclosures")
        .unwrap();
    assert_eq!(
        comparator.execution_profile_id.as_str(),
        "std/verified-enclosure-comparison@1"
    );
    let inputs = fragment
        .connections
        .iter()
        .filter(|c| {
            c.sink_placement_id == comparator.placement_id && c.track == ConnectionTrack::Payload
        })
        .collect::<Vec<_>>();
    assert_eq!(inputs.len(), 4);
    assert!(inputs
        .iter()
        .all(|c| c.temporal == PortTemporal::Value && c.selected_line.is_none()));
    for (operand, source) in [("left", "left-source"), ("right", "right-source")] {
        let envelope = inputs
            .iter()
            .find(|c| c.sink_port_id.as_str() == operand)
            .unwrap();
        let witness = inputs
            .iter()
            .find(|c| c.sink_port_id.as_str() == source)
            .unwrap();
        let producer = fragment
            .placements
            .iter()
            .find(|g| g.placement_id == envelope.source_placement_id)
            .unwrap();
        assert_eq!(producer.kind_id.as_str(), "math/enclose");
        let inlet = fragment
            .connections
            .iter()
            .find(|c| {
                c.sink_placement_id == producer.placement_id && c.track == ConnectionTrack::Payload
            })
            .unwrap();
        assert_eq!(inlet.source_placement_id, witness.source_placement_id);
        assert_eq!(inlet.source_port_id, witness.source_port_id);
    }
    assert!(run.observations.iter().any(|sign| {
        sign.plan_id.as_ref() == Some(&run.plan.plan_id)
            && sign.active_play_id.is_some()
            && matches!(
                sign.kind,
                ObservationKind::PlanTerminal {
                    disposition: conduit_core::TerminalDisposition::Completed
                }
            )
    }));
    run
}

fn with_mode(source: &str, mode: &str) -> String {
    source.replace(INDEPENDENT_EQUALITY, mode)
}

#[test]
fn installed_enclosers_prove_disjoint_singleton_overlap_and_correlation() {
    expect_outcome(SOURCE, "different");
    let overlap = SOURCE.replace(
        "value:3,maximum-error:0",
        "value:pi,maximum-error:0.000000000001",
    );
    expect_outcome(&overlap, "indeterminate");
    expect_outcome(&with_mode(&overlap, "mathematical-equality(true)"), "equal");
    let singleton = SOURCE.replace(
        "value:pi,maximum-error:0.000000000001",
        "value:3,maximum-error:0",
    );
    expect_outcome(&singleton, "equal");
}

#[test]
fn installed_source_byte_identity_is_distinct_from_comparison_and_widths() {
    let identity = with_mode(SOURCE, "source-byte-identity(empty)");
    expect_outcome(&identity, "different bytes");
    let same_source = identity
        .replace(
            "value:3,maximum-error:0",
            "value:pi,maximum-error:0.000000000001",
        )
        .replace(
            "right: math/enclose(request={maximum-width:0.000001})",
            "right: math/enclose(request={maximum-width:0.00000001})",
        )
        .replace(
            "right-maximum-width:0.000001",
            "right-maximum-width:0.0000001",
        );
    expect_outcome(&same_source, "identical bytes");
    let stronger = same_source.replace("right-maximum-width:0.0000001", "right-maximum-width:0");
    let error = run_hosted(&stronger)
        .map(|_| ())
        .expect_err("non-singleton right operand must refuse the exact width");
    assert!(error.contains("detail: 5"), "{error}");
}

#[test]
fn installed_threshold_distinguishes_within_outside_and_straddling() {
    for (tolerance, outcome) in [
        ("0.15", "within"),
        ("0.1", "outside"),
        ("0.141592653589793238462643383279502884", "indeterminate"),
    ] {
        let mode =
            format!("within-absolute-tolerance({{same-source:false,tolerance:{tolerance}}})");
        expect_outcome(&with_mode(SOURCE, &mode), outcome);
    }
}

#[test]
fn installed_refusals_preserve_witness_width_and_correlation_boundaries() {
    let substituted = SOURCE.replace(
        "left-source.source >> compare.left-source",
        "right-source.source >> compare.left-source",
    );
    let error = run_hosted(&substituted)
        .map(|_| ())
        .expect_err("comparison must refuse");
    assert!(error.contains("not a fan-out"), "{error}");
    let correlation = with_mode(SOURCE, "mathematical-equality(true)");
    let tight = SOURCE.replace("left-maximum-width:0.000001", "left-maximum-width:0");
    for (source, detail) in [(&correlation, 2), (&tight, 4)] {
        let error = run_hosted(source)
            .map(|_| ())
            .expect_err("comparison must refuse");
        assert!(error.contains(&format!("detail: {detail}")), "{error}");
    }
}

#[test]
fn installed_comparison_distinguishes_decimal_from_its_represented_rational() {
    // Both producers use exact mathematical values. The second literal
    // denotes the rational of binary64 bits 0x3fb999999999999a.
    let source = SOURCE
        .replace(
            "value:pi,maximum-error:0.000000000001",
            "value:0.1,maximum-error:0",
        )
        .replace(
            "value:3,maximum-error:0",
            "value:0.1000000000000000055511151231257827021181583404541015625,maximum-error:0",
        );
    expect_outcome(&source, "different");
    expect_outcome(
        &with_mode(
            &source,
            "within-absolute-tolerance({same-source:false,tolerance:0.0000000000000001})",
        ),
        "within",
    );
}

fn ieee_source(member: &str) -> String {
    SOURCE
        .replace("(.source)", &format!("(.{member})"))
        .replace(
            "value:pi,maximum-error:0.000000000001",
            "value:0.1,maximum-error:0",
        )
        .replace(
            "value:3,maximum-error:0",
            "value:0.1,maximum-error:0.000000000000001",
        )
}

#[test]
fn installed_comparison_uses_actual_exact_and_ieee_back_endpoints() {
    use conduit_core::{
        ExactNumericWork, ExactRational, MathematicalValue, NumericalAlgorithm, NumericalTarget,
        PreparedNumericalRealization,
    };
    let exact =
        MathematicalValue::parse_literal("0.1", &mut ExactNumericWork::new(100_000_000)).unwrap();
    for (member, expected) in [
        ("source", "equal"),
        ("lower", "different"),
        ("upper", "different"),
    ] {
        let source = ieee_source(member);
        let run = expect_outcome(&source, expected);
        let certificates: Vec<_> = run
            .plan
            .fragments
            .iter()
            .flat_map(|f| &f.placements)
            .filter(|g| g.kind_id.as_str() == "math/realize")
            .map(|g| {
                PreparedNumericalRealization::from_property(
                    &g.realization_properties[0],
                    &mut ExactNumericWork::new(100_000_000),
                )
                .unwrap()
            })
            .collect();
        assert_eq!(certificates.len(), 2);
        assert!(certificates.iter().all(|c| c.source() == &exact));
        let rational = certificates
            .iter()
            .find(|c| c.algorithm() == NumericalAlgorithm::ExactRational)
            .unwrap();
        assert_eq!(rational.maximum_error(), ExactRational::ZERO);
        let floating = certificates
            .iter()
            .find(|c| {
                matches!(
                    c.algorithm(),
                    NumericalAlgorithm::Binary64 {
                        rounding: conduit_core::Binary64Rounding::NearestTiesEven
                    }
                )
            })
            .unwrap();
        let NumericalTarget::Binary64(algorithm) = floating.target() else {
            panic!("actual IEEE Back")
        };
        assert_eq!(algorithm.target().bits(), 0x3fb999999999999a);
        let represented = ExactRational::from_binary64(
            algorithm.target(),
            &mut ExactNumericWork::new(100_000_000),
        )
        .unwrap();
        assert_ne!(Some(represented), exact.as_rational());
        assert_ne!(floating.maximum_error(), ExactRational::ZERO);
        if member != "source" {
            for (tolerance, outcome) in [
                ("0.0000000000000001", "within"),
                ("0.000000000000000001", "outside"),
            ] {
                expect_outcome(&with_mode(&source, &format!("within-absolute-tolerance({{same-source:false,tolerance:{tolerance}}})")), outcome);
            }
        }
    }
}

#[test]
fn installed_command_retains_the_typed_outcome_and_both_witness_cords() {
    use std::{fs, path::PathBuf, process::Command};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let root = std::env::temp_dir().join(format!(
        "conduit-enclosure-comparison-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let root = Scratch(root);
    let source = root.0.join("main.conduit");
    fs::write(&source, SOURCE).unwrap();
    let artifacts = root.0.join("artifacts");
    let binary = env!("CARGO_BIN_EXE_conduit");
    let result = Command::new(binary)
        .arg("run")
        .arg(source)
        .arg("--artifacts")
        .arg(&artifacts)
        .args(["--routed-bytes", "67108864"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let path = artifacts.join("routes.json");
    let inspected = Command::new(binary)
        .arg("inspect")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        inspected.status.success(),
        "{}",
        String::from_utf8_lossy(&inspected.stderr)
    );

    let artifact: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let inventory = &artifact["inventory"];
    assert_eq!(inventory["source"], SOURCE);
    assert!(inventory["gap"].is_null());
    let fragment = &inventory["play"]["plan"]["fragments"][0];
    let comparator = fragment["placements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|placement| placement["kind_id"] == "math/compare-enclosures")
        .unwrap();
    let connections = fragment["connections"].as_array().unwrap();
    let routes = inventory["routes"].as_array().unwrap();
    let payloads = connections
        .iter()
        .filter(|cord| {
            cord["sink_placement_id"] == comparator["placement_id"] && cord["track"] == "payload"
        })
        .collect::<Vec<_>>();
    assert_eq!(payloads.len(), 4);
    let emitted = routes
        .iter()
        .find(|route| route["producer"] == comparator["placement_id"] && route["port"] == "result")
        .unwrap();
    let sequence = emitted["kernel_sequence"].as_u64().unwrap();
    for cord in payloads {
        let routed = routes
            .iter()
            .find(|route| route["target"]["Cord"] == cord["connection_id"])
            .unwrap();
        assert!(routed["kernel_sequence"].as_u64().unwrap() < sequence);
    }
    let bytes = serde_json::from_value::<Vec<u8>>(emitted["bytes"].clone()).unwrap();
    let value = conduit_core::validate_canonical_structured_value(&bytes).unwrap();
    assert_eq!(value.variant_tag().unwrap(), "proved-different");
}
