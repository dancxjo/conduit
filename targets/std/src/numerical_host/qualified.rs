//! Exact checked arithmetic profile. The input allowance selects the offered
//! coordinate. A different incoming Unit requires explicit conversion.
use crate::numerical_fore::{PreparedQualifiedRecord, QualifiedRecordRefusal};
use conduit_core::{projection::*, *};
use conduit_plot::{
    PortableExpressionEvaluationRefusal as Failure, PortableExpressionOperation as Op,
    PortableExpressionProgram as Program, PreparedQualifiedQuantityBinary64 as Runner,
    QualifiedQuantityBinary64Limits as Limits, QualifiedQuantityBinary64Refusal as R,
};
use std::fmt::Write;
pub(crate) const PROFILE: &str = "std/source-qualified-binary64@1";
const LIMITS: Limits = Limits {
    algorithm: Binary64AlgorithmLimits {
        maximum_steps: 32,
        maximum_retained_bytes: 2_000_000,
    },
    maximum_retained_payload_bytes: 8_000_000,
    maximum_numerical_work: 1_000_000_000,
};
pub(crate) struct Prepared {
    runner: Runner,
    record: PreparedQualifiedRecord,
    identity: String,
}
fn digest(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for b in bytes {
        write!(&mut text, "{b:02x}").unwrap();
    }
    text
}
pub(crate) fn artifact() -> ArtifactId {
    let bytes = concat!(
        include_str!("qualified.rs"),
        include_str!("near_encoding/qualified.rs"),
        include_str!("../installed_std/pure_expression_back.rs"),
        include_str!("../installed_std/committed_fore.rs"),
        include_str!("../../../../architecture/plot/src/qualified_quantity_binary64.rs"),
        include_str!("../../../../architecture/plot/src/qualified_quantity_binary64/lowering.rs"),
        include_str!("../../../../architecture/plot/src/qualified_quantity_binary64/evidence.rs"),
        include_str!(
            "../../../../architecture/plot/src/qualified_quantity_binary64/evidence/codec.rs"
        ),
        include_str!(
            "../../../../architecture/plot/src/qualified_quantity_binary64/evidence/consumer.rs"
        ),
        include_str!("../../../../architecture/core/src/exact_numeric/binary64/algorithm.rs"),
        include_str!("../../../../semantics/catalog/numerical/near-v5.conduit")
    );
    format!(
        "sha256:{}",
        digest(&semantic_digest(PROFILE, bytes.as_bytes()))
    )
    .into()
}
pub(crate) fn offer(program: &Program, temporal: PortTemporal) -> Result<CapabilityOffer, String> {
    if temporal != PortTemporal::Value {
        return Err("std/qualified-value-only@1".into());
    }
    let Op::QualifiedQuantity { input, output, .. } = &program.root.operation else {
        return Err("std/qualified-program-required@1".into());
    };
    let prepared = Prepared::new(program)?;
    let contract = conduit_semantic_catalog::pure_expression_contract(program, temporal)
        .map_err(|e| format!("qualified contract: {e:?}"))?;
    let target = contract.kind_id.clone();
    let mut offer = BackOfferBuilder::new(
        contract,
        Back {
            capability_id: format!("std/source-expression/{}", target.as_str()).into(),
            execution_profile_id: PROFILE.into(),
            implementation_id: conduit_std_offers::PURE_EXPRESSION_STD_IMPLEMENTATION.into(),
            artifact_id: artifact(),
            host_calls: vec![HostCallRequirement {
                contract_id: conduit_std_offers::PURE_EXPRESSION_HOST_CALL.into(),
                target_kind: Some(target),
                maximum_in_flight: 1,
                maximum_input_bytes: input.maximum_bytes,
                maximum_output_bytes: output.maximum_bytes,
            }],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    offer.realization_properties.push(
        prepared
            .property()
            .map_err(|e| format!("qualified bounds: {e:?}"))?,
    );
    offer
        .realization_properties
        .sort_by(|a, b| a.profile().cmp(b.profile()));
    Ok(offer)
}
impl Prepared {
    pub(crate) fn new(program: &Program) -> Result<Self, String> {
        let Op::QualifiedQuantity { input, output, .. } = &program.root.operation else {
            return Err("std/qualified-program-required@1".into());
        };
        let [ValueConstraint::NearQuantity {
            limit,
            schema: input_schema,
            ..
        }] = input.constraints.as_slice()
        else {
            return Err("std/qualified-input-required@1".into());
        };
        let [ValueConstraint::NearQuantity { schema, .. }] = output.constraints.as_slice() else {
            return Err("std/qualified-output-required@1".into());
        };
        if program.input_type != conduit_semantic_catalog::near_quantity_type()
            || program.output_type != conduit_semantic_catalog::qualified_near_quantity_type()
            || program.input_type.canonical_bytes().as_ref() != Ok(input_schema)
            || program.output_type.canonical_bytes().as_ref() != Ok(schema)
        {
            return Err("std/qualified-evidence-schema-mismatch@1".into());
        }
        let runner = Runner::new(
            program,
            limit.unit(),
            limit.role(),
            Binary64Rounding::NearestTiesEven,
            LIMITS,
            &mut ExactNumericWork::new(LIMITS.maximum_numerical_work),
        )
        .map_err(|e| format!("qualified runner: {e:?}"))?;
        // Even before numerical replay, the schema, exact checked program
        // and the incoming schema are mandatory parts of every result.
        if runner.canonical_program().len() > MAXIMUM_STRUCTURED_LEAF_BYTES
            || runner.canonical_program().len() + schema.len() + input_schema.len()
                >= output.maximum_bytes as usize
        {
            return Err("std/qualified-artifacts-exceed-output-bound@1".into());
        }
        let identity = digest(&runner.program_digest());
        let record = PreparedQualifiedRecord::new(output.maximum_bytes as usize)
            .map_err(|e| format!("qualified staging: {e:?}"))?;
        Ok(Self {
            runner,
            record,
            identity,
        })
    }
    /// The egress verifier owns separate runner and staging scratch. Its
    /// policy comes from the sealed placement, never the incoming record.
    pub(crate) fn for_output(program: &Program, fore: &PlannedForePort) -> Result<Self, String> {
        let Op::QualifiedQuantity { output, .. } = &program.root.operation else {
            return Err("missing qualified output contract".into());
        };
        if fore.track != ConnectionTrack::Payload
            || fore.temporal != PortTemporal::Value
            || fore.value_kind != output.value_kind
            || fore.value_contract.as_ref() != Some(output)
            || fore.byte_capacity < output.maximum_bytes
        {
            return Err("committed qualified output differs from its checked program".into());
        }
        Self::new(program)
    }
    pub(crate) fn verify_output(&mut self, bytes: &[u8]) -> Result<(), QualifiedRecordRefusal> {
        self.record
            .verify(
                bytes,
                &mut self.runner,
                qualified_basis(&self.identity),
                &mut ExactNumericWork::new(LIMITS.maximum_numerical_work),
            )
            .map(|_| ())
    }
    fn property(&self) -> Result<StructuredConfigurationValue, StructuredInfoRefusal> {
        let role = match self.runner.coordinate_role() {
            QuantityRole::Linear => 0,
            QuantityRole::Delta => 2,
            QuantityRole::Point => return Err(StructuredInfoRefusal::WrongType),
        };
        // Runner's own meter already includes its inline representation.
        let size = self.runner.retained_payload_bytes() - core::mem::size_of::<Runner>()
            + self.identity.capacity()
            + self.record.prepared_heap_bytes()
            + core::mem::size_of::<Self>();
        let fields = [
            ("program", self.runner.program_digest().to_vec()),
            ("unit", self.runner.coordinate_unit().encode().to_vec()),
            ("role", vec![role]),
            ("rounding", b"nearest_ties_even".to_vec()),
            ("input-profile", b"numeric/quantity-near@1".to_vec()),
            ("maximum-steps", vec![LIMITS.algorithm.maximum_steps]),
            (
                "maximum-numerical-work",
                LIMITS.maximum_numerical_work.to_le_bytes().to_vec(),
            ),
            (
                "maximum-algorithm-bytes",
                LIMITS
                    .algorithm
                    .maximum_retained_bytes
                    .to_le_bytes()
                    .to_vec(),
            ),
            (
                "maximum-runner-bytes",
                LIMITS.maximum_retained_payload_bytes.to_le_bytes().to_vec(),
            ),
            ("retained-bytes", (size as u64).to_le_bytes().to_vec()),
            (
                "maximum-egress-replay-bytes",
                (size as u64).to_le_bytes().to_vec(),
            ),
            (
                "maximum-egress-replay-work",
                LIMITS.maximum_numerical_work.to_le_bytes().to_vec(),
            ),
        ];
        let bytes = StructuredInfoType::leaf(kind_id(BYTES_INFO_ID))?;
        let ty = StructuredInfoType::record(
            kind_id("std/qualified-binary64-bounds@1"),
            fields
                .iter()
                .map(|(n, _)| StructuredFieldType::new(*n, bytes.clone()))
                .collect::<Result<_, _>>()?,
        )?;
        let value = StructuredInfoValue::record(
            ty,
            fields
                .into_iter()
                .map(|(n, v)| {
                    StructuredFieldValue::new(n, StructuredInfoValue::leaf(bytes.clone(), v)?)
                })
                .collect::<Result<_, _>>()?,
        )?;
        StructuredConfigurationValue::new(
            value.value_type().profile()?.value_kind().clone(),
            value.canonical_bytes()?,
        )
        .ok_or(StructuredInfoRefusal::WrongType)
    }
    pub(crate) fn execute(&mut self, input: &[u8]) -> Result<&[u8], Failure> {
        let result = self
            .runner
            .execute(
                input,
                &mut ExactNumericWork::new(LIMITS.maximum_numerical_work),
            )
            .map_err(refusal)?;
        let basis = qualified_basis(&self.identity);
        self.record.stage(&result, basis).map_err(|err| match err {
            QualifiedRecordRefusal::Extent => output(NearQuantityEvidenceRefusal::Extent),
            _ => Failure::InvalidProgram,
        })
    }
}
pub(crate) fn qualified_basis(identity: &str) -> ProjectionBasis<'_> {
    let text = |s| ProjectionText::new(s).expect("bounded qualified identity");
    ProjectionBasis {
        report: text("numeric/qualified-report@1"),
        source: text(identity),
        target: Some(text("numeric/quantity-near@5")),
        projector: text(PROFILE),
        requested_route: text("numeric/qualified-arithmetic@1"),
        boundary: None,
    }
}
fn output(e: NearQuantityEvidenceRefusal) -> Failure {
    Failure::OutputValueConstraint(ValueConstraintRefusal::NearQuantity(e))
}
fn refusal(e: R) -> Failure {
    use NearQuantityEvidenceRefusal as N;
    match e {
        R::Evidence(why) => {
            Failure::InputValueConstraint(ValueConstraintRefusal::NearQuantity(why))
        }
        R::Storage => output(N::Extent),
        R::Work(why)
        | R::Numerical(Binary64AlgorithmRefusal::Projection(Binary64Refusal::Numeric(why))) => {
            Failure::QuantityProjection(why)
        }
        R::Numerical(Binary64AlgorithmRefusal::RoundedDivisionByZero) => {
            Failure::QuantityProjection(ExactNumericRefusal::DivisionByZero)
        }
        R::Numerical(Binary64AlgorithmRefusal::Projection(Binary64Refusal::ToleranceExceeded)) => {
            output(N::InsufficientTolerance)
        }
        R::ExplicitCoordinateConversionRequired | R::UnsupportedRole | R::Physical => {
            Failure::InputValueConstraint(ValueConstraintRefusal::NearQuantity(N::Physical))
        }
        _ => Failure::InvalidProgram,
    }
}
