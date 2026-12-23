//! Bounded mono PCM framing around the package's checked Q14 equation.
use super::{single_program, DspSourcePackage, PreparedPortableExpressionEvaluator};
use alloc::{format, string::String};
use conduit_audio::{
    PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation, PCM_FRAME_HEADER_ENCODED_LEN,
};
use conduit_core::{
    validate_canonical_structured_value as validate, PreparedStructuredComposer as Composer,
    StructuredInfoTypeShape,
};
use conduit_plot::PortableExpressionEvaluationRefusal;

const CAPACITY: usize = crate::AUDIO_CONTINUOUS_TONE_PCM_BLOCK_BYTES as usize;

#[derive(Debug, PartialEq, Eq)]
pub enum LowPassRefusal {
    InvalidProfile,
    WrongInterval,
    Pending,
    Cancelled,
    InvalidSample,
    InvalidProgram,
    Expression(PortableExpressionEvaluationRefusal),
}

#[derive(Clone, Copy)]
struct Cursor {
    clock: u64,
    next_frame: u64,
    history: i32,
}

enum Realization {
    Portable(alloc::boxed::Box<PortableScratch>),
    CheckedQ14,
}

struct PortableScratch {
    equation: PreparedPortableExpressionEvaluator,
    frame: Composer,
    fields: [Composer; 6],
    order: [usize; 6],
}

/// Preparation owns all scratch storage. Each accepted block renews the
/// equation's finite work budget, carrying history across ordinary joins.
pub struct PreparedPcmLowPass {
    realization: Realization,
    retention: i32,
    committed: Option<Cursor>,
    pending: Option<(Cursor, usize)>,
    output: [u8; CAPACITY],
    cancelled: bool,
}

impl PreparedPcmLowPass {
    pub fn prepare(package: &DspSourcePackage, retention_q14: u64) -> Result<Self, String> {
        let program = single_program(package, "dsp/one-pole-value")?;
        Self::from_program(program, retention_q14)
    }

    /// Prepare the block Back only for its reviewed checked expression.
    /// A different program requires a new qualification before installation.
    pub fn prepare_q14_block(retention_q14: u64) -> Result<Self, String> {
        let program = Self::member_program()?;
        Self::qualified_block(program, retention_q14)
    }

    fn qualified_block(
        program: super::PortableExpressionProgram,
        retention_q14: u64,
    ) -> Result<Self, String> {
        const REVIEWED: [u8; 32] = [
            95, 39, 58, 250, 250, 176, 144, 87, 23, 130, 122, 82, 90, 162, 31, 215, 33, 125, 126,
            137, 58, 171, 35, 176, 116, 6, 229, 102, 63, 49, 146, 40,
        ];
        let bytes = program
            .canonical_bytes()
            .map_err(|error| format!("encode one-pole: {error:?}"))?;
        let identity = conduit_core::semantic_digest("dsp/one-pole-value", &bytes);
        if identity != REVIEWED {
            return Err(format!("unqualified one-pole block program {identity:?}"));
        }
        Self::new(Realization::CheckedQ14, retention_q14)
    }

    /// Check only the self-contained one-pole member during Host preparation.
    /// The complete DSP package also includes unrelated instruments and import proofs.
    pub fn prepare_member(retention_q14: u64) -> Result<Self, String> {
        Self::from_program(Self::member_program()?, retention_q14)
    }

    fn member_program() -> Result<super::PortableExpressionProgram, String> {
        use conduit_plot::{
            check_syntax_document, parse_syntax_document, ProfileCatalog, StartupCatalog,
        };
        let source = crate::audio_dsp_package::one_pole_source()?;
        let checked =
            check_syntax_document(&parse_syntax_document(&source), &StartupCatalog::new())
                .map_err(|e| format!("check one-pole: {e:?}"))?;
        let graph = super::expand_canonical_plot_for_authoring(
            &checked,
            "dsp/one-pole-value",
            &ProfileCatalog::new(),
        )
        .map_err(|e| format!("expand one-pole: {e:?}"))?;
        let [gear] = graph.expanded.gears.as_slice() else {
            return Err("expected one checked filter expression".into());
        };
        super::checked_program(gear)
    }

    fn from_program(
        program: super::PortableExpressionProgram,
        retention_q14: u64,
    ) -> Result<Self, String> {
        if retention_q14 > crate::PCM_LOW_PASS_MAX_RETENTION {
            return Err("invalid one-pole retention".into());
        }
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            return Err("expected OnePoleFrame".into());
        };
        let names = [
            "sample",
            "history",
            "retention_q14",
            "remaining",
            "reset",
            "cancelled",
        ];
        if fields.len() != names.len() {
            return Err("unexpected OnePoleFrame field count".into());
        }
        let mut order = [0; 6];
        let mut composers = alloc::vec::Vec::with_capacity(names.len());
        for (position, name) in names.iter().enumerate() {
            let index = fields
                .iter()
                .position(|field| field.name() == *name)
                .ok_or_else(|| format!("missing OnePoleFrame field {name}"))?;
            order[index] = position;
            let field = &fields[index];
            composers.push(
                Composer::new(field.value_type(), 128)
                    .map_err(|error| format!("prepare filter field: {error:?}"))?,
            );
        }
        let scratch = PortableScratch {
            equation: PreparedPortableExpressionEvaluator::new(&program)
                .map_err(|error| format!("prepare filter equation: {error:?}"))?,
            frame: Composer::new(&program.input_type, 2048)
                .map_err(|error| format!("prepare filter frame: {error:?}"))?,
            fields: composers
                .try_into()
                .map_err(|_| "invalid filter field count")?,
            order,
        };
        Self::new(
            Realization::Portable(alloc::boxed::Box::new(scratch)),
            retention_q14,
        )
    }

    fn new(realization: Realization, retention_q14: u64) -> Result<Self, String> {
        if retention_q14 > crate::PCM_LOW_PASS_MAX_RETENTION {
            return Err("invalid one-pole retention".into());
        }
        Ok(Self {
            realization,
            retention: retention_q14 as i32,
            committed: None,
            pending: None,
            output: [0; CAPACITY],
            cancelled: false,
        })
    }

    pub fn stage(&mut self, input: &[u8]) -> Result<&[u8], LowPassRefusal> {
        use LowPassRefusal::*;
        if self.cancelled {
            return Err(Cancelled);
        }
        if self.pending.is_some() {
            return Err(Pending);
        }
        let (header, payload) = PcmFrameHeader::decode_frame(input).map_err(|_| InvalidProfile)?;
        if input.len() > CAPACITY
            || header.layout != PcmChannelLayout::Mono
            || header.representation != PcmSampleRepresentation::Signed16LittleEndian
            || header.sample_rate_hz != 48_000
            || header.frame_count == 0
            || header.validate_payload(payload).is_err()
        {
            return Err(InvalidProfile);
        }
        let mut history = 0;
        if let Some(prior) = self.committed {
            if prior.clock != header.clock_id {
                return Err(WrongInterval);
            }
            if !header.discontinuity() {
                if prior.next_frame != header.start_frame {
                    return Err(WrongInterval);
                }
                history = prior.history;
            }
        }
        let next_frame = header
            .start_frame
            .checked_add(u64::from(header.frame_count))
            .ok_or(WrongInterval)?;
        self.output[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
        for (index, sample) in payload.as_chunks::<2>().0.iter().enumerate() {
            let raw = i16::from_le_bytes(*sample);
            let (low, next_history) = self.step(
                i32::from(raw),
                history,
                i32::from(header.frame_count) - index as i32,
            )?;
            let offset = PCM_FRAME_HEADER_ENCODED_LEN + 2 * index;
            history = next_history;
            let low = i16::try_from(low).map_err(|_| InvalidProgram)?;
            self.output[offset..offset + 2].copy_from_slice(&low.to_le_bytes());
        }
        self.pending = Some((
            Cursor {
                clock: header.clock_id,
                next_frame,
                history,
            },
            input.len(),
        ));
        Ok(&self.output[..input.len()])
    }

    fn step(
        &mut self,
        sample: i32,
        history: i32,
        remaining: i32,
    ) -> Result<(i32, i32), LowPassRefusal> {
        use LowPassRefusal::*;
        let Realization::Portable(scratch) = &mut self.realization else {
            // stage supplies positive remaining work, a reset-adjusted cursor
            // and one i16. The authored domain excludes its minimum. The two
            // nonnegative weights sum to 2^14, bounding the numerator by
            // 32767 * 2^14. Signed division truncates toward zero.
            if sample == i32::from(i16::MIN) {
                return Err(InvalidSample);
            }
            let low = (sample * (16384 - self.retention) + history * self.retention) / 16384;
            return Ok((low, low));
        };
        let [a, b, c, d, e, f] = &mut scratch.fields;
        let leaf = |_: conduit_core::StructuredInfoRefusal| InvalidProgram;
        let values = [
            validate(a.leaf(&sample.to_le_bytes()).map_err(leaf)?).map_err(leaf)?,
            validate(b.leaf(&history.to_le_bytes()).map_err(leaf)?).map_err(leaf)?,
            validate(c.leaf(&self.retention.to_le_bytes()).map_err(leaf)?).map_err(leaf)?,
            validate(d.leaf(&remaining.to_le_bytes()).map_err(leaf)?).map_err(leaf)?,
            validate(e.leaf(&[0]).map_err(leaf)?).map_err(leaf)?,
            validate(f.leaf(&[0]).map_err(leaf)?).map_err(leaf)?,
        ];
        let frame = scratch
            .frame
            .record(&scratch.order.map(|index| values[index]))
            .map_err(leaf)?;
        let outcome =
            validate(scratch.equation.evaluate(frame).map_err(Expression)?).map_err(leaf)?;
        let samples = outcome
            .variant_payload("samples")
            .map_err(leaf)?
            .ok_or(InvalidSample)?;
        let read = |name| {
            let value = samples
                .record_field(name)
                .map_err(leaf)?
                .ok_or(InvalidProgram)?
                .primitive_bytes("value/i32")
                .map_err(leaf)?;
            Ok::<_, LowPassRefusal>(i32::from_le_bytes(
                value.try_into().map_err(|_| InvalidProgram)?,
            ))
        };
        Ok((read("low")?, read("history")?))
    }

    pub fn pending_pcm(&self) -> Option<&[u8]> {
        self.pending.map(|(_, len)| &self.output[..len])
    }
    pub fn commit(&mut self) -> bool {
        let Some((cursor, _)) = self.pending.take() else {
            return false;
        };
        self.committed = Some(cursor);
        true
    }
    pub fn discard(&mut self) {
        self.pending = None;
    }
    pub fn cancel(&mut self) {
        self.discard();
        self.cancelled = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn q14_block_rejects_a_different_checked_program() {
        let mut program = PreparedPcmLowPass::member_program().unwrap();
        program.input_maximum_bytes = Some(16384);
        assert!(PreparedPcmLowPass::qualified_block(program, 8192)
            .err()
            .unwrap()
            .contains("unqualified"));
    }
}
