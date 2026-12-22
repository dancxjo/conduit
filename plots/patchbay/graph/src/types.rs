//! Finite typed graph facts for graphical Patchbay renderers.

use crate::prelude::*;

use conduit_core::{
    CheckedPlotId, CheckedValueContract, ExpandedPlotId, GearId, KindId, KindIdentity,
    PortDescriptor, PortTemporal, SourceDocumentId, ValueConstraintRefusal,
};

pub const MAX_PATCHBAY_GEARS: usize = 128;
pub const MAX_PATCHBAY_PORTS: usize = 512;
pub const MAX_PATCHBAY_CORDS: usize = 512;
pub const MAX_PATCHBAY_SUBJECTS: usize =
    MAX_PATCHBAY_GEARS + MAX_PATCHBAY_PORTS + MAX_PATCHBAY_CORDS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchbayGraphError {
    TooManyGears,
    TooManyPorts,
    TooManyCords,
    TooManySubjects,
    TooManyControls,
    InvalidConfigurationContract,
    MissingCordEndpoint,
    CordContractMismatch,
    InvalidSourceProvenance,
    StaleGraphBasis,
    UnknownSubject,
    NoValueContract,
}

impl core::fmt::Display for PatchbayGraphError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let message = match self {
            Self::TooManyGears => "Patchbay graph exceeds its finite Gear bound",
            Self::TooManyPorts => "Patchbay graph exceeds its finite Port bound",
            Self::TooManyCords => "Patchbay graph exceeds its finite Cord bound",
            Self::TooManySubjects => "Patchbay graph exceeds its finite subject bound",
            Self::TooManyControls => "Patchbay Gear exceeds its finite Front-control bound",
            Self::InvalidConfigurationContract => {
                "Patchbay Gear configuration differs from its authoritative Kind contract"
            }
            Self::MissingCordEndpoint => "Patchbay Cord does not name two admitted exact Ports",
            Self::CordContractMismatch => {
                "Patchbay Cord Info or temporal contract differs from its exact Ports"
            }
            Self::InvalidSourceProvenance => {
                "Patchbay Source provenance differs from its exact expanded graph"
            }
            Self::StaleGraphBasis => "Patchbay selection candidate names a stale expanded Plot",
            Self::UnknownSubject => "Patchbay inspector subject is not in the typed graph",
            Self::NoValueContract => {
                "Patchbay subject has no exact checked value contract to preflight"
            }
        };
        formatter.write_str(message)
    }
}

impl core::error::Error for PatchbayGraphError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchbaySubjectKind {
    Gear,
    Composition,
    FaceInput,
    FaceOutput,
    PortInput,
    PortOutput,
    Cord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchbayPortCompatibility {
    Compatible,
    DuplicateCord,
    UnknownPort,
    InvalidDirection,
    IncompatibleInfo {
        source: KindId,
        sink: KindId,
    },
    IncompatibleTemporal {
        source: PortTemporal,
        sink: PortTemporal,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchbayConnectionCandidate {
    pub sink_identity: String,
    pub compatibility: PatchbayPortCompatibility,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayPort {
    pub identity: String,
    pub gear_id: GearId,
    pub descriptor: PortDescriptor,
    pub value_contract: Option<CheckedValueContract>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayFrontPort {
    pub identity: String,
    pub descriptor: PortDescriptor,
    pub value_contract: Option<CheckedValueContract>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayCompositionBinding {
    pub front_port: String,
    pub internal_port: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayComposition {
    pub identity: String,
    pub gear_name: String,
    pub back_name: String,
    pub checked_plot_id: CheckedPlotId,
    pub inputs: Vec<PatchbayFrontPort>,
    pub outputs: Vec<PatchbayFrontPort>,
    pub input_bindings: Vec<PatchbayCompositionBinding>,
    pub output_bindings: Vec<PatchbayCompositionBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayGear {
    pub identity: String,
    pub gear_id: GearId,
    pub kind_id: KindId,
    pub kind_contract_revision: KindIdentity,
    pub source_plot: String,
    pub plot_path: Vec<String>,
    pub inputs: Vec<PatchbayPort>,
    pub outputs: Vec<PatchbayPort>,
    /// Direct, finite controls projected from the exact checked configuration
    /// and its authoritative Kind contract. This is never a configuration store.
    pub controls: Vec<crate::FaceControl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<PatchbayActivation>,
}

/// Static activation facts tied to the checked child and the authored startup.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayActivation {
    pub child_plot: String,
    pub child_checked_plot_id: CheckedPlotId,
    pub maximum_items: u16,
    pub accumulator_kind: Option<KindId>,
    pub initial_digest: Option<[u8; 32]>,
}

/// Source declaration facts attached to the exact enclosing Cord contract.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayCordSource {
    pub source_document_id: SourceDocumentId,
    pub checked_plot_id: CheckedPlotId,
    pub source_plot: String,
    pub plot_path: Vec<String>,
    pub source_span: conduit_plot::Span,
    pub origin: conduit_plot::ExpandedConnectionOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayCord {
    /// Absent for unproven bindings or ambiguous connection origins.
    pub source_origin: Option<PatchbayCordSource>,
    pub identity: String,
    pub source_port: String,
    pub sink_port: String,
    pub value_kind: KindId,
    pub temporal: PortTemporal,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PatchbayGraph {
    pub source_document_id: SourceDocumentId,
    pub checked_plot_id: CheckedPlotId,
    pub expanded_plot_id: ExpandedPlotId,
    pub plot_name: String,
    pub front_inputs: Vec<PatchbayFrontPort>,
    pub front_outputs: Vec<PatchbayFrontPort>,
    pub compositions: Vec<PatchbayComposition>,
    pub gears: Vec<PatchbayGear>,
    pub cords: Vec<PatchbayCord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchbayInspection {
    pub subject_identity: String,
    pub subject_kind: PatchbaySubjectKind,
    pub exact_facts: Vec<String>,
}

/// One exact contract preflight for a candidate canonical value.
///
/// This is inspectable prediction, not an observed runtime Sign. A Mask may
/// explain it before commitment; observed acceptance/refusal evidence remains
/// owned by the semantic interaction boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchbayValuePreflight {
    pub subject_identity: String,
    pub contract: CheckedValueContract,
    pub disposition: PatchbayValueDisposition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchbayValueDisposition {
    Accepted,
    Refused(ValueConstraintRefusal),
}

/// Exact pre-admission subject resolved from renderer-local geometry.
///
/// This contains no coordinates or platform identity. Binding the subject to its expanded Plot
/// prevents a retained hit target from being applied to a replacement projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchbaySubjectRef {
    pub expanded_plot_id: ExpandedPlotId,
    pub subject_identity: String,
}
