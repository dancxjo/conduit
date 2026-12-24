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
/// Independent replay for a selected qualified producer. The caller obtains
/// the program and input from the checked Source and the producer's incoming
/// Cord, respectively.
pub struct PreparedQualifiedReplay(Prepared);

impl PreparedQualifiedReplay {
    pub fn for_placement(placement: &PlannedGear, program: &Program) -> Result<Self, String> {
        let [input] = placement.inputs.as_slice() else {
            return Err("qualified producer must have one input".into());
        };
        let expected = offer(program, input.temporal)?;
        let [configuration] = placement.configuration.as_slice() else {
            return Err("qualified producer must have one program".into());
        };
        let ("program", ConfigurationValue::Text(encoded)) =
            (configuration.key.as_str(), &configuration.value)
        else {
            return Err("qualified producer program is malformed".into());
        };
        if Program::from_canonical_hex(encoded).as_ref() != Ok(program)
            || placement.kind_id != expected.kind_id
            || placement.kind_contract_revision != expected.kind_contract_revision
            || placement.capability_id != expected.capability_id
            || placement.semantic_contract.laws != expected.semantic_contract.laws
            || placement.execution_profile_id != expected.implementation.execution_profile_id
            || placement.implementation_id != expected.implementation.implementation_id
            || placement.artifact_id != expected.implementation.artifact_id
            || placement.realization_properties != expected.realization_properties
            || placement.inputs != expected.inputs
            || placement.outputs != expected.outputs
            || placement.host_calls != expected.host_calls
        {
            return Err("qualified producer differs from checked Source selection".into());
        }
        Prepared::new(program).map(Self)
    }

    pub fn verify(
        &mut self,
        output: &[u8],
        incoming: &[u8],
        limit: RationalQuantity,
        work: &mut ExactNumericWork,
    ) -> Result<conduit_plot::QualifiedQuantityBinary64Target, QualifiedRecordRefusal> {
        self.0.record.verify_with_incoming(
            output,
            incoming,
            limit,
            &mut self.0.runner,
            qualified_basis(&self.0.identity),
            work,
        )
    }

    pub(crate) fn verify_digest(
        &mut self,
        output: &[u8],
        incoming: [u8; 32],
        limit: RationalQuantity,
    ) -> Result<(), QualifiedRecordRefusal> {
        self.0
            .record
            .verify_with_incoming_digest(
                output,
                incoming,
                limit,
                &mut self.0.runner,
                qualified_basis(&self.0.identity),
                &mut ExactNumericWork::new(LIMITS.maximum_numerical_work),
            )
            .map(|_| ())
    }

    /// Retained Rust backing, including all nested runner, record and identity
    /// buffers (not allocator bookkeeping or transient preparation scratch).
    pub(crate) fn retained_backing_bytes(&self) -> usize {
        self.0.retained_backing_bytes()
    }

    /// Fixed conservative envelope for any producer admitted by this profile.
    /// Record staging owns thirteen composers (each a bounded schema, output
    /// and at most 64 field spans), plus the schema, evidence and eight tags.
    /// The runner's independent ceiling already includes its inline backing.
    pub(crate) const fn maximum_retained_backing_bytes() -> usize {
        let composer = 2 * MAXIMUM_STRUCTURED_CANONICAL_BYTES
            + MAXIMUM_STRUCTURED_RECORD_FIELDS * 4 * core::mem::size_of::<u32>();
        let record = 13 * composer + 10 * MAXIMUM_STRUCTURED_CANONICAL_BYTES;
        LIMITS.maximum_retained_payload_bytes as usize
            + record
            + 64
            + core::mem::size_of::<Prepared>()
            - core::mem::size_of::<Runner>()
    }

    pub const fn work_per_record() -> u64 {
        LIMITS.maximum_numerical_work
    }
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
    pub(crate) fn retained_backing_bytes(&self) -> usize {
        // Runner's own meter already includes its inline representation.
        self.runner.retained_payload_bytes() - core::mem::size_of::<Runner>()
            + self.identity.capacity()
            + self.record.prepared_heap_bytes()
            + core::mem::size_of::<Self>()
    }

    fn property(&self) -> Result<StructuredConfigurationValue, StructuredInfoRefusal> {
        let role = match self.runner.coordinate_role() {
            QuantityRole::Linear => 0,
            QuantityRole::Delta => 2,
            QuantityRole::Point => return Err(StructuredInfoRefusal::WrongType),
        };
        let size = self.retained_backing_bytes();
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
pub(crate) fn refusal(e: R) -> Failure {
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

pub(crate) const CONSUMER_PROFILE: &str = "std/source-qualified-binary64-consumer@1";

pub(crate) fn consumer_artifact() -> ArtifactId {
    let source = concat!(
        include_str!("qualified.rs"),
        include_str!("near_encoding/qualified.rs"),
        include_str!("../installed_std/pure_expression_back.rs"),
        include_str!("../installed_std/pure_expression_back/qualified_cord.rs"),
    );
    format!(
        "sha256:{}",
        digest(&semantic_digest(CONSUMER_PROFILE, source.as_bytes()))
    )
    .into()
}

pub(crate) fn consumer_contract(program: &Program) -> Option<&CheckedValueContract> {
    let Op::ValueContract {
        input: Some(input), ..
    } = &program.root.operation
    else {
        return None;
    };
    let [ValueConstraint::NearQuantity { schema, .. }] = input.constraints.as_slice() else {
        return None;
    };
    let ty = conduit_semantic_catalog::qualified_near_quantity_type();
    (program.input_type == ty && ty.canonical_bytes().as_ref() == Ok(schema)).then_some(input)
}

/// The selected consumer's independent replay backing is bounded separately
/// from its value-store byte budget. The installed fragment checks this exact
/// property and reserves the actual checked producer's backing against the
/// owner-defined aggregate profile before allocating any replay.
pub(crate) fn consumer_replay_memory_property() -> Result<StructuredConfigurationValue, String> {
    let u64_type = StructuredInfoType::leaf(kind_id("value/u64")).map_err(|e| format!("{e:?}"))?;
    let name = "maximum-retained-replay-bytes";
    let field = StructuredFieldType::new(name, u64_type.clone()).map_err(|e| format!("{e:?}"))?;
    let ty = StructuredInfoType::record(
        kind_id("std/qualified-consumer-replay-memory@1"),
        vec![field],
    )
    .map_err(|e| format!("{e:?}"))?;
    let leaf = StructuredInfoValue::leaf(
        u64_type,
        (PreparedQualifiedReplay::maximum_retained_backing_bytes() as u64)
            .to_le_bytes()
            .to_vec(),
    )
    .map_err(|e| format!("{e:?}"))?;
    let record = StructuredInfoValue::record(
        ty,
        vec![StructuredFieldValue::new(name, leaf).map_err(|e| format!("{e:?}"))?],
    )
    .map_err(|e| format!("{e:?}"))?;
    StructuredConfigurationValue::new(
        record
            .value_type()
            .profile()
            .map_err(|e| format!("{e:?}"))?
            .value_kind()
            .clone(),
        record.canonical_bytes().map_err(|e| format!("{e:?}"))?,
    )
    .ok_or_else(|| "qualified consumer replay memory property is invalid".into())
}

pub(crate) fn consumer_offer(
    program: &Program,
    temporal: PortTemporal,
) -> Result<CapabilityOffer, String> {
    let input = consumer_contract(program).ok_or("qualified consumer lacks its v5 Fore")?;
    if temporal != PortTemporal::Value {
        return Err("qualified consumer requires Value temporal contract".into());
    }
    let mut offer = conduit_std_offers::pure_expression_std_offer(program, temporal)
        .map_err(|error| format!("qualified consumer contract: {error:?}"))?;
    offer.capability_id = format!("std/source-expression/{}", offer.kind_id.as_str()).into();
    offer.implementation.execution_profile_id = CONSUMER_PROFILE.into();
    offer.implementation.artifact_id = consumer_artifact();
    offer.host_calls[0].maximum_input_bytes = input.maximum_bytes;
    let work_profile = kind_id("std/qualified-consumer-limb-work@1");
    let work_type = StructuredInfoType::leaf(kind_id("value/u64")).map_err(|e| format!("{e:?}"))?;
    let field = StructuredFieldType::new("maximum-replay-work", work_type.clone())
        .map_err(|e| format!("{e:?}"))?;
    let ty = StructuredInfoType::record(work_profile, vec![field]).map_err(|e| format!("{e:?}"))?;
    let leaf = StructuredInfoValue::leaf(
        work_type,
        LIMITS.maximum_numerical_work.to_le_bytes().to_vec(),
    )
    .map_err(|e| format!("{e:?}"))?;
    let record = StructuredInfoValue::record(
        ty,
        vec![StructuredFieldValue::new("maximum-replay-work", leaf).map_err(|e| format!("{e:?}"))?],
    )
    .map_err(|e| format!("{e:?}"))?;
    let profile_kind = record
        .value_type()
        .profile()
        .map_err(|e| format!("{e:?}"))?
        .value_kind()
        .clone();
    let bytes = record.canonical_bytes().map_err(|e| format!("{e:?}"))?;
    offer.realization_properties.push(
        StructuredConfigurationValue::new(profile_kind, bytes)
            .ok_or("qualified consumer work property is invalid")?,
    );
    offer
        .realization_properties
        .push(consumer_replay_memory_property()?);
    offer
        .realization_properties
        .sort_by(|a, b| a.profile().cmp(b.profile()));
    Ok(offer)
}

pub(crate) fn consumer_body(program: &Program) -> Result<Program, String> {
    consumer_contract(program).ok_or("qualified consumer lacks its v5 Fore")?;
    let mut program = program.clone();
    let Op::ValueContract { input, .. } = &mut program.root.operation else {
        return Err("qualified consumer has no checked boundary".into());
    };
    // Only used after this selected Host Call independently checks exact v5 evidence.
    *input = None;
    Ok(program)
}

pub(crate) use crate::numerical_host::near_encoding::qualified::incoming_digest;
