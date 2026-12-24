//! Declared-input composition, independent of physical sensor qualification.
use conduit_ai::ConfidencePermille;
use conduit_core::{
    BoundedResourceRef, ExactNumericWork, ExactRational, MathematicalValue, NumericalAlgorithm,
    PreparedNumericalRealization, Quantity, RationalQuantity, ResourceClassId, ResourceExtent,
    ResourceLifetime, ResourceSemanticIdentity, ResourceVersionIdentity, TemporalInstant,
    TemporalScale, Unit,
};
use conduit_data::observation_uncertainty::*;
use conduit_data::{
    tensor_content_digest, CalibrationTransform, CoordinateAxisName, CoordinateFrame,
    MeasurementSample, ObservationProvenance, ObservationValue, ScientificObservation,
    ScientificObservationIdentity, TensorAxis, TensorAxisRole, TensorBacking, TensorElement,
    TensorValue,
};
use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence, NativeRustBinding};

fn q(literal: &str) -> Quantity {
    Quantity::parse_plot_literal(literal).unwrap()
}
fn work() -> ExactNumericWork {
    ExactNumericWork::new(100_000_000)
}
fn limit() -> RationalQuantity {
    RationalQuantity::from_quantity(q("0.000001m"), &mut work()).unwrap()
}

fn matrix(bits: u32, shape: &[u64]) -> TensorValue {
    let bytes = bits.to_le_bytes();
    TensorValue {
        element: TensorElement::F32,
        dimensions: BoundedSequence::try_from_iter(shape.iter().copied()).unwrap(),
        axes: BoundedSequence::try_from_iter(shape.iter().map(|_| TensorAxis {
            role: TensorAxisRole::SpatialCoordinate,
            identity: None,
            unit: None,
        }))
        .unwrap(),
        backing: TensorBacking::Inline(BoundedBytes::new(&bytes).unwrap()),
        content_digest: tensor_content_digest(&bytes),
    }
}
struct Declaration {
    sample: MeasurementSample,
    observation: ScientificObservation,
    calibration: CalibrationTransform,
    source: CoordinateFrame,
    target: CoordinateFrame,
}
impl Declaration {
    fn new(ticks: u64) -> Self {
        let sample = MeasurementSample {
            value: q("0.3m"),
            uncertainty: Some(q("0.05m")),
            observed_at: TemporalInstant {
                ticks,
                scale: TemporalScale::Milliseconds,
                clock_basis: "declared-clock".into(),
                resolution_ticks: 1,
                uncertainty_ticks: 0,
            }
            .try_into()
            .unwrap(),
        };
        let tensor = distance_payload(&sample, q("0.01m")).unwrap();
        let reference = BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest(tensor.content_digest),
            content_profile: DECLARED_DISTANCE.into(),
            access_class: ResourceClassId::from("declared/read@1"),
            extent: ResourceExtent {
                bytes: tensor.byte_count().unwrap(),
                items: None,
            },
            lifetime: ResourceLifetime {
                version: ResourceVersionIdentity::from_digest([2; 32]),
                expires_at: None,
            },
        };
        let observation = ScientificObservation {
            identity: [1; 32],
            semantic_kind: DECLARED_DISTANCE.into(),
            clock_identity: Some("declared-clock".into()),
            coordinate_frame: Some("raw".into()),
            value: ObservationValue::tensor(tensor).unwrap(),
            provenance: ObservationProvenance::measured(DECLARED_DISTANCE.into(), reference)
                .unwrap(),
        };
        let frame = |name: &str| CoordinateFrame {
            identity: name.into(),
            unit: Unit::Meter,
            axes: BoundedSequence::try_from_iter([CoordinateAxisName::new("x".into()).unwrap()])
                .unwrap(),
        };
        let calibration = CalibrationTransform {
            identity: "scale/2".into(),
            source_frame: "raw".into(),
            target_frame: "scaled".into(),
            linear: matrix(0x4000_0000, &[1, 1]),
            translation: matrix(0, &[1]),
            calibration_sources: BoundedSequence::try_from_iter([
                ScientificObservationIdentity::new([3; 32]).unwrap(),
            ])
            .unwrap(),
            method_profile: DOUBLE_DISTANCE.into(),
        };
        Self {
            sample,
            observation,
            calibration,
            source: frame("raw"),
            target: frame("scaled"),
        }
    }
    fn input(&self) -> DistanceInput<'_> {
        DistanceInput {
            sample: &self.sample,
            resolution: q("0.01m"),
            observation: &self.observation,
            calibration: &self.calibration,
            source_frame: &self.source,
            target_frame: &self.target,
        }
    }
}

#[test]
fn exact_repeated_reading_doubles_the_whole_bound_before_rounding() {
    let declaration = Declaration::new(42);
    let scaled = declaration.input().scale_twice().unwrap();
    assert_eq!(scaled.input().sample.value, q("0.3m"));
    assert_eq!(scaled.input().sample.uncertainty, Some(q("0.05m")));
    assert_eq!(scaled.sample().observed_at, declaration.sample.observed_at);
    assert_eq!(scaled.sample().value, q("0.6m"));
    assert_eq!(scaled.sample().uncertainty, Some(q("0.10m")));
    assert_eq!(scaled.resolution(), q("0.02m"));
    let ObservationProvenance::Derived(p) = &scaled.derived().provenance else {
        panic!("missing lineage")
    };
    assert_eq!(p.source_observations().len(), 1);
    assert_eq!(
        p.source_observations().as_slice()[0].get(),
        &declaration.observation.identity
    );
    assert_eq!(p.transform_identity(), "scale/2");
    let mut budget = work();
    let receipt = scaled.project(limit(), &mut budget).unwrap();
    scaled.verify(&receipt, limit(), &mut budget).unwrap();
    assert_eq!(receipt.observation(), scaled.derived().identity);
    assert_eq!(receipt.numeric().target().coordinate().bits(), 0x3f19_999a);
    assert_eq!(
        receipt.numeric().error().maximum(),
        ExactRational::ratio(1, 41943040, &mut work()).unwrap()
    );
    assert_eq!(scaled.sample().uncertainty, Some(q("0.10m")));
    let other_limit = RationalQuantity::from_quantity(q("0.001m"), &mut work()).unwrap();
    assert_eq!(
        scaled.verify(&receipt, other_limit, &mut work()),
        Err(Refusal::ForeignProjection)
    );
    let wrong_unit = RationalQuantity::from_quantity(q("0.001s"), &mut work()).unwrap();
    assert!(matches!(
        scaled.project(wrong_unit, &mut work()),
        Err(Refusal::Projection(_))
    ));
    let zero = RationalQuantity::from_quantity(q("0m"), &mut work()).unwrap();
    assert!(scaled.project(zero, &mut work()).is_err());
    assert!(scaled
        .project(limit(), &mut ExactNumericWork::new(0))
        .is_err());
}

#[test]
fn equal_nominals_cannot_transfer_time_lineage_or_calibration() {
    let original = Declaration::new(42);
    let scaled = original.input().scale_twice().unwrap();
    let receipt = scaled.project(limit(), &mut work()).unwrap();
    let mut another = Declaration::new(42);
    another.observation.identity = [4; 32];
    let mut recalibrated = Declaration::new(42);
    recalibrated.calibration.identity = "scale/reissued".into();
    for other in [another, recalibrated, Declaration::new(43)] {
        let other = other.input().scale_twice().unwrap();
        assert_eq!(other.sample().value, scaled.sample().value);
        assert_eq!(
            other.verify(&receipt, limit(), &mut work()),
            Err(Refusal::ForeignObservation)
        );
    }
}

#[test]
fn invalid_metadata_and_nonmatching_payloads_fail_closed() {
    for (uncertainty, why) in [
        (None, Refusal::MissingBound),
        (Some("-0.05m"), Refusal::NegativeBound),
        (Some("1s"), Refusal::UnitOrRole),
        (Some("1°C"), Refusal::UnitOrRole),
        (Some("0.04m"), Refusal::Payload),
    ] {
        let mut d = Declaration::new(42);
        d.sample.uncertainty = uncertainty.map(q);
        assert_eq!(d.input().scale_twice().err(), Some(why));
    }
    let mut d = Declaration::new(42);
    d.observation.identity = [0; 32];
    assert_eq!(d.input().scale_twice().err(), Some(Refusal::Lineage));
    let mut d = Declaration::new(42);
    d.observation.clock_identity = None;
    assert_eq!(d.input().scale_twice().err(), Some(Refusal::Clock));
    let mut d = Declaration::new(42);
    d.calibration.linear = matrix(0x4040_0000, &[1, 1]);
    assert_eq!(d.input().scale_twice().err(), Some(Refusal::Calibration));
    let d = Declaration::new(42);
    let mut input = d.input();
    input.resolution = q("0m");
    assert_eq!(input.scale_twice().err(), Some(Refusal::Resolution));
}

#[test]
fn confidence_numerical_certificate_and_sample_are_not_interchangeable() {
    let sample = Declaration::new(42).sample.into_structured().unwrap();
    let confidence = ConfidencePermille::new(950)
        .unwrap()
        .into_structured()
        .unwrap();
    let source = MathematicalValue::rational(ExactRational::ratio(3, 5, &mut work()).unwrap());
    let prepared = PreparedNumericalRealization::prepare(
        &source,
        NumericalAlgorithm::ExactRational,
        ExactRational::ZERO,
        &mut work(),
    )
    .unwrap();
    let numerical = conduit_semantic_catalog::numerical_result_value(&prepared).unwrap();
    assert!(MeasurementSample::from_structured(confidence.clone()).is_err());
    assert!(MeasurementSample::from_structured(numerical.clone()).is_err());
    assert!(ConfidencePermille::from_structured(sample.clone()).is_err());
    assert!(ConfidencePermille::from_structured(numerical.clone()).is_err());
    assert_ne!(sample.value_type(), numerical.value_type());
    assert_ne!(confidence.value_type(), numerical.value_type());
}

#[test]
fn product_projects_only_the_scaled_nominal() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/numerical_scaled_observation.conduit");
    let directory =
        std::env::temp_dir().join(format!("conduit-scaled-observation-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let report = directory.join("report.json");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_conduit"))
        .arg("run")
        .arg(path)
        .arg("--await-terminal")
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    let bytes = std::fs::read(&report);
    if bytes.is_ok() {
        std::fs::remove_file(&report).unwrap();
    }
    std::fs::remove_dir(directory).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        stdout.contains("Declared range: 0.6m +/- 0.10m"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Computation: binary32 error retained"),
        "{stdout}"
    );
    let report: serde_json::Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
    assert_eq!(report["plans"].as_array().unwrap().len(), 1);
    assert_eq!(report["plays"].as_array().unwrap().len(), 1);
    let plan: conduit_core::Plan = serde_json::from_value(report["plans"][0].clone()).unwrap();
    assert!(conduit_core::verify_plan(&plan));
    assert_eq!(
        plan.source_document_id,
        conduit_plot::parse_syntax_document(include_str!(
            "fixtures/numerical_scaled_observation.conduit"
        ))
        .source_document_id()
    );
    let observations: Vec<conduit_core::Observation> =
        serde_json::from_value(report["observations"].clone()).unwrap();
    assert!(matches!(
        observations.last().map(|o| &o.kind),
        Some(conduit_core::ObservationKind::PlanTerminal {
            disposition: conduit_core::TerminalDisposition::Completed
        })
    ));
    assert!(observations
        .iter()
        .all(|o| o.plan_id.as_ref() == Some(&plan.plan_id) && o.active_play_id.is_some()));
    assert!(plan
        .fragments
        .iter()
        .flat_map(|f| &f.placements)
        .any(|g| g.kind_id.as_str() == "math/near"
            && g.execution_profile_id.as_str() == "std/quantity-near-binary32-single-round@1"));
}
