//! Preparation-only evidence for checked arithmetic in one pure expression Gear.

use crate::expression_definition::PURE_EXPRESSION_REVISION;
use crate::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    BinaryOperator, ExpandedCanonicalPlot, PortableExpressionNode, PortableExpressionOperation,
    PortableExpressionProgram, ProfileCatalog, StartupCatalog,
};
use alloc::vec::Vec;
use conduit_core::{
    CheckedPlotId, ConfigurationValue, ExpandedPlotId, GearId, KindIdentity, SourceDocumentId,
};
use serde::{Deserialize, Serialize};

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithmeticEvidenceRefusal {
    Capacity,
    Source,
    Expansion,
    Contract,
    Program,
    ClaimMismatch,
}

impl ArithmeticEvidence {
    pub fn verify(
        &self,
        source: &str,
        plot: &str,
        expected_gear: &GearId,
        startup: &StartupCatalog,
        profiles: &ProfileCatalog,
    ) -> Result<(), ArithmeticEvidenceRefusal> {
        if self.sites.len() > usize::from(MAXIMUM_NODES)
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
        if Self::from_expanded(&expanded.expanded, expected_gear)? != *self {
            return Err(ArithmeticEvidenceRefusal::ClaimMismatch);
        }
        Ok(())
    }

    pub fn from_expanded(
        expanded: &ExpandedCanonicalPlot,
        gear_id: &GearId,
    ) -> Result<Self, ArithmeticEvidenceRefusal> {
        expanded
            .validate_expansion()
            .map_err(|_| ArithmeticEvidenceRefusal::Expansion)?;
        let gear = expanded
            .gears
            .iter()
            .find(|gear| &gear.gear_id == gear_id)
            .filter(|gear| gear.kind_contract_revision.as_str() == PURE_EXPRESSION_REVISION)
            .ok_or(ArithmeticEvidenceRefusal::Contract)?;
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
        let program = PortableExpressionProgram::from_canonical_hex(program)
            .map_err(|_| ArithmeticEvidenceRefusal::Program)?;
        let mut sites = Vec::new();
        collect(&program.root, &mut 0, &mut sites)?;
        Ok(Self {
            source_document_id: expanded.source_document_id.clone(),
            checked_plot_id: expanded.checked_plot_id.clone(),
            expanded_plot_id: expanded.expanded_plot_id.clone(),
            gear_id: gear_id.clone(),
            kind_contract_revision: gear.kind_contract_revision.clone(),
            sites,
        })
    }
}

fn collect(
    node: &PortableExpressionNode,
    next: &mut u16,
    sites: &mut Vec<ArithmeticSite>,
) -> Result<(), ArithmeticEvidenceRefusal> {
    use PortableExpressionOperation as Op;
    let index = *next;
    if index >= MAXIMUM_NODES {
        return Err(ArithmeticEvidenceRefusal::Capacity);
    }
    *next += 1;
    let mut visit = |child| collect(child, next, sites);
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
                sites.push(ArithmeticSite {
                    node: index,
                    operation,
                    disposition: if *proven {
                        ArithmeticDisposition::StaticallyEstablished
                    } else {
                        ArithmeticDisposition::CheckedAtPlay
                    },
                });
            }
            collect(left, next, sites)?;
            collect(right, next, sites)?;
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
        Op::ValueContract { value, .. }
        | Op::Projection { value, .. }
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
