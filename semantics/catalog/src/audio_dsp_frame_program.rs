//! Prepare the exact checked DSP frame as a linear sequence of portable expressions.
use crate::DspSourcePackage;
use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use conduit_core::{
    kind_id, ConfigurationValue, ConnectionTrack, ExpandedPlotId, PortTemporal, StructuredInfoType,
};
use conduit_plot::{
    expand_canonical_plot_for_authoring, CheckedGear, PortableExpressionEvaluationRefusal,
    PortableExpressionProgram, PreparedPortableExpressionEvaluator,
};

mod controls;
mod low_pass;
mod pcm_block;
pub use controls::DspBlockControl;
use controls::PreparedDspControl;
pub use low_pass::{LowPassRefusal, PreparedPcmLowPass};
pub use pcm_block::{DspPcmBlockRefusal, PreparedDspPcmBlock};

const MAXIMUM_FRAME_EXPRESSIONS: usize = 32;
pub const MAXIMUM_DSP_BLOCK_FRAMES: usize = crate::PCM16_BLOCK_MAXIMUM_FRAMES as usize;
const EXPRESSION_REVISION: &str = "conduitese/pure-expression-operation@1";

/// An admitted sequence of the existing package's expressions. Preparation
/// follows the checked Cords and retains the expanded source identity.
pub struct PreparedDspFrameProgram {
    expanded_plot_id: ExpandedPlotId,
    stages: Vec<PreparedPortableExpressionEvaluator>,
    sample_projection: PreparedPortableExpressionEvaluator,
    control: PreparedDspControl,
    state_type: Vec<u8>,
    block_state: Vec<u8>,
}

impl PreparedDspFrameProgram {
    pub fn prepare(package: &DspSourcePackage) -> Result<Self, String> {
        Self::prepare_entry(package, "dsp/experimental-q14-frame")
    }

    /// Select the checked retriggering composition for bounded block rendering.
    pub fn prepare_periodic_cycle(package: &DspSourcePackage) -> Result<Self, String> {
        Self::prepare_entry(package, "periodic-instrument-cycle")
    }

    fn prepare_entry(package: &DspSourcePackage, entry: &str) -> Result<Self, String> {
        let graph = expand_canonical_plot_for_authoring(&package.checked, entry, &package.profiles)
            .map_err(|error| format!("expand DSP frame: {error:?}"))?;
        let expanded = &graph.expanded;
        expanded
            .validate_expansion()
            .map_err(|error| format!("validate DSP frame: {error}"))?;
        let [input] = graph.input_bindings.as_slice() else {
            return Err("DSP frame requires one input binding".into());
        };
        let [output] = graph.output_bindings.as_slice() else {
            return Err("DSP frame requires one output binding".into());
        };
        let count = expanded.gears.len();
        if count == 0
            || count > MAXIMUM_FRAME_EXPRESSIONS
            || expanded.connections.len() + 1 != count
            || !expanded.activations.is_empty()
            || !expanded.shared_pools.is_empty()
            || input.track != ConnectionTrack::Payload
            || output.track != ConnectionTrack::Payload
        {
            return Err("DSP frame requires a finite expression chain".into());
        }

        let mut stages = Vec::with_capacity(count);
        let mut visited = BTreeSet::new();
        let mut next_gear = &input.gear_id;
        let mut next_port = &input.gear_port_id;
        let mut first_input_type = None;
        let mut prior_output_type = None;
        for index in 0..count {
            let gear = expanded
                .gears
                .iter()
                .find(|gear| &gear.gear_id == next_gear && visited.insert(next_gear))
                .ok_or("DSP frame chain has a missing or repeated Gear")?;
            let ([sink], [source]) = (gear.inputs.as_slice(), gear.outputs.as_slice()) else {
                return Err("DSP frame stage requires one input, output and program".into());
            };
            if &sink.port_id != next_port
                || sink.temporal != PortTemporal::Value
                || source.temporal != PortTemporal::Value
                || sink.abnormal_kind.is_some()
                || source.abnormal_kind.is_some()
                || !gear.resource_ports.is_empty()
                || !gear.pool_references.is_empty()
            {
                return Err("DSP frame stage must be a pure Value expression".into());
            }
            let program = checked_program(gear)?;
            if index == 0 {
                first_input_type = Some(program.input_type.clone());
            }
            if prior_output_type
                .as_ref()
                .is_some_and(|prior| prior != &program.input_type)
            {
                return Err("DSP frame expression Types differ across a Cord".into());
            }
            stages.push(
                PreparedPortableExpressionEvaluator::new(&program)
                    .map_err(|error| format!("prepare DSP frame stage: {error:?}"))?,
            );
            prior_output_type = Some(program.output_type);

            if index + 1 == count {
                if gear.gear_id != output.gear_id || source.port_id != output.gear_port_id {
                    return Err("DSP frame chain ends at a different output".into());
                }
            } else {
                let mut outgoing = expanded
                    .connections
                    .iter()
                    .filter(|cord| cord.source_gear_id == gear.gear_id);
                let cord = outgoing.next().ok_or("DSP frame chain ends early")?;
                if outgoing.next().is_some()
                    || cord.source_port_id != source.port_id
                    || cord.track != ConnectionTrack::Payload
                    || cord.temporal != PortTemporal::Value
                {
                    return Err("DSP frame requires a single normal Value Cord per stage".into());
                }
                next_gear = &cord.sink_gear_id;
                next_port = &cord.sink_port_id;
            }
        }
        let program = single_program(package, "instrument-sample")?;
        if first_input_type.as_ref() != Some(&program.input_type)
            || prior_output_type.as_ref() != Some(&program.input_type)
            || program.output_type
                != StructuredInfoType::leaf(kind_id("value/i32"))
                    .map_err(|_| "missing DSP sample Type")?
        {
            return Err("DSP sample projection differs from the frame output Type".into());
        }
        let state_type = program
            .input_type
            .canonical_bytes()
            .map_err(|error| format!("prepare DSP frame state Type: {error:?}"))?;
        let control = PreparedDspControl::prepare(package, &program.input_type)?;
        let sample_projection = PreparedPortableExpressionEvaluator::new(&program)
            .map_err(|error| format!("prepare DSP sample projection: {error:?}"))?;
        let state_capacity = stages
            .last()
            .ok_or("DSP frame chain is empty")?
            .output_capacity();
        Ok(Self {
            expanded_plot_id: expanded.expanded_plot_id.clone(),
            stages,
            sample_projection,
            control,
            state_type,
            block_state: Vec::with_capacity(state_capacity),
        })
    }

    pub fn expanded_plot_id(&self) -> &ExpandedPlotId {
        &self.expanded_plot_id
    }

    /// Compute one source-owned next state using prepared expression storage.
    pub fn evaluate(&mut self, state: &[u8]) -> Result<&[u8], PortableExpressionEvaluationRefusal> {
        evaluate_stages(&mut self.stages, state)
    }

    /// Render one bounded block into staging storage. The caller owns the
    /// committed state and may discard the staged samples if a frame refuses.
    pub fn render_block(
        &mut self,
        state: &[u8],
        samples: &mut [i16],
    ) -> Result<&[u8], PortableExpressionEvaluationRefusal> {
        self.render_controlled_block(state, &[], samples)
    }

    /// Apply each checked control before its addressed frame, preserving the
    /// state produced by the preceding frame. Offsets are relative to this block.
    pub fn render_controlled_block(
        &mut self,
        state: &[u8],
        controls: &[DspBlockControl<'_>],
        samples: &mut [i16],
    ) -> Result<&[u8], PortableExpressionEvaluationRefusal> {
        use PortableExpressionEvaluationRefusal as Refusal;
        if samples.is_empty()
            || samples.len() > MAXIMUM_DSP_BLOCK_FRAMES
            || state.len() > self.block_state.capacity()
            || controls.len() > samples.len()
            || controls
                .last()
                .is_some_and(|last| last.offset >= samples.len())
            || controls
                .windows(2)
                .any(|pair| pair[0].offset >= pair[1].offset)
        {
            return Err(Refusal::InvalidInput);
        }
        self.block_state.clear();
        self.block_state.extend_from_slice(state);
        let mut controls = controls.iter().peekable();
        for (offset, sample) in samples.iter_mut().enumerate() {
            let input = if let Some(control) = controls.next_if(|control| control.offset == offset)
            {
                self.control.apply(&self.block_state, control.encoded)?
            } else {
                &self.block_state
            };
            let next = evaluate_stages(&mut self.stages, input)?;
            let code = self.sample_projection.evaluate(next)?;
            let code = i32::from_le_bytes(code.try_into().map_err(|_| Refusal::InvalidProgram)?);
            *sample = i16::try_from(code).map_err(|_| Refusal::Arithmetic)?;
            self.block_state.clear();
            self.block_state.extend_from_slice(next);
        }
        Ok(&self.block_state)
    }
}

fn single_program(
    package: &DspSourcePackage,
    name: &str,
) -> Result<PortableExpressionProgram, String> {
    let graph = expand_canonical_plot_for_authoring(&package.checked, name, &package.profiles)
        .map_err(|error| format!("expand {name}: {error:?}"))?;
    let [gear] = graph.expanded.gears.as_slice() else {
        return Err(format!("{name} requires one checked expression"));
    };
    checked_program(gear)
}

fn checked_program(gear: &CheckedGear) -> Result<PortableExpressionProgram, String> {
    let [entry] = gear.configuration.as_slice() else {
        return Err("DSP stage requires one configuration entry".into());
    };
    let ("program", ConfigurationValue::Text(encoded)) = (entry.key.as_str(), &entry.value) else {
        return Err("DSP stage has no canonical program".into());
    };
    if gear.kind_contract_revision.as_str() != EXPRESSION_REVISION {
        return Err("DSP stage must be a checked expression".into());
    }
    PortableExpressionProgram::from_canonical_hex(encoded)
        .map_err(|error| format!("decode DSP stage: {error:?}"))
}

fn evaluate_stages<'a>(
    stages: &'a mut [PreparedPortableExpressionEvaluator],
    state: &[u8],
) -> Result<&'a [u8], PortableExpressionEvaluationRefusal> {
    let (first, remainder) = stages
        .split_first_mut()
        .ok_or(PortableExpressionEvaluationRefusal::InvalidProgram)?;
    let mut value = first.evaluate(state)?;
    for stage in remainder {
        value = stage.evaluate(value)?;
    }
    Ok(value)
}
