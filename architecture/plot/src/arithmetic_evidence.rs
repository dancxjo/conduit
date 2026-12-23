//! Preparation-only evidence for checked arithmetic in one pure expression Gear.

use crate::expression_definition::PURE_EXPRESSION_REVISION;
use crate::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    BinaryOperator, CheckedGear, ExpandedCanonicalPlot, PortableExpressionNode,
    PortableExpressionOperation, PortableExpressionProgram, PortableExpressionProjection,
    ProfileCatalog, StartupCatalog,
};
use alloc::vec::Vec;
use conduit_core::{
    verify_plan, ArtifactId, CheckedPlotId, ConfigurationValue, ExecutionProfileId, ExpandedPlotId,
    GearId, ImplementationId, KindIdentity, PlacementId, Plan, SourceDocumentId,
    StructuredInfoTypeShape,
};
use serde::{Deserialize, Serialize};

mod recurrence;
pub use recurrence::{FiniteRecurrenceEvidence, FiniteRecurrenceRefusal};

const MAXIMUM_PROGRAM_HEX_BYTES: usize = 64 * 1024;
const MAXIMUM_NODES: u16 = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArithmeticOperation {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArithmeticDisposition {
    StaticallyEstablished,
    CheckedAtPlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArithmeticSite {
    /// Zero-based preorder index in the exact checked program.
    pub node: u16,
    pub operation: ArithmeticOperation,
    pub disposition: ArithmeticDisposition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixedCollectionIndex {
    /// Zero-based preorder index in the exact checked program.
    pub node: u16,
    pub index: u16,
    pub extent: u16,
}

/// Transportable claim. Verify against independently known Source and Gear
/// before using it as evidence. A receipt conveys no execution authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArithmeticEvidence {
    pub source_document_id: SourceDocumentId,
    pub checked_plot_id: CheckedPlotId,
    pub expanded_plot_id: ExpandedPlotId,
    pub gear_id: GearId,
    pub kind_contract_revision: KindIdentity,
    pub sites: Vec<ArithmeticSite>,
    pub collection_indices: Vec<FixedCollectionIndex>,
}

/// Expectations supplied by an owner that has independently qualified a Back.
pub struct ArithmeticBackAnchor<'a> {
    pub placement_id: &'a PlacementId,
    pub implementation_id: &'a ImplementationId,
    pub execution_profile_id: &'a ExecutionProfileId,
    pub artifact_id: &'a ArtifactId,
}

#[derive(Debug)]
pub struct VerifiedArithmeticEvidence {
    evidence: ArithmeticEvidence,
    gear: CheckedGear,
    recurrence_fore: Option<recurrence::RecurrenceFore>,
}

impl VerifiedArithmeticEvidence {
    /// Check correspondence with a sealed placement and an independent Back
    /// expectation. The source proof cannot qualify the Back implementation.
    pub fn verify_placement(
        &self,
        plan: &Plan,
        anchor: &ArithmeticBackAnchor<'_>,
    ) -> Result<(), ArithmeticEvidenceRefusal> {
        if plan.source_document_id != self.evidence.source_document_id
            || plan.checked_plot_id != self.evidence.checked_plot_id
            || plan.expanded_plot_id != self.evidence.expanded_plot_id
            || !verify_plan(plan)
        {
            return Err(ArithmeticEvidenceRefusal::Plan);
        }
        let mut matches = plan
            .fragments
            .iter()
            .flat_map(|fragment| &fragment.placements)
            .filter(|gear| &gear.placement_id == anchor.placement_id);
        let Some(selected) = matches.next() else {
            return Err(ArithmeticEvidenceRefusal::Placement);
        };
        if matches.next().is_some()
            || &selected.implementation_id != anchor.implementation_id
            || &selected.execution_profile_id != anchor.execution_profile_id
            || &selected.artifact_id != anchor.artifact_id
            || selected.gear_id != self.gear.gear_id
            || selected.kind_id != self.gear.kind_id
            || selected.kind_contract_revision != self.gear.kind_contract_revision
            || selected.configuration != self.gear.configuration
            || selected.inputs != self.gear.inputs
            || selected.outputs != self.gear.outputs
            || selected.semantic_contract != self.gear.semantic_contract
            || selected.terminal_transductions != self.gear.terminal_transductions
            || !selected.host_calls.is_empty()
        {
            return Err(ArithmeticEvidenceRefusal::Placement);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithmeticEvidenceRefusal {
    Capacity,
    Source,
    Expansion,
    Contract,
    Program,
    ClaimMismatch,
    Plan,
    Placement,
}

impl ArithmeticEvidence {
    pub fn verify(
        &self,
        source: &str,
        plot: &str,
        expected_gear: &GearId,
        startup: &StartupCatalog,
        profiles: &ProfileCatalog,
    ) -> Result<VerifiedArithmeticEvidence, ArithmeticEvidenceRefusal> {
        if self
            .sites
            .len()
            .saturating_add(self.collection_indices.len())
            > usize::from(MAXIMUM_NODES)
            || source.len() > crate::MAXIMUM_PLOT_SOURCE_BYTES
        {
            return Err(ArithmeticEvidenceRefusal::Capacity);
        }
        if &self.gear_id != expected_gear {
            return Err(ArithmeticEvidenceRefusal::ClaimMismatch);
        }
        let syntax = parse_syntax_document(source);
        if syntax.source_document_id() != self.source_document_id {
            return Err(ArithmeticEvidenceRefusal::ClaimMismatch);
        }
        let checked = check_syntax_document(&syntax, startup)
            .map_err(|_| ArithmeticEvidenceRefusal::Source)?;
        let expanded = expand_canonical_plot_for_authoring(&checked, plot, profiles)
            .map_err(|_| ArithmeticEvidenceRefusal::Expansion)?;
        let (evidence, gear) = read_expanded(&expanded.expanded, expected_gear)?;
        if evidence != *self {
            return Err(ArithmeticEvidenceRefusal::ClaimMismatch);
        }
        Ok(VerifiedArithmeticEvidence {
            evidence,
            gear: gear.clone(),
            recurrence_fore: recurrence::RecurrenceFore::for_gear(&expanded, gear),
        })
    }

    pub fn from_expanded(
        expanded: &ExpandedCanonicalPlot,
        gear_id: &GearId,
    ) -> Result<Self, ArithmeticEvidenceRefusal> {
        read_expanded(expanded, gear_id).map(|(evidence, _)| evidence)
    }
}

fn read_expanded<'a>(
    expanded: &'a ExpandedCanonicalPlot,
    gear_id: &GearId,
) -> Result<(ArithmeticEvidence, &'a CheckedGear), ArithmeticEvidenceRefusal> {
    let gear = expanded
        .gears
        .iter()
        .find(|gear| &gear.gear_id == gear_id)
        .filter(|gear| gear.kind_contract_revision.as_str() == PURE_EXPRESSION_REVISION)
        .ok_or(ArithmeticEvidenceRefusal::Contract)?;
    expanded
        .validate_expansion()
        .map_err(|_| ArithmeticEvidenceRefusal::Expansion)?;
    let program = decode_program(gear)?;
    let mut claims = ExpressionClaims::default();
    collect(&program.root, &mut claims)?;
    let evidence = ArithmeticEvidence {
        source_document_id: expanded.source_document_id.clone(),
        checked_plot_id: expanded.checked_plot_id.clone(),
        expanded_plot_id: expanded.expanded_plot_id.clone(),
        gear_id: gear_id.clone(),
        kind_contract_revision: gear.kind_contract_revision.clone(),
        sites: claims.arithmetic,
        collection_indices: claims.collection_indices,
    };
    Ok((evidence, gear))
}

fn decode_program(
    gear: &CheckedGear,
) -> Result<PortableExpressionProgram, ArithmeticEvidenceRefusal> {
    let program = gear
        .configuration
        .iter()
        .find_map(|entry| match &entry.value {
            ConfigurationValue::Text(program) if entry.key == "program" => Some(program),
            _ => None,
        })
        .ok_or(ArithmeticEvidenceRefusal::Contract)?;
    if program.len() > MAXIMUM_PROGRAM_HEX_BYTES {
        return Err(ArithmeticEvidenceRefusal::Capacity);
    }
    PortableExpressionProgram::from_canonical_hex(program)
        .map_err(|_| ArithmeticEvidenceRefusal::Program)
}

#[derive(Default)]
struct ExpressionClaims {
    visited: u16,
    arithmetic: Vec<ArithmeticSite>,
    collection_indices: Vec<FixedCollectionIndex>,
}

fn collect(
    node: &PortableExpressionNode,
    claims: &mut ExpressionClaims,
) -> Result<(), ArithmeticEvidenceRefusal> {
    use PortableExpressionOperation as Op;
    let index = claims.visited;
    if index >= MAXIMUM_NODES {
        return Err(ArithmeticEvidenceRefusal::Capacity);
    }
    claims.visited += 1;
    let mut visit = |child| collect(child, claims);
    match &node.operation {
        Op::Binary {
            operator,
            proven,
            left,
            right,
        } => {
            let arithmetic = match operator {
                BinaryOperator::Add => Some(ArithmeticOperation::Add),
                BinaryOperator::Subtract => Some(ArithmeticOperation::Subtract),
                BinaryOperator::Multiply => Some(ArithmeticOperation::Multiply),
                BinaryOperator::Divide => Some(ArithmeticOperation::Divide),
                BinaryOperator::Remainder => Some(ArithmeticOperation::Remainder),
                _ => None,
            };
            if let Some(operation) = arithmetic {
                claims.arithmetic.push(ArithmeticSite {
                    node: index,
                    operation,
                    disposition: if *proven {
                        ArithmeticDisposition::StaticallyEstablished
                    } else {
                        ArithmeticDisposition::CheckedAtPlay
                    },
                });
            }
            collect(left, claims)?;
            collect(right, claims)?;
        }
        Op::Binding { initializer, body } => {
            visit(initializer)?;
            visit(body)?;
        }
        Op::Match { scrutinee, arms } => {
            visit(scrutinee)?;
            for (_, body) in arms {
                visit(body)?;
            }
        }
        Op::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            visit(condition)?;
            visit(when_true)?;
            visit(when_false)?;
        }
        Op::Projection { value, member } => {
            if let (
                PortableExpressionProjection::TupleIndex(position),
                StructuredInfoTypeShape::Collection { length, .. },
            ) = (member, value.value_type.shape())
            {
                if position >= &length {
                    return Err(ArithmeticEvidenceRefusal::Program);
                }
                claims.collection_indices.push(FixedCollectionIndex {
                    node: index,
                    index: *position,
                    extent: length,
                });
            }
            collect(value, claims)?;
        }
        Op::QualifiedQuantity { value, .. }
        | Op::ValueContract { value, .. }
        | Op::Unary { operand: value, .. }
        | Op::Variant { payload: value, .. } => visit(value)?,
        Op::Record(fields) => {
            for (_, value) in fields {
                visit(value)?;
            }
        }
        Op::Collection(values)
        | Op::Tuple(values)
        | Op::SemanticCall {
            arguments: values, ..
        } => {
            for value in values {
                visit(value)?;
            }
        }
        Op::Input | Op::Local(_) | Op::Literal(_) | Op::Constant(_) | Op::CanonicalLiteral(_) => {}
    }
    Ok(())
}
