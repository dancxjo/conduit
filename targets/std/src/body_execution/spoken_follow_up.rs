//! Owner-held continuity for one spoken encounter in one Body Play.
//! The caller supplies monotonic observations from the same clock and
//! records only admitted turns. Mask refreshes do not restart the interval.
use conduit_core::{ActivePlayId, Quantity, StructuredInfoTypeShape, Unit, DURATION_INFO_ID};
use conduit_plot::{PortableExpressionProgram, PreparedPortableExpressionEvaluator};
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
pub enum FollowUpRefusal {
    Contract,
    WrongPlay,
    ClockRegression,
    ElapsedOverflow,
    Evaluation,
}

pub struct PreparedSpokenFollowUp {
    evaluator: PreparedPortableExpressionEvaluator,
}

pub struct ActiveSpokenFollowUp {
    observed: Option<Instant>,
    play: ActivePlayId,
    last: Option<Instant>,
    evaluator: PreparedPortableExpressionEvaluator,
}

impl PreparedSpokenFollowUp {
    pub fn prepare(program: &PortableExpressionProgram) -> Result<Self, FollowUpRefusal> {
        if !matches!(program.input_type.shape(), StructuredInfoTypeShape::Leaf(kind) if kind.as_str() == DURATION_INFO_ID)
            || !matches!(program.output_type.shape(), StructuredInfoTypeShape::Leaf(kind) if kind.as_str() == "value/bool")
        {
            return Err(FollowUpRefusal::Contract);
        }
        Ok(Self {
            evaluator: PreparedPortableExpressionEvaluator::new(program)
                .map_err(|_| FollowUpRefusal::Contract)?,
        })
    }

    pub fn bind(self, play: ActivePlayId) -> ActiveSpokenFollowUp {
        ActiveSpokenFollowUp {
            play,
            observed: None,
            last: None,
            evaluator: self.evaluator,
        }
    }
}

impl ActiveSpokenFollowUp {
    pub(super) fn play(&self) -> &ActivePlayId {
        &self.play
    }
    fn observe(&mut self, now: Instant) -> Result<(), FollowUpRefusal> {
        if self.observed.is_some_and(|prior| now < prior) {
            return Err(FollowUpRefusal::ClockRegression);
        }
        self.observed = Some(now);
        Ok(())
    }

    pub(super) fn accept_observed(&mut self) {
        self.last = self.observed;
    }

    pub fn admitted(&mut self, play: &ActivePlayId, now: Instant) -> Result<(), FollowUpRefusal> {
        if play != &self.play {
            return Err(FollowUpRefusal::WrongPlay);
        }
        self.observe(now)?;
        self.accept_observed();
        Ok(())
    }

    pub fn current(&mut self, play: &ActivePlayId, now: Instant) -> Result<bool, FollowUpRefusal> {
        if play != &self.play {
            return Ok(false);
        }
        self.observe(now)?;
        let Some(last) = self.last else {
            return Ok(false);
        };
        let age = now
            .checked_duration_since(last)
            .ok_or(FollowUpRefusal::ClockRegression)?;
        let nanos = i128::try_from(age.as_nanos()).map_err(|_| FollowUpRefusal::ElapsedOverflow)?;
        let elapsed = Quantity::from_decimal(nanos, 0, Unit::Nanosecond)
            .map_err(|_| FollowUpRefusal::ElapsedOverflow)?;
        match self
            .evaluator
            .evaluate(&elapsed.encode())
            .map_err(|_| FollowUpRefusal::Evaluation)?
        {
            [1] => Ok(true),
            [0] => {
                self.last = None;
                Ok(false)
            }
            _ => Err(FollowUpRefusal::Evaluation),
        }
    }
}
