//! One shared complete-round traversal with explicit scoring provenance.
//! Existing authored Source owns legality, lexical branching, rank and merge.
use super::AnalysisEpochOwner;
use crate::{generated::LanguageAnalysisInitialRawBeam, *};
use alloc::{string::String, vec::Vec};
use conduit_plot::rust_binding::NativeBindingRefusal;
#[path = "analysis_round_evidence_view.rs"]
mod evidence_view;
#[path = "analysis_fallback_io.rs"]
pub(super) mod io;
use evidence_view::RoundEvidence;
pub use evidence_view::{RoundObservation, RoundObservationIter, RoundObservations};

pub use io::{
    FallbackObservationProvider, FallbackOperationObservation, PreparedFallbackRoundPrograms,
    MAXIMUM_ROUND_BYTES, MAXIMUM_ROUND_OBSERVATIONS,
};
#[path = "analysis_round_cursor.rs"]
pub mod cursor;
#[cfg(all(
    feature = "parser-model",
    target_has_atomic = "ptr",
    target_has_atomic = "8"
))]
#[path = "analysis_learned_round.rs"]
pub mod learned;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisRoundMode {
    ZeroScoreFallback,
    AuthenticatedCategorical,
}
#[derive(Debug)]
pub enum FallbackRoundRefusal {
    Native(NativeBindingRefusal),
    Program,
    Cursor(cursor::CursorRefusal),
    Completion(cursor::installed_completion::InstalledCompletionRefusal),
    Evaluation,
    Bound,
    IncompleteTrace {
        operation: alloc::string::String,
        input: Vec<u8>,
    },
    ExtraObservation,
    ForeignObservation,
    Admission,
    Generation,
    Stale,
    Capacity,
    Closed,
    Model,
    Numerical,
    #[cfg(all(
        feature = "parser-model",
        target_has_atomic = "ptr",
        target_has_atomic = "8"
    ))]
    NumericalChannel(conduit_ai::integer_categorical_step::channel::CategoricalChannelRefusal),
    PendingNumerical,
}
pub struct PreparedFallbackRound {
    owner_instance: super::EpochInstance,
    mode: AnalysisRoundMode,
    evidence: RoundEvidence,
    generation: u64,
    prior: super::beam_slot::SharedBeam,
    lexical: super::EpochShared<LanguageLexicalTape>,
    result: super::beam_slot::SharedBeam,
    next_identity: u64,
}
pub struct FallbackRoundPreparationFailure {
    pub refusal: FallbackRoundRefusal,
    pub observations: Vec<FallbackOperationObservation>,
}
pub struct FallbackRoundApplyFailure {
    pub refusal: FallbackRoundRefusal,
    pub prepared: PreparedFallbackRound,
}
impl PreparedFallbackRound {
    pub fn profile(&self) -> &'static str {
        match self.mode {
            AnalysisRoundMode::ZeroScoreFallback => {
                "language/complete-round/beam4/zero-score-fallback@1"
            }
            AnalysisRoundMode::AuthenticatedCategorical => {
                "language/complete-round/beam4/authenticated-categorical@1"
            }
        }
    }
    pub fn mode(&self) -> AnalysisRoundMode {
        self.mode
    }
    #[cfg(all(
        feature = "parser-model",
        target_has_atomic = "ptr",
        target_has_atomic = "8"
    ))]
    pub fn learned_evidence(&self) -> &[learned::LearnedBranchEvidence] {
        self.hosted_learned_evidence().unwrap_or_default()
    }
    #[cfg(all(
        feature = "parser-model",
        target_has_atomic = "ptr",
        target_has_atomic = "8"
    ))]
    /// Typed evidence exists only in the explicitly allocating hosted profile.
    /// Retained rounds expose their original canonical/numerical custody below.
    pub fn hosted_learned_evidence(&self) -> Option<&[learned::LearnedBranchEvidence]> {
        self.evidence.hosted_learned()
    }
    #[cfg(all(
        feature = "parser-model",
        target_has_atomic = "ptr",
        target_has_atomic = "8"
    ))]
    fn hosted_learned_mut(&mut self) -> &mut Vec<learned::LearnedBranchEvidence> {
        match &mut self.evidence {
            RoundEvidence::Hosted { learned, .. } => learned,
            RoundEvidence::Retained(_) => unreachable!("hosted preparation builder only"),
        }
    }
    pub fn prior(&self) -> &LanguageParserScorerBeam {
        self.prior.get()
    }
    pub fn result(&self) -> &LanguageParserScorerBeam {
        self.result.get()
    }
    pub fn observations(&self) -> RoundObservations<'_> {
        self.evidence.observations()
    }
    pub fn retained_evidence(&self) -> Option<&cursor::retained_evidence::RetainedRoundEvidence> {
        self.evidence.retained()
    }
    pub fn source_id(&self) -> &'static str {
        crate::parser_commitment::COMMITMENT_SOURCE_ID
    }
}
impl<'a> AnalysisEpochOwner<'a> {
    pub fn prepare_fallback_round(
        &self,
        programs: &PreparedFallbackRoundPrograms,
        observations: Vec<FallbackOperationObservation>,
    ) -> Result<PreparedFallbackRound, FallbackRoundPreparationFailure> {
        cursor::hosted::trace(self, programs, observations)
    }
    pub fn prepare_fallback_round_with(
        &self,
        programs: &PreparedFallbackRoundPrograms,
        provider: &mut dyn FallbackObservationProvider,
    ) -> Result<PreparedFallbackRound, FallbackRoundPreparationFailure> {
        cursor::hosted::fallback(self, programs, provider)
    }
    // Same full guard for hosted application and pre-consumption retained preparation.
    fn round_refusal(
        &self,
        owner_instance: &super::EpochInstance,
        context: &[String; 5],
        generation: u64,
        prior: &LanguageParserScorerBeam,
        lexical: &LanguageLexicalTape,
    ) -> Option<FallbackRoundRefusal> {
        if self.session.is_closed() {
            Some(FallbackRoundRefusal::Closed)
        } else if self
            .frontiers()
            .stable_through
            .is_some_and(|stable| stable > self.frontiers().committed)
            || !owner_instance.matches(&self.instance)
            || !round_context_matches(self, context)
            || generation != self.generation
            || prior != self.beam.get()
            || lexical != self.lexical().tape()
        {
            Some(FallbackRoundRefusal::Stale)
        } else if super::require_receipt_capacity(
            self.rounds.len(),
            self.round_limit,
            self.rounds.capacity(),
        )
        .is_err()
        {
            Some(FallbackRoundRefusal::Capacity)
        } else if self.generation.checked_add(1).is_none() {
            Some(FallbackRoundRefusal::Generation)
        } else {
            None
        }
    }
    // Pressure/stale refusal returns the complete receipt without allocating.
    #[allow(clippy::result_large_err)]
    pub fn apply_fallback_round(
        &mut self,
        prepared: PreparedFallbackRound,
    ) -> Result<(), FallbackRoundApplyFailure> {
        let refusal = self.round_refusal(
            &prepared.owner_instance,
            prepared.evidence.context(),
            prepared.generation,
            prepared.prior.get(),
            &prepared.lexical,
        );
        if let Some(refusal) = refusal {
            return Err(FallbackRoundApplyFailure { refusal, prepared });
        }
        self.beam = prepared.result.clone();
        self.identity_cursor = prepared.next_identity;
        self.generation += 1;
        self.rounds.push(prepared);
        Ok(())
    }
    pub fn fallback_rounds(&self) -> &[PreparedFallbackRound] {
        &self.rounds
    }
}
fn numeric(s: &LanguageParserState) -> Result<LanguageParserNumericState, FallbackRoundRefusal> {
    LanguageParserNumericState::new(
        s.basis().clone(),
        *s.committed(),
        *s.depth(),
        *s.heads(),
        s.relation0().clone(),
        s.relation1().clone(),
        s.relation2().clone(),
        s.relation3().clone(),
        *s.stack(),
        *s.token_count(),
        *s.unread(),
    )
    .map_err(FallbackRoundRefusal::Native)
}
fn raw_hyp(
    s: &LanguageParserScorerHypothesis,
) -> Result<LanguageParserScorerRawHypothesis, FallbackRoundRefusal> {
    use FallbackRoundRefusal::Native;
    let p = s.parser();
    let raw = LanguageParserRawHypothesis::new(
        *p.active(),
        *p.identity(),
        *p.score(),
        numeric(p.state())?,
    )
    .map_err(Native)?;
    LanguageParserScorerRawHypothesis::new(*s.choices(), raw, *s.selected()).map_err(Native)
}
fn raw_beam(
    b: &LanguageParserScorerBeam,
) -> Result<LanguageAnalysisInitialRawBeam, FallbackRoundRefusal> {
    LanguageAnalysisInitialRawBeam::new(
        raw_hyp(b.candidate0())?,
        raw_hyp(b.candidate1())?,
        raw_hyp(b.candidate2())?,
        raw_hyp(b.candidate3())?,
    )
    .map_err(FallbackRoundRefusal::Native)
}
#[path = "analysis_fallback_frontier.rs"]
pub mod frontier;

fn round_context(owner: &AnalysisEpochOwner<'_>) -> [String; 5] {
    let context = owner.session.context();
    [
        context.stream,
        context.subject,
        context.epoch,
        context.producer,
        context.policy,
    ]
    .map(|part| String::from(part.as_str()))
}

fn round_context_matches(owner: &AnalysisEpochOwner<'_>, expected: &[String; 5]) -> bool {
    let context = owner.session.context();
    [
        context.stream,
        context.subject,
        context.epoch,
        context.producer,
        context.policy,
    ]
    .iter()
    .zip(expected)
    .all(|(actual, expected)| actual.as_str() == expected.as_str())
}
