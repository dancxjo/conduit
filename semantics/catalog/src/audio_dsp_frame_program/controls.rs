//! Replay the authored frame control transition at an exact offset in a block.
use super::{single_program, DspSourcePackage};
use alloc::{format, string::String};
use conduit_core::{PreparedTypedTuplePairEncoder, StructuredInfoType};
use conduit_plot::{
    PortableExpressionEvaluationRefusal as Refusal, PreparedPortableExpressionEvaluator,
};

/// Canonical `PeriodicInstrumentFrameControl` applied before a zero-based frame.
#[derive(Debug, Clone, Copy)]
pub struct DspBlockControl<'a> {
    pub offset: usize,
    pub encoded: &'a [u8],
}

pub(super) struct PreparedDspControl {
    tag: PreparedPortableExpressionEvaluator,
    pair: PreparedTypedTuplePairEncoder,
    prior: PreparedPortableExpressionEvaluator,
}

impl PreparedDspControl {
    pub(super) fn prepare(
        package: &DspSourcePackage,
        state_type: &StructuredInfoType,
    ) -> Result<Self, String> {
        let tag = single_program(package, "instrument-control-stage")?;
        let prior = single_program(package, "instrument-prior-state")?;
        if &tag.output_type != state_type || &prior.output_type != state_type {
            return Err("DSP frame control must retain the exact state Type".into());
        }
        let state_capacity = prior
            .maximum_prepared_output_bytes()
            .map_err(|error| format!("DSP control state bound: {error:?}"))?;
        let pair = PreparedTypedTuplePairEncoder::new(
            state_type.clone(),
            state_capacity,
            state_type.clone(),
            state_capacity,
        )
        .map_err(|error| format!("prepare DSP control pair: {error:?}"))?;
        if pair.value_type() != &prior.input_type {
            return Err("DSP frame control pair Type differs from checked Source".into());
        }
        Ok(Self {
            tag: PreparedPortableExpressionEvaluator::new(&tag)
                .map_err(|error| format!("prepare DSP control tag: {error:?}"))?,
            pair,
            prior: PreparedPortableExpressionEvaluator::new(&prior)
                .map_err(|error| format!("prepare DSP control transition: {error:?}"))?,
        })
    }

    pub(super) fn apply(&mut self, state: &[u8], command: &[u8]) -> Result<&[u8], Refusal> {
        let item = self.tag.evaluate(command)?;
        let pair = self
            .pair
            .encode(state, item)
            .map_err(|_| Refusal::InvalidInput)?;
        self.prior.evaluate(pair)
    }
}
