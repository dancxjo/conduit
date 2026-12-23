//! One-invocation finite elementwise operators. No model gate ordering is here.
pub use crate::fixed_numeric_value_capacity::ELEMENTWISE_IMPLEMENTATION;
use crate::{
    fixed_numeric_catalog::{fixed_numeric_contract, fixed_numeric_type},
    fixed_numeric_codec::{FixedCodecRefusal, FixedF32VectorCodec},
    fixed_numeric_compact::{
        instruction::{bind, sigmoid, Instruction},
        CompactVectorBuffer,
    },
    fixed_numeric_preparation::{verify_fixed_placement, FixedPlannedRefusal, AFFINE_PROFILE},
};
use alloc::{format, string::String, vec};
use conduit_core::*;
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};
pub const FLOW_ELEMENTWISE_IMPLEMENTATION: &str = "conduit.numeric/closing-flow-elementwise@1";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedElementwiseOperation {
    Add,
    Multiply,
    Sigmoid,
    Complement,
    Exp,
    Scale,
    Clamp,
    ReciprocalOffset,
}
impl FixedElementwiseOperation {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Multiply => "multiply",
            Self::Sigmoid => "sigmoid",
            Self::Complement => "complement",
            Self::Exp => "exp",
            Self::Scale => "scale",
            Self::Clamp => "clamp",
            Self::ReciprocalOffset => "reciprocal-offset",
        }
    }
    fn arity(self) -> usize {
        match self {
            Self::Clamp => 3,
            Self::Add | Self::Multiply | Self::Scale | Self::ReciprocalOffset => 2,
            _ => 1,
        }
    }
    fn binary(self) -> bool {
        matches!(self, Self::Add | Self::Multiply)
    }
    fn scalars(self) -> usize {
        match self {
            Self::Clamp => 2,
            Self::Scale | Self::ReciprocalOffset => 1,
            _ => 0,
        }
    }
}
pub fn fixed_elementwise_offer<const WIDTH: usize>(
    operation: FixedElementwiseOperation,
) -> Result<CapabilityOffer, String> {
    let name = format!("numeric/{}{WIDTH}", operation.name());
    let kind = fixed_numeric_contract(&name)?
        .ok_or_else(|| String::from("unsupported exact elementwise contract"))?;
    Ok(BackOfferBuilder::new(
        kind,
        Back {
            capability_id: CapabilityId::from(format!(
                "{ELEMENTWISE_IMPLEMENTATION}/{}/{WIDTH}",
                operation.name()
            )),
            execution_profile_id: ExecutionProfileId::from(AFFINE_PROFILE),
            implementation_id: ImplementationId::from(ELEMENTWISE_IMPLEMENTATION),
            artifact_id: ArtifactId::from(ELEMENTWISE_IMPLEMENTATION),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build())
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixedElementwisePreparationRefusal {
    Planned(FixedPlannedRefusal),
    Codec(FixedCodecRefusal),
    StepBudget,
}
pub struct FixedElementwiseBack<const WIDTH: usize> {
    operation: FixedElementwiseOperation,
    input: FixedF32VectorCodec<WIDTH>,
    right: Option<FixedF32VectorCodec<WIDTH>>,
    scalar: Option<FixedF32VectorCodec<1>>,
    output: FixedF32VectorCodec<WIDTH>,
    staged: bool,
    finished: bool,
    cancelled: bool,
    flow: bool,
    committed_frames: u64,
}
impl<const WIDTH: usize> FixedElementwiseBack<WIDTH> {
    pub fn prepare_planned<const PORTS: usize>(
        placement: &PlannedGear,
        fuel: u16,
        operation: FixedElementwiseOperation,
    ) -> Result<Self, FixedElementwisePreparationRefusal> {
        Self::prepare_internal::<PORTS>(placement, fuel, operation, false)
    }
    pub fn prepare_flow_planned<const PORTS: usize>(
        placement: &PlannedGear,
        fuel: u16,
        operation: FixedElementwiseOperation,
    ) -> Result<Self, FixedElementwisePreparationRefusal> {
        Self::prepare_internal::<PORTS>(placement, fuel, operation, true)
    }
    fn prepare_internal<const PORTS: usize>(
        placement: &PlannedGear,
        fuel: u16,
        operation: FixedElementwiseOperation,
        flow: bool,
    ) -> Result<Self, FixedElementwisePreparationRefusal> {
        if PORTS < operation.arity() || usize::from(fuel) < operation.arity() + 1 {
            return Err(FixedElementwisePreparationRefusal::StepBudget);
        }
        let offer = if flow {
            crate::fixed_numeric_temporal::closing_numeric_offer_for_placement(
                &format!("numeric/{}{WIDTH}", operation.name()),
                FLOW_ELEMENTWISE_IMPLEMENTATION,
                placement,
            )
        } else {
            fixed_elementwise_offer::<WIDTH>(operation).and_then(|base| {
                crate::fixed_numeric_value_capacity::value_offer_for_placement(base, placement)
            })
        }
        .map_err(|_| {
            FixedElementwisePreparationRefusal::Planned(FixedPlannedRefusal::UnsupportedShape)
        })?;
        verify_fixed_placement(placement, &offer)
            .map_err(FixedElementwisePreparationRefusal::Planned)?;
        let ty = fixed_numeric_type(&format!("NumericF32Vector{WIDTH}"))
            .map_err(|_| FixedElementwisePreparationRefusal::Codec(FixedCodecRefusal::Shape))?;
        let codec =
            || FixedF32VectorCodec::prepare(&ty).map_err(FixedElementwisePreparationRefusal::Codec);
        let scalar = if operation.scalars() > 0 {
            Some(
                FixedF32VectorCodec::prepare(&fixed_numeric_type("NumericF32Vector1").map_err(
                    |_| FixedElementwisePreparationRefusal::Codec(FixedCodecRefusal::Shape),
                )?)
                .map_err(FixedElementwisePreparationRefusal::Codec)?,
            )
        } else {
            None
        };
        Ok(Self {
            operation,
            input: codec()?,
            right: if operation.binary() {
                Some(codec()?)
            } else {
                None
            },
            scalar,
            output: codec()?,
            staged: false,
            finished: false,
            cancelled: false,
            flow,
            committed_frames: 0,
        })
    }
    pub fn committed_frames(&self) -> u64 {
        self.committed_frames
    }
    pub fn output(&self) -> &[u8] {
        self.output.encoded()
    }
    pub fn has_committed_result(&self) -> bool {
        self.finished
    }
}
impl<const WIDTH: usize> FixedElementwiseBack<WIDTH> {
    pub(crate) fn step_transport<const PORTS: usize>(
        &mut self,
        io: &mut StepIo<PORTS>,
        inputs: &StepInputBytes<'_, PORTS>,
        prepared: Option<(
            &mut CompactVectorBuffer<WIDTH>,
            Instruction,
            conduit_kernel::scheduler::CompactF32Layout,
        )>,
    ) -> StepOutcome {
        if self.cancelled {
            return StepOutcome::Fail(Failure {
                code: FailureCode::Cancelled,
                detail: 1500,
            });
        }
        self.staged = false;
        if self.committed_frames == u64::MAX {
            return fail(1599);
        }
        if self.finished {
            return StepOutcome::Complete;
        }
        let arity = self.operation.arity();
        if PORTS < arity {
            return fail(1501);
        }
        if (0..arity).any(|p| io.input_closed(PortId(p as u16))) {
            if !self.flow {
                return fail(1501);
            }
            if (0..arity).all(|p| io.input_closed(PortId(p as u16))) {
                return StepOutcome::Complete;
            }
            if (0..arity).any(|p| io.input(PortId(p as u16)).is_some()) {
                return fail(1598);
            }
            return StepOutcome::Await;
        }
        if (0..arity).any(|p| io.input(PortId(p as u16)).is_none()) || !io.output_ready(PortId(0)) {
            return StepOutcome::Await;
        }
        // Internal slots only. Mixed or escaping edges retain their existing codecs.
        let mut compact = if let Some((buffer, program, layout)) = prepared {
            if io.compact_f32_output(PortId(0)) == Some(layout) {
                let right = if arity == 2 {
                    inputs.compact_f32(PortId(1))
                } else {
                    Some(&[][..])
                };
                if let (Some(left), Some(right)) = (inputs.compact_f32(PortId(0)), right) {
                    if let Err(detail) = buffer.execute(program, left, right) {
                        return fail(detail);
                    }
                    return self.publish(io, arity, Some(buffer));
                }
            }
            Some(buffer)
        } else {
            None
        };
        let mut left = [0.; WIDTH];
        let mut right = [0.; WIDTH];
        let mut scalars = [0.; 2];
        if inputs.input(PortId(0)).is_none()
            && (compact.is_none() || inputs.compact_f32(PortId(0)).is_none())
        {
            return fail(1502);
        }
        if crate::fixed_numeric_compact::decode(
            &self.input,
            inputs,
            PortId(0),
            &mut left,
            compact.is_some(),
        )
        .is_err()
        {
            return fail(1503);
        }
        if let Some(codec) = &self.right {
            if inputs.input(PortId(1)).is_none()
                && (compact.is_none() || inputs.compact_f32(PortId(1)).is_none())
            {
                return fail(1502);
            }
            if crate::fixed_numeric_compact::decode(
                codec,
                inputs,
                PortId(1),
                &mut right,
                compact.is_some(),
            )
            .is_err()
            {
                return fail(1503);
            }
        }
        if let Some(codec) = &self.scalar {
            for (i, result) in scalars
                .iter_mut()
                .enumerate()
                .take(self.operation.scalars())
            {
                let Some(value) = inputs.input(PortId((i + 1) as u16)) else {
                    return fail(1502);
                };
                let mut scalar = [0.];
                if codec.decode(value, &mut scalar).is_err() {
                    return fail(1503);
                }
                *result = scalar[0];
            }
        }
        if self.operation == FixedElementwiseOperation::Clamp && scalars[0] > scalars[1] {
            return fail(1504);
        }
        let mut result = [0.; WIDTH];
        for (i, out) in result.iter_mut().enumerate() {
            *out = match self.operation {
                FixedElementwiseOperation::Add => left[i] + right[i],
                FixedElementwiseOperation::Multiply => left[i] * right[i],
                FixedElementwiseOperation::Sigmoid => sigmoid(left[i]),
                FixedElementwiseOperation::Complement => 1. - left[i],
                FixedElementwiseOperation::Exp => libm::expf(left[i]),
                FixedElementwiseOperation::Scale => left[i] * scalars[0],
                FixedElementwiseOperation::Clamp => left[i].max(scalars[0]).min(scalars[1]),
                FixedElementwiseOperation::ReciprocalOffset => 1. / (left[i] + scalars[0]),
            };
        }
        if crate::fixed_numeric_compact::encode(
            &mut self.output,
            &result,
            io,
            compact.as_deref_mut(),
        )
        .is_err()
        {
            return fail(1505);
        }
        self.publish(io, arity, compact.as_deref())
    }
    fn publish<const PORTS: usize>(
        &mut self,
        io: &mut StepIo<PORTS>,
        arity: usize,
        compact: Option<&CompactVectorBuffer<WIDTH>>,
    ) -> StepOutcome {
        for p in 0..arity {
            if io.consume(PortId(p as u16)).is_err() {
                return fail(1506);
            }
        }
        if crate::fixed_numeric_compact::send(io, self.output.maximum_bytes(), compact).is_err() {
            return fail(1507);
        }
        self.staged = true;
        StepOutcome::Progress
    }
    pub(crate) fn compact_instruction(&self) -> Option<((usize, usize), Instruction)> {
        if self.flow {
            return None;
        }
        Some((
            (self.operation.arity(), self.output.maximum_bytes()),
            bind(self.operation)?,
        ))
    }
}
impl<const WIDTH: usize, const PORTS: usize> StepBack<PORTS> for FixedElementwiseBack<WIDTH> {
    fn step(&mut self, io: &mut StepIo<PORTS>, inputs: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        self.step_transport(io, inputs, None)
    }
    fn step_committed(&mut self) {
        if self.staged {
            self.staged = false;
            self.finished = !self.flow;
            self.committed_frames += 1;
        }
    }
    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0) && (!self.flow || self.staged)).then(|| self.output.encoded())
    }
    fn cancel(&mut self) {
        self.cancelled = true;
        self.staged = false;
    }
}
fn fail(detail: u16) -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidInput,
        detail,
    })
}

// Reuse retains exact code, codecs and admitted tensor custody. Only a
// successfully drained Value invocation may reset its publication marker.
impl<const WIDTH: usize, const PORTS: usize>
    conduit_kernel::scheduler::prepared_session::ReusableStepBack<PORTS>
    for FixedElementwiseBack<WIDTH>
{
    type Next = ();
    fn preflight_next(&self, _: &(), _: &dyn conduit_kernel::ValueStorage) -> bool {
        self.finished
            && !self.staged
            && !self.cancelled
            && !self.flow
            && self.committed_frames < u64::MAX
    }
    fn begin_next(&mut self, _: ()) {
        self.finished = false;
    }
}
