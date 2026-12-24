//! One exact input-consuming conversion, with atomic result/report publication.
use super::coordinate_encoding::CoordinateEncoding;
use conduit_core::{projection::*, *};
use conduit_kernel::{
    scheduler::{SchedulerError, StepBack, StepInputBytes, StepIo, StepOutcome},
    CanonicalValue, Failure, FailureCode, PortId,
};
pub const COORDINATE_WORK: u64 = 200_000_000;
pub const COORDINATE_TOTAL_WORK: u64 =
    COORDINATE_WORK + 33 * MATHEMATICAL_VALUE_VALIDATION_WORK + 8 * 131072;
pub struct QuantityCoordinateBack {
    state: Box<State>,
    staged: bool,
    complete: bool,
}
enum Operation {
    Coordinates(PreparedQuantityCoordinateConversion),
    Cyclic(PreparedCyclicFrequency),
}
impl Operation {
    fn extra_bytes(&self) -> usize {
        match self {
            Self::Coordinates(c) => c.retained_payload_bytes() - core::mem::size_of_val(c),
            Self::Cyclic(c) => c.retained_payload_bytes() - core::mem::size_of_val(c),
        }
    }
}
struct State {
    target: Unit,
    sine: Option<(Unit, Vec<u8>)>,
    profile: QuantityValueProfile,
    operation: Operation,
    output: Vec<u8>,
    output_len: usize,
    evidence: Vec<u8>,
    encoding: CoordinateEncoding,
}
fn fail(detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: match detail {
            3 => FailureCode::WorkBudgetExhausted,
            5 | 7 => FailureCode::StorageExhausted,
            6 => FailureCode::InvalidLifecycle,
            _ => FailureCode::InvalidInput,
        },
        detail,
    })
}
fn io_failure(why: SchedulerError) -> StepOutcome {
    fail(if why == SchedulerError::StepFuelExceeded {
        3
    } else {
        7
    })
}
mod refusal;
impl QuantityCoordinateBack {
    #[cfg(test)]
    pub fn new(target: Unit) -> Result<Self, String> {
        Self::for_profile(target, QuantityValueProfile::Mathematical)
    }
    pub fn for_profile(target: Unit, profile: QuantityValueProfile) -> Result<Self, String> {
        Self::prepare(target, profile, false)
    }
    pub fn cyclic(target: Unit) -> Result<Self, String> {
        if target != Unit::TurnPerSecond && target != Unit::RadianPerSecond {
            return Err("physical/angular-frequency-unit-required@1".into());
        }
        Self::prepare(target, QuantityValueProfile::Exact, true)
    }
    fn prepare(target: Unit, profile: QuantityValueProfile, cyclic: bool) -> Result<Self, String> {
        Ok(Self {
            state: Box::new(State {
                target,
                sine: None,
                profile,
                operation: if cyclic {
                    Operation::Cyclic(
                        PreparedCyclicFrequency::new(500000)
                            .map_err(|why| format!("frequency/preparation@1: {why:?}"))?,
                    )
                } else {
                    Operation::Coordinates(
                        PreparedQuantityCoordinateConversion::new(500000, COORDINATE_WORK)
                            .map_err(|why| {
                                format!("coordinates/converter-preparation@1: {why:?}")
                            })?,
                    )
                },
                output: vec![
                    0;
                    if cyclic {
                        MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES
                    } else {
                        profile.maximum_encoded_bytes()
                    }
                ],
                output_len: 0,
                evidence: vec![
                    0;
                    if cyclic {
                        ANGULAR_FREQUENCY_EVIDENCE_MAX_BYTES
                    } else {
                        QUANTITY_COORDINATE_CONVERSION_EVIDENCE_LIMITS.total_bytes
                    }
                ],
                encoding: if cyclic {
                    CoordinateEncoding::angular_frequency()
                } else {
                    CoordinateEncoding::new()
                }
                .map_err(|why| format!("coordinates/encoding-preparation@1: {why:?}"))?,
            }),
            staged: false,
            complete: false,
        })
    }
    pub fn sine(unit: Unit) -> Result<Self, String> {
        if unit.family() != Unit::Turn.family() {
            return Err("physical/sine-angle-unit-required@1".into());
        }
        let mut back = Self::for_profile(Unit::Turn, QuantityValueProfile::Mathematical)?;
        back.state.sine = Some((unit, vec![0; MATHEMATICAL_VALUE_MAX_ENCODED_BYTES]));
        Ok(back)
    }
    pub fn retained_capacity_bytes(&self) -> usize {
        core::mem::size_of::<State>()
            + self.state.operation.extra_bytes()
            + self.state.output.capacity()
            + self
                .state
                .sine
                .as_ref()
                .map_or(0, |(_, bytes)| bytes.capacity())
            + self.state.evidence.capacity()
            + self.state.encoding.retained_bytes()
    }
    fn evaluate(&mut self, bytes: &[u8]) -> Result<(), u16> {
        let state = &mut self.state;
        if bytes.len() > state.profile.maximum_encoded_bytes()
            || !bytes
                .first()
                .is_some_and(|v| state.profile.admits_version(*v))
        {
            return Err(1);
        }
        let mut work = ExactNumericWork::new(COORDINATE_WORK);
        let converter = match &mut state.operation {
            Operation::Coordinates(c) => c,
            Operation::Cyclic(c) => {
                let (n, m) = c
                    .execute(
                        bytes,
                        state.target,
                        &mut state.output,
                        &mut state.evidence,
                        &mut work,
                    )
                    .map_err(refusal::cyclic)?;
                state
                    .encoding
                    .encode(&state.evidence[..m])
                    .map_err(|_| 5u16)?;
                state.output_len = n;
                return Ok(());
            }
        };
        // The exact v1/v2 Fore cannot publish a symbolic Pi factor. Keep
        // this a physical refusal, even if a short v3 result would fit.
        if state.profile == QuantityValueProfile::Exact
            && state.target.family() == Unit::Turn.family()
        {
            let source = state
                .profile
                .decode(
                    QUANTITY_INFO_ID,
                    bytes,
                    &mut ExactNumericWork::new(MATHEMATICAL_VALUE_VALIDATION_WORK),
                )
                .map_err(|why| {
                    refusal::conversion(QuantityCoordinateConversionRefusal::Input(why))
                })?;
            if source.family() == Unit::Turn.family()
                && source.unit().reference_anchor() != state.target.reference_anchor()
            {
                return Err(2);
            }
        }
        let (receipt, sine_len) = if let Some((unit, result)) = &mut state.sine {
            let (receipt, n) = converter
                .encode_angle_denotation(
                    AngleTrigonometricFunction::Sine,
                    bytes,
                    *unit,
                    &mut state.output,
                    result,
                    &mut ExactNumericWork::new(2 * COORDINATE_WORK),
                )
                .map_err(refusal::sine)?;
            (receipt, Some(n))
        } else {
            (
                converter
                    .execute(bytes, state.target, &mut state.output, &mut work)
                    .map_err(refusal::conversion)?,
                None,
            )
        };
        let output = &state.output[..receipt.encoded_bytes()];
        // Validation and canonical report passes have separately admitted work.
        let target = state
            .profile
            .decode(
                QUANTITY_INFO_ID,
                output,
                &mut ExactNumericWork::new(MATHEMATICAL_VALUE_VALIDATION_WORK),
            )
            .map_err(|why| refusal::conversion(QuantityCoordinateConversionRefusal::Input(why)))?;
        let ids = QuantityCoordinateContentIds::new(bytes, output, state.target);
        let domain = QuantityCoordinateConversionDomain::new();
        let policy = QuantityCoordinateConversionPolicy {
            target_unit: state.target,
        };
        let facts = domain.facts(&receipt);
        let report = ProjectionReport::new(
            &domain,
            &policy,
            ProjectionInput {
                basis: ids.basis(),
                source: &receipt,
                target: Some(&target),
                facts: &facts,
                native: &[],
                scores: &[],
                admitted: &[],
                attempts: &[],
                selected_attempt: None,
                mechanism: ProjectionMechanism::Completed,
                diagnostics: &[],
            },
        )
        .map_err(|_| 5u16)?;
        report
            .require_bound_policy(policy.identity(), policy.configuration_digest().unwrap())
            .map_err(|_| 5u16)?;
        let n = encode_projection_evidence(
            &report,
            &QuantityCoordinateConversionEvidenceCodec::new(policy),
            QUANTITY_COORDINATE_CONVERSION_EVIDENCE_LIMITS,
            &mut state.evidence,
        )
        .map_err(|_| 5u16)?;
        state
            .encoding
            .encode(&state.evidence[..n])
            .map_err(|_| 5u16)?;
        state.output_len = sine_len.unwrap_or(output.len());
        Ok(())
    }
}
// Ordinals match the sealed contract: input value; outputs evidence, result.
impl<const PORTS: usize> StepBack<PORTS> for QuantityCoordinateBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        if self.complete {
            return StepOutcome::Complete;
        }
        if self.staged {
            return fail(6);
        }
        let Some(value) = io.input(PortId(0)) else {
            if !io.input_closed(PortId(0)) {
                return StepOutcome::Await;
            }
            if let Err(why) = io.consume_closed(PortId(0)) {
                return io_failure(why);
            }
            self.complete = true;
            return StepOutcome::Complete;
        };
        if !io.output_ready(PortId(0)) || !io.output_ready(PortId(1)) {
            return StepOutcome::Await;
        }
        if value.byte_len as usize > self.state.profile.maximum_encoded_bytes() {
            return fail(1);
        }
        let Some(input) = bytes.input(PortId(0)) else {
            return fail(1);
        };
        if let Err(why) = io.consume_fuel(1) {
            return io_failure(why);
        }
        if let Err(why) = self.evaluate(input) {
            if matches!(why, 2 | 8 | 9) {
                if let Err(why) = io.consume(PortId(0)) {
                    return io_failure(why);
                }
                // Content correlation only; the kernel supplies actual causal
                // execution custody. No producer/Plan/Sign identity is invented.
                let mut binding = [0; 32 + UNIT_ENCODED_LEN];
                binding[..32].copy_from_slice(&semantic_digest(QUANTITY_INFO_ID, input));
                let expected = self
                    .state
                    .sine
                    .as_ref()
                    .map_or(self.state.target, |(unit, _)| *unit);
                binding[32..].copy_from_slice(&expected.encode());
                let domain = match why {
                    8 => "physical/sine-unexpected-unit@1",
                    9 => "physical/sine-nonrational-turns@1",
                    _ if matches!(self.state.operation, Operation::Cyclic(_)) => {
                        "physical/cyclic-frequency-incompatible@1"
                    }
                    _ => "physical/coordinate-incompatible@1",
                };
                let terminal = TerminalInfo::new(
                    TerminalCategory::RefusalOrAdmission,
                    semantic_digest(domain, &binding),
                );
                self.complete = true;
                return StepOutcome::Abnormal {
                    port: PortId(0),
                    terminal: CanonicalValue::new(&terminal.encode())
                        .expect("bounded terminal info"),
                };
            }
            return fail(why);
        }
        if let Err(why) = io.consume(PortId(0)) {
            return io_failure(why);
        }
        if let Err(why) = io.send_prepared(PortId(0), self.state.encoding.encoded().len() as u32) {
            return io_failure(why);
        }
        if let Err(why) = io.send_prepared(PortId(1), self.state.output_len as u32) {
            return io_failure(why);
        }
        self.staged = true;
        StepOutcome::Progress
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        if !self.staged {
            return None;
        }
        match port {
            PortId(0) => Some(self.state.encoding.encoded()),
            PortId(1) => {
                let bytes = self
                    .state
                    .sine
                    .as_ref()
                    .map_or(&self.state.output, |(_, result)| result);
                Some(&bytes[..self.state.output_len])
            }
            _ => None,
        }
    }
    fn step_committed(&mut self) {
        if self.staged {
            self.complete = true;
            self.staged = false;
        }
    }
    fn cancel(&mut self) {
        self.complete = true;
        self.staged = false;
    }
}
#[cfg(test)]
mod tests;
