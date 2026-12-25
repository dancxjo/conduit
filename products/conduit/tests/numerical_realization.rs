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
    (work, backing): (u64, u64),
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
    let point = MathematicalValue::parse_literal(
        "0.3",
        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
    )
    .unwrap();
    let backing = PreparedNumericalRealization::closed_retained_payload_bound(&point, exact) as u64;
    for (value, legacy, policy, expected) in [
        (
            "0.3",
            "1",
            explicit_demand(
                "inherited(empty)",
                "unrestricted(empty)",
                "any(empty)",
                "any(empty)",
                "refuse(empty)",
                "canonical-certificate-replay(empty)",
                (1, backing),
            ),
            exact,
        ),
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
                (100_000_000, 2_000_000),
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
                (100_000_000, 2_000_000),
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
                (100_000_000, 2_000_000),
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
            (100_000_000, 2_000_000),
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

#[test]
fn fresh_inspector_replays_the_sealed_demand_and_refuses_resealed_false_claim() {
    use conduit_core::*;
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!(
        "conduit-numeric-demand-inspect-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = Scratch(root);
    let source = root.0.join("main.conduit");
    let artifacts = root.0.join("artifacts");
    let demand = explicit_demand(
        "inherited(empty)",
        "represented({lower:0,upper:1})",
        "binary64(empty)",
        "nearest_ties_even(empty)",
        "refuse(empty)",
        "canonical-certificate-replay(empty)",
        (100_000_000, 2_000_000),
    );
    fs::write(&source, demand_source("0.3", "1", &demand)).unwrap();
    let binary = env!("CARGO_BIN_EXE_conduit");
    let result = Command::new(binary)
        .arg("run")
        .arg(&source)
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
    let path = fs::read_dir(&artifacts)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("plan-")
        })
        .unwrap();
    let inspected = Command::new(binary)
        .args(["inspect"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        inspected.status.success(),
        "{}",
        String::from_utf8_lossy(&inspected.stderr)
    );
    let report = String::from_utf8(inspected.stdout).unwrap();
    assert!(
        report.contains("numerical demand verified")
            && report.contains("explicit refinement of checked request")
            && report.contains("independently certified error")
            && report.contains("represented [0/1..1/1]"),
        "{report}"
    );
    let artifact: conduit_observatory::PlanArtifact =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let old = artifact.plan;
    let strict = conduit::execute_hosted_plot(
        &demand_source("0.3", "1", ",numerical-demand=precision-only(exact(empty))"),
        &mut Vec::new(),
    )
    .unwrap();
    let strong = strict
        .plan
        .fragments
        .iter()
        .flat_map(|f| &f.placements)
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
        .unwrap()
        .configuration
        .iter()
        .find(|e| e.key == NUMERICAL_DEMAND_KEY)
        .unwrap()
        .clone();
    let mut fragments = old.fragments.clone();
    let placement = fragments
        .iter_mut()
        .flat_map(|f| &mut f.placements)
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
        .unwrap();
    *placement
        .configuration
        .iter_mut()
        .find(|e| e.key == NUMERICAL_DEMAND_KEY)
        .unwrap() = strong;
    // The new identity is hashes of real canonical structured config, but that
    // cannot turn a different actual error into a certificate of exactness.
    let forged = seal_plan_with_activation_entries(
        PlotIdentity {
            source_document_id: old.source_document_id,
            checked_plot_id: old.checked_plot_id,
            expanded_plot_id: old.expanded_plot_id,
        },
        old.completion_policy,
        old.realization_backs,
        old.activations,
        fragments,
    );
    assert!(verify_plan(&forged));
    assert_ne!(forged.plan_id, old.plan_id);
    let forged = conduit_observatory::PlanArtifact {
        schema: conduit_observatory::PLAN_ARTIFACT_SCHEMA.into(),
        plan: forged,
    };
    conduit_observatory::validate_plan_artifact(&forged).unwrap();
    let path = root.0.join("resealed.json");
    fs::write(&path, serde_json::to_vec(&forged).unwrap()).unwrap();
    let inspected = Command::new(binary)
        .arg("inspect")
        .arg(&path)
        .output()
        .unwrap();
    assert!(!inspected.status.success());
    assert!(inspected.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&inspected.stderr).contains("ToleranceExceeded"),
        "{}",
        String::from_utf8_lossy(&inspected.stderr)
    );
}

fn consuming_source(first: &str, second: Option<&str>) -> String {
    let second=second.map_or_else(String::new,|policy|format!(" second: face/numerical-result(label=\"Second\",numerical-demand={policy})\n value.result >> second.input\n"));
    format!("plot main {{\n value: math/realize(request={{value:0.3,maximum-error:1}})\n first: face/numerical-result(label=\"First\",numerical-demand={first})\n value.result >> first.input\n{second}}}.\n")
}
#[test]
fn ordinary_consuming_fores_select_one_cumulative_realization_without_producer_knobs() {
    use conduit_core::*;
    let source = consuming_source(
        "precision-only(exact(empty))",
        Some("precision-only(absolute(0.000000000000001))"),
    );
    let mut output = vec![];
    let execution = conduit::execute_hosted_plot(&source, &mut output).unwrap();
    assert!(verify_plan(&execution.plan));
    let [fragment] = execution.plan.fragments.as_slice() else {
        panic!("local actual fragment")
    };
    let producers = fragment
        .placements
        .iter()
        .filter(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
        .collect::<Vec<_>>();
    assert_eq!(producers.len(), 1);
    let producer = producers[0];
    let cert = PreparedNumericalRealization::from_property(
        &producer.realization_properties[0],
        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
    )
    .unwrap();
    assert_eq!(cert.algorithm(), NumericalAlgorithm::ExactRational);
    let (_, own) = conduit_semantic_catalog::numerical_realize_configuration(
        producer.kind_contract_revision.as_str(),
        &producer.configuration,
        &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
    )
    .unwrap();
    assert_eq!(own, NumericalDemandPolicy::Inherited);
    let verified = conduit_planner::validate_numerical_consumer_fragment(fragment).unwrap();
    assert_eq!(verified.len(), 2);
    assert!(verified.iter().all(|v| v.producer == producer.gear_id
        && v.cumulative_error == ExactRational::ZERO
        && v.certified_error == ExactRational::ZERO));
    let presented=execution.observations.iter().filter(|o|matches!(&o.kind,ObservationKind::ValuePresented{value,..} if value.encoded==conduit_semantic_catalog::numerical_result_value(&cert).unwrap().canonical_bytes().unwrap())).count();
    assert_eq!(presented, 2);
}

#[test]
fn conflicting_consuming_fores_and_missing_direct_route_refuse_before_play() {
    let policy = |family: &str, range: &str| {
        format!("explicit({{precision:inherited(empty),range:{range},representation:{family}(empty),rounding:any(empty),overflow:refuse(empty),reproducibility:canonical-certificate-replay(empty),budget:{{work:100000000,backing:2000000}}}})")
    };
    // Incompatible represented ranges still refuse, since the exact source
    // cannot yield a certificate in the second range. Different supported
    // representation families are no longer a shared conflict if independently
    // selected physical Cords can both be admitted (#6128).
    let first = policy("any", "represented({lower:0,upper:1})");
    let second = policy("any", "represented({lower:2,upper:3})");
    let mut output = vec![];
    let error = conduit::execute_hosted_plot(&consuming_source(&first, Some(&second)), &mut output)
        .map(|_| ())
        .expect_err("out of range");
    assert!(error.contains("Range"), "{error}");
    assert!(output.is_empty());
    let source="plot main {\n consumer: face/numerical-result(label=\"Exact\",numerical-demand=precision-only(exact(empty)))\n}.\n";
    let mut output = vec![];
    let error = conduit::execute_hosted_plot(source, &mut output)
        .map(|_| ())
        .expect_err("unbound consuming requirement");
    assert!(error.contains("unbound explicit consumer input"), "{error}");
    assert!(output.is_empty());
}

#[test]
fn fresh_inspector_replays_actual_routed_consumer_and_refuses_resealed_missing_cord() {
    use conduit_core::*;
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!(
        "conduit-routed-demand-inspect-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = Scratch(root);
    let source = root.0.join("main.conduit");
    let artifacts = root.0.join("artifacts");
    fs::write(
        &source,
        consuming_source("precision-only(exact(empty))", None),
    )
    .unwrap();
    let binary = env!("CARGO_BIN_EXE_conduit");
    let result = Command::new(binary)
        .arg("run")
        .arg(&source)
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
    let path = fs::read_dir(&artifacts)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("plan-")
        })
        .unwrap();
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
    let rendered = String::from_utf8(inspected.stdout).unwrap();
    assert!(
        rendered.contains("numerical consumer demand verified consuming gear main/first via Cord")
            && rendered.contains("cumulative absolute limit 0/1 independently certified error 0/1"),
        "{rendered}"
    );
    let original: conduit_observatory::PlanArtifact =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let old = original.plan;
    // These are genuine canonically resealed structural modifications of the
    // actual successful artifact. Do not confuse them with a live execution.
    for (revision, reason) in [
        (
            "numeric-result/face@1",
            "historic numerical Face must have just its label",
        ),
        (
            "numeric-result/face@99",
            "unrecognized numerical consuming Face revision",
        ),
        (
            "numeric-result/face@2",
            "numeric consuming Face differs from its checked demand Fore",
        ),
    ] {
        let mut fragments = old.fragments.clone();
        let face = fragments[0]
            .placements
            .iter_mut()
            .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND)
            .unwrap();
        face.kind_contract_revision = revision.into();
        // Remove only the checked law, leaving actual explicit consumer config.
        face.semantic_contract.laws.retain(|law| {
            !matches!(law,
            KindSemanticLaw::RealizationRequirement { property_profile, .. }
            if *property_profile == numerical_consumer_demand_profile())
        });
        let changed = seal_plan_with_activation_entries(
            PlotIdentity {
                source_document_id: old.source_document_id.clone(),
                checked_plot_id: old.checked_plot_id.clone(),
                expanded_plot_id: old.expanded_plot_id.clone(),
            },
            old.completion_policy,
            old.realization_backs.clone(),
            old.activations.clone(),
            fragments,
        );
        assert!(verify_plan(&changed));
        let altered = conduit_observatory::PlanArtifact {
            schema: conduit_observatory::PLAN_ARTIFACT_SCHEMA.into(),
            plan: changed,
        };
        conduit_observatory::validate_plan_artifact(&altered).unwrap();
        let file = root
            .0
            .join(format!("retag-{}.json", revision.replace('/', "-")));
        fs::write(&file, serde_json::to_vec(&altered).unwrap()).unwrap();
        let refused = Command::new(binary)
            .arg("inspect")
            .arg(file)
            .output()
            .unwrap();
        assert!(!refused.status.success() && refused.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains(reason),
            "{revision}: {}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }
    let mut fragments = old.fragments.clone();
    let [fragment] = fragments.as_mut_slice() else {
        panic!("one local fragment")
    };
    let id = fragment
        .placements
        .iter()
        .find(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_FACE_KIND)
        .unwrap()
        .placement_id
        .clone();
    fragment
        .connections
        .retain(|cord| cord.sink_placement_id != id);
    let changed = seal_plan_with_activation_entries(
        PlotIdentity {
            source_document_id: old.source_document_id,
            checked_plot_id: old.checked_plot_id,
            expanded_plot_id: old.expanded_plot_id,
        },
        old.completion_policy,
        old.realization_backs,
        old.activations,
        fragments,
    );
    assert!(verify_plan(&changed));
    let altered = conduit_observatory::PlanArtifact {
        schema: conduit_observatory::PLAN_ARTIFACT_SCHEMA.into(),
        plan: changed,
    };
    conduit_observatory::validate_plan_artifact(&altered).unwrap();
    let file = root.0.join("missing-cord.json");
    fs::write(&file, serde_json::to_vec(&altered).unwrap()).unwrap();
    let inspected = Command::new(binary)
        .arg("inspect")
        .arg(file)
        .output()
        .unwrap();
    assert!(!inspected.status.success());
    assert!(inspected.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&inspected.stderr).contains("consumer Cord missing"),
        "{}",
        String::from_utf8_lossy(&inspected.stderr)
    );
}

fn independent_policy(precision: &str, family: &str) -> String {
    format!("explicit({{precision:{precision},range:unrestricted(empty),representation:{family}(empty),rounding:any(empty),overflow:refuse(empty),reproducibility:canonical-certificate-replay(empty),budget:{{work:100000000,backing:2000000}}}})")
}
fn independent_source() -> String {
    consuming_source(
        &independent_policy("exact(empty)", "exact_rational"),
        Some(&independent_policy(
            "absolute(0.000000000000001)",
            "binary64",
        )),
    )
}
#[test]
fn one_authored_producer_selects_distinct_physical_realizations_for_direct_cords() {
    use conduit_core::*;
    let source = independent_source();
    let mut output = Vec::new();
    let execution = conduit::execute_hosted_plot(&source, &mut output).unwrap();
    assert_eq!(execution.authored_source, source);
    assert!(verify_plan(&execution.plan));
    let [fragment] = execution.plan.fragments.as_slice() else {
        panic!("closed local fragment")
    };
    let producers = fragment
        .placements
        .iter()
        .filter(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
        .collect::<Vec<_>>();
    assert_eq!(producers.len(), 2);
    assert_eq!(producers[0].gear_id, producers[1].gear_id);
    assert_eq!(producers[0].gear_id.as_str(), "main/value");
    assert_ne!(producers[0].placement_id, producers[1].placement_id);
    assert_eq!(producers[0].configuration, producers[1].configuration);
    assert_eq!(producers[0].source_span, producers[1].source_span);
    assert_eq!(fragment.connections.len(), 2);
    let checked = conduit_plot::canonical_source_document_id(&source);
    assert_eq!(execution.source_document_id, checked);
    let verified = conduit_planner::validate_numerical_consumer_fragment(fragment).unwrap();
    assert_eq!(verified.len(), 2);
    for evidence in verified {
        let realized = producers
            .iter()
            .find(|p| p.placement_id == evidence.producer_placement)
            .unwrap();
        let cert = PreparedNumericalRealization::from_property(
            &realized.realization_properties[0],
            &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
        )
        .unwrap();
        let (request, policy) = conduit_semantic_catalog::numerical_realize_configuration(
            realized.kind_contract_revision.as_str(),
            &realized.configuration,
            &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
        )
        .unwrap();
        assert_eq!(policy, NumericalDemandPolicy::Inherited);
        assert_eq!(cert.source(), request.source());
        assert_eq!(
            cert.source(),
            &MathematicalValue::parse_literal(
                "0.3",
                &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK)
            )
            .unwrap()
        );
        let label = if evidence.consumer.as_str() == "main/first" {
            assert_eq!(cert.algorithm(), NumericalAlgorithm::ExactRational);
            assert_eq!(cert.maximum_error(), ExactRational::ZERO);
            "First"
        } else {
            assert_eq!(
                cert.algorithm(),
                NumericalAlgorithm::Binary64 {
                    rounding: Binary64Rounding::NearestTiesEven
                }
            );
            // Independent exact arithmetic: 3/10 minus its nearest binary64
            // denotation is exactly 1/90071992547409920, not the demand bound.
            let expected = ExactRational::ratio(
                1,
                90071992547409920,
                &mut ExactNumericWork::new(NUMERICAL_DEMAND_MAX_WORK),
            )
            .unwrap();
            assert_eq!(cert.maximum_error(), expected);
            "Second"
        };
        let bytes = conduit_semantic_catalog::numerical_result_value(&cert)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        assert!(execution.observations.iter().any(|o|matches!(&o.kind,ObservationKind::ValuePresented{label:actual,value} if actual.as_str()==label&&value.encoded==bytes)));
        assert!(fragment
            .connections
            .iter()
            .any(|c| c.connection_id == evidence.connection_id
                && c.source_placement_id == realized.placement_id));
    }
}
#[test]
fn independent_cord_unavailable_tolerance_or_width_refuses_before_play() {
    let exact = independent_policy("exact(empty)", "exact_rational");
    let impossible = independent_policy("exact(empty)", "binary64");
    let mut output = Vec::new();
    let error =
        conduit::execute_hosted_plot(&consuming_source(&exact, Some(&impossible)), &mut output)
            .map(|_| ())
            .expect_err("exact tolerance unavailable in Binary64");
    assert!(error.contains("ToleranceExceeded"), "{error}");
    assert!(output.is_empty());
    // Use mathematically exact decimal thresholds surrounding the independently
    // derived error, not a production-generated request or a float comparison.
    for (literal, numerator, accepted) in [
        ("0.000000000000000011", 11, false),
        ("0.000000000000000012", 12, true),
    ] {
        let mut work = conduit_core::ExactNumericWork::new(conduit_core::NUMERICAL_DEMAND_MAX_WORK);
        let expected =
            conduit_core::ExactRational::ratio(numerator, 1_000_000_000_000_000_000, &mut work)
                .unwrap();
        assert_eq!(
            conduit_core::MathematicalValue::parse_literal(literal, &mut work)
                .unwrap()
                .as_rational(),
            Some(expected)
        );
        let source = independent_source().replace("0.000000000000001", literal);
        let mut threshold_output = Vec::new();
        let result = conduit::execute_hosted_plot(&source, &mut threshold_output);
        if accepted {
            assert!(result.is_ok());
        } else {
            let why = result
                .map(|_| ())
                .expect_err("threshold below exact represented difference");
            assert!(why.contains("ToleranceExceeded"), "{why}");
            assert!(threshold_output.is_empty());
        }
    }
    let width = independent_policy("inherited(empty)", "outward_i64");
    let source =
        consuming_source(&exact, Some(&width)).replace("value:0.3", "value:100000000000000000000");
    let error = conduit::execute_hosted_plot(&source, &mut output)
        .map(|_| ())
        .expect_err("i64 bounds unavailable");
    assert!(
        error.contains("second") && error.contains("no eligible"),
        "{error}"
    );
    assert!(output.is_empty());
    let fallback = source.replace(&width, "precision-only(absolute(1))");
    let execution = conduit::execute_hosted_plot(&fallback, &mut output).unwrap();
    assert_eq!(
        execution.plan.fragments[0]
            .placements
            .iter()
            .filter(|g| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
            .count(),
        1
    );
    assert!(
        execution
            .observations
            .iter()
            .filter(|o| matches!(&o.kind, ObservationKind::ValuePresented { .. }))
            .count()
            == 2
    );
}
#[test]
fn fresh_split_routes_require_each_original_cord_and_its_exact_certified_value() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!(
        "conduit-split-numerical-routes-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = Scratch(root);
    let source = root.0.join("main.conduit");
    let artifacts = root.0.join("artifacts");
    fs::write(&source, independent_source()).unwrap();
    let binary = env!("CARGO_BIN_EXE_conduit");
    let run = Command::new(binary)
        .arg("run")
        .arg(&source)
        .arg("--artifacts")
        .arg(&artifacts)
        .args(["--routed-bytes", "67108864"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let packet = artifacts.join("routes.json");
    let inspect = |file: &std::path::Path| {
        Command::new(binary)
            .arg("inspect")
            .arg(file)
            .output()
            .unwrap()
    };
    let fresh = inspect(&packet);
    assert!(
        fresh.status.success(),
        "{}",
        String::from_utf8_lossy(&fresh.stderr)
    );
    let rendered = String::from_utf8(fresh.stdout).unwrap();
    assert_eq!(
        rendered
            .matches("numerical alternative verified original gear main/value physical placement")
            .count(),
        2
    );
    assert!(rendered.contains("ExactRational") && rendered.contains("Binary64"));
    // Use actual canonical packet serialization order, preserve all untouched
    // bytes, and recompute the real digest after omission or changed payload.
    let original = fs::read_to_string(&packet).unwrap();
    let artifact: serde_json::Value = serde_json::from_str(&original).unwrap();
    let schema = artifact["schema"].as_str().unwrap();
    let (_, tail) = original.split_once("\"inventory\":").unwrap();
    let (payload, _) = tail.rsplit_once(",\"digest\":").unwrap();
    assert_eq!(
        artifact["digest"],
        serde_json::to_value(conduit_core::semantic_digest(schema, payload.as_bytes())).unwrap()
    );
    let (head, records) = payload.rsplit_once("\"routes\":[").unwrap();
    let records = records.strip_suffix("]}").unwrap();
    let starts = records
        .match_indices("{\"kernel_sequence\":")
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(starts.len(), 2);
    let omitted = format!("{head}\"routes\":[{}]}}", &records[starts[1]..]);
    // Swap actual retained encoded payloads but retain the original physical
    // producer and Cord identity. Only semantic recomputation can catch that.
    let split = starts[1] - 1;
    let first = &records[..split];
    let second = &records[starts[1]..];
    fn prefix(record: &str) -> (&str, &str) {
        record.rsplit_once("\"bytes\":").unwrap()
    }
    let (first_head, first_value) = prefix(first);
    let (second_head, second_value) = prefix(second);
    let swapped=format!("{head}\"routes\":[{first_head}\"bytes\":{second_value},{second_head}\"bytes\":{first_value}]}}");
    for (name, changed, reason) in [
        ("omitted", omitted, "exactly one retained Value"),
        (
            "swapped",
            swapped,
            "differs from selected certified receipt",
        ),
    ] {
        let digest =
            serde_json::to_string(&conduit_core::semantic_digest(schema, changed.as_bytes()))
                .unwrap();
        let f = root.0.join(format!("{name}.json"));
        fs::write(
            &f,
            format!(r#"{{"schema":"{schema}","inventory":{changed},"digest":{digest}}}"#),
        )
        .unwrap();
        let refused = inspect(&f);
        assert!(
            !refused.status.success() && refused.stdout.is_empty(),
            "{name}"
        );
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains(reason),
            "{name}: {}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }

    // Start with the actual broad completed Play. These adversarial artifacts
    // are canonical reseals only, not a claim of their live execution.
    let original_play: conduit_observatory::PlayArtifact =
        serde_json::from_value(artifact["inventory"]["play"].clone()).unwrap();
    let original_play_json = serde_json::to_string(&original_play).unwrap();
    assert!(payload.starts_with(&format!("{{\"play\":{original_play_json},")));
    for (name, reason) in [
        (
            "duplicate-capability",
            "duplicate or unsupported physical numerical realization count",
        ),
        (
            "rekeyed-placement",
            "orphan or noncanonical numerical physical placement",
        ),
        (
            "counterfeit-offer",
            "planned numerical offer differs from initialized std Back",
        ),
        (
            "false-source-span",
            "changed authored producer or certificate",
        ),
    ] {
        use conduit_core::*;
        let mut altered_play = original_play.clone();
        let mut fragments = original_play.plan.fragments.clone();
        let indexes = fragments[0]
            .placements
            .iter()
            .enumerate()
            .filter(|(_, g)| g.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let [first, second] = indexes.as_slice() else {
            panic!("actual two physical producers")
        };
        let old_id = fragments[0].placements[*second].placement_id.clone();
        let mut new_id = None;
        match name {
            "duplicate-capability" => {
                fragments[0].placements[*second].capability_id =
                    fragments[0].placements[*first].capability_id.clone()
            }
            "rekeyed-placement" => {
                new_id = Some(PlacementId::from(
                    "1111111111111111111111111111111111111111111111111111111111111111",
                ))
            }
            "counterfeit-offer" => {
                let forged = &mut fragments[0].placements[*second];
                forged.capability_id = "counterfeit/numerical-offer@1".into();
                forged.artifact_id = "counterfeit/numerical-artifact@1".into();
                new_id = Some(conduit_planner::checked_placement_identity(
                    &original_play.plan.checked_plot_id,
                    &forged.gear_id,
                    &forged.host_id,
                    &forged.capability_id,
                ));
            }
            _ => {
                fragments[0].placements[*first].source_span = None;
                fragments[0].placements[*second].source_span = None;
            }
        }
        if let Some(ref new) = new_id {
            assert_ne!(new, &old_id);
            // Re-key every linked canonical placement field in the exact
            // fragment, including startup/expected Sign/terminal references.
            let encoded = serde_json::to_string(&fragments[0]).unwrap();
            let changed = encoded.replace(
                &format!("\"{}\"", old_id.as_str()),
                &format!("\"{}\"", new.as_str()),
            );
            fragments[0] = serde_json::from_str(&changed).unwrap();
            assert_eq!(fragments[0].placements[*second].placement_id, *new);
            for report in &mut altered_play.play.placements {
                if report.placement_id == old_id {
                    report.placement_id = new.clone();
                }
            }
        }
        let plan = &original_play.plan;
        altered_play.plan = seal_plan_with_activation_entries(
            PlotIdentity {
                source_document_id: plan.source_document_id.clone(),
                checked_plot_id: plan.checked_plot_id.clone(),
                expanded_plot_id: plan.expanded_plot_id.clone(),
            },
            plan.completion_policy,
            plan.realization_backs.clone(),
            plan.activations.clone(),
            fragments,
        );
        altered_play.identity = bind_active_play(
            &altered_play.plan.plan_id,
            &altered_play.identity.host_id,
            &altered_play.identity.boot_id,
            altered_play.identity.play_sequence,
        );
        altered_play.play.plan_id = altered_play.plan.plan_id.clone();
        altered_play.play.active_play_id = altered_play.identity.active_play_id.clone();
        assert_ne!(altered_play.plan.plan_id, original_play.plan.plan_id);
        assert_eq!(
            altered_play.plan.source_document_id,
            original_play.plan.source_document_id
        );
        assert_eq!(
            altered_play.plan.checked_plot_id,
            original_play.plan.checked_plot_id
        );
        assert_eq!(
            altered_play.plan.expanded_plot_id,
            original_play.plan.expanded_plot_id
        );
        conduit_observatory::validate_play_artifact(&altered_play).unwrap();
        let mut changed = payload.replacen(
            &original_play_json,
            &serde_json::to_string(&altered_play).unwrap(),
            1,
        );
        if let Some(ref new) = new_id {
            changed = changed.replace(
                &format!("\"producer\":\"{}\"", old_id.as_str()),
                &format!("\"producer\":\"{}\"", new.as_str()),
            );
            let check: serde_json::Value = serde_json::from_str(&changed).unwrap();
            assert!(check["routes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["producer"].as_str() == Some(new.as_str())));
        }
        let digest = serde_json::to_string(&semantic_digest(schema, changed.as_bytes())).unwrap();
        let file = root.0.join(format!("{name}.json"));
        fs::write(
            &file,
            format!(r#"{{"schema":"{schema}","inventory":{changed},"digest":{digest}}}"#),
        )
        .unwrap();
        let refused = inspect(&file);
        assert!(
            !refused.status.success() && refused.stdout.is_empty(),
            "{name}"
        );
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains(reason),
            "{name}: {}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }
    assert_eq!(fs::read_to_string(packet).unwrap(), original);
}
