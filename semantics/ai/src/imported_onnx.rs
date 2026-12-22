//! Checkpoint-local names bound to existing semantic model ports during preparation.

use crate::{
    onnx_metadata::{
        inspect_onnx_with_branches, inspect_onnx_with_limit, inspected_onnx_operators,
        OnnxDimension, OnnxMetadata, OnnxMetadataRefusal, OnnxOperator, OnnxPort,
        MAXIMUM_ONNX_BYTES,
    },
    AdmittedModelResource, ModelDimensionConstraint, ModelPortConstraint, ModelValueConstraint,
};
use alloc::{string::String, vec::Vec};
use conduit_core::semantic_digest;

pub const ONNX_FORMAT_PROFILE: &str = "model/onnx@1";
pub const ONNX_SIDECAR_PROFILE: &str = "model/onnx-bounded-signature@1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPortBinding {
    pub semantic_port: String,
    pub graph_name: String,
}

/// Ordered by semantic signature port order, independently for each direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnnxSidecar {
    pub graph_sha256: [u8; 32],
    pub graph_name: String,
    pub signature_identity: [u8; 32],
    pub inputs: Vec<ImportedPortBinding>,
    pub outputs: Vec<ImportedPortBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedOnnxRefusal {
    Metadata(OnnxMetadataRefusal),
    Format,
    Signature,
    GraphName,
    PortCount,
    PortName,
    Presence,
    Dtype,
    Rank,
    Dimension,
    SymbolBounds,
    DefaultNumericPolicy,
}

/// Cannot be constructed from a claimed digest alone: retains the already
/// admitted immutable bytes and read grant alongside checked metadata.
pub struct ImportedOnnxResource {
    resource: AdmittedModelResource,
    metadata: OnnxMetadata,
    sidecar: OnnxSidecar,
    sidecar_identity: [u8; 32],
    branch_inventory: Option<Vec<OnnxOperator>>,
}

enum InspectionProfile {
    Flat { maximum_bytes: usize },
    SingleLevelIf,
}

impl ImportedOnnxResource {
    pub fn bind(
        resource: AdmittedModelResource,
        sidecar: &OnnxSidecar,
    ) -> Result<Self, ImportedOnnxRefusal> {
        Self::bind_with_inspection_budget(resource, sidecar, MAXIMUM_ONNX_BYTES)
    }

    /// Prepare an already admitted resource under the caller's explicit byte budget.
    pub fn bind_with_inspection_budget(
        resource: AdmittedModelResource,
        sidecar: &OnnxSidecar,
        maximum_graph_bytes: usize,
    ) -> Result<Self, ImportedOnnxRefusal> {
        Self::bind_profile(
            resource,
            sidecar,
            InspectionProfile::Flat {
                maximum_bytes: maximum_graph_bytes,
            },
        )
    }

    /// Inspect one level of single-output conditionals under the standard
    /// graph byte ceiling. The distinct sidecar requires independent review
    /// of the exact checkpoint, including both arms, by the selected Back.
    pub fn bind_with_branches(
        resource: AdmittedModelResource,
        sidecar: &OnnxSidecar,
    ) -> Result<Self, ImportedOnnxRefusal> {
        Self::bind_profile(resource, sidecar, InspectionProfile::SingleLevelIf)
    }

    fn bind_profile(
        resource: AdmittedModelResource,
        sidecar: &OnnxSidecar,
        inspection: InspectionProfile,
    ) -> Result<Self, ImportedOnnxRefusal> {
        use ImportedOnnxRefusal as R;
        if resource.artifact().format_profile != ONNX_FORMAT_PROFILE {
            return Err(R::Format);
        }
        let signature = resource.signature();
        if signature.operations.get().as_slice() != [crate::ModelOperation::Infer] {
            return Err(R::Signature);
        }
        if signature.semantic_digest().map_err(|_| R::Signature)? != sidecar.signature_identity {
            return Err(R::Signature);
        }
        let (metadata, branch_inventory, profile) = match inspection {
            InspectionProfile::Flat { maximum_bytes } => (
                inspect_onnx_with_limit(resource.bytes(), sidecar.graph_sha256, maximum_bytes)
                    .map_err(R::Metadata)?,
                None,
                ONNX_SIDECAR_PROFILE,
            ),
            InspectionProfile::SingleLevelIf => {
                let (metadata, operators) =
                    inspect_onnx_with_branches(resource.bytes(), sidecar.graph_sha256)
                        .map_err(R::Metadata)?;
                (
                    metadata,
                    Some(operators),
                    "model/onnx-bounded-if-signature@1",
                )
            }
        };
        if metadata.graph_name != sidecar.graph_name {
            return Err(R::GraphName);
        }
        let mut symbols = Vec::new();
        validate_ports(
            &metadata.inputs,
            signature.inputs.get().as_slice(),
            &sidecar.inputs,
            &mut symbols,
        )?;
        validate_ports(
            &metadata.outputs,
            signature.outputs.get().as_slice(),
            &sidecar.outputs,
            &mut symbols,
        )?;
        // Defaults describe real graph inputs, but never relax the checked
        // semantic presence. Validate the concrete values under its policy.
        for (port, binding) in signature
            .inputs
            .get()
            .as_slice()
            .iter()
            .zip(&sidecar.inputs)
        {
            let Some(default) = metadata
                .input_defaults
                .iter()
                .find(|item| item.graph_name == binding.graph_name)
            else {
                continue;
            };
            let ModelValueConstraint::Tensor(value) = &port.value else {
                return Err(R::Signature);
            };
            let tensor = value.constraint();
            for (axis, n) in tensor.axes.get().as_slice().iter().zip(&default.dimensions) {
                if let ModelDimensionConstraint::Bounded(bounds) = &axis.dimension {
                    if n < bounds.minimum() || n > bounds.maximum() {
                        return Err(R::Dimension);
                    }
                }
            }
            crate::model_tensor_numeric::validate(
                tensor.numeric_policy,
                tensor.elements.get().as_slice()[0],
                Some(&resource.bytes()[default.range.clone()]),
            )
            .map_err(|_| R::DefaultNumericPolicy)?;
        }
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&resource.descriptor_identity());
        bytes.extend_from_slice(&sidecar.graph_sha256);
        bytes.extend_from_slice(&sidecar.signature_identity);
        push_text(&mut bytes, &sidecar.graph_name);
        for bindings in [&sidecar.inputs, &sidecar.outputs] {
            bytes.extend_from_slice(&(bindings.len() as u16).to_le_bytes());
            for binding in bindings {
                push_text(&mut bytes, &binding.semantic_port);
                push_text(&mut bytes, &binding.graph_name);
            }
        }
        let sidecar_identity = semantic_digest(profile, &bytes);
        Ok(Self {
            resource,
            metadata,
            sidecar: sidecar.clone(),
            sidecar_identity,
            branch_inventory,
        })
    }

    pub fn resource(&self) -> &AdmittedModelResource {
        &self.resource
    }
    pub fn metadata(&self) -> &OnnxMetadata {
        &self.metadata
    }
    pub(crate) fn operators(&self) -> Result<Vec<OnnxOperator>, OnnxMetadataRefusal> {
        match &self.branch_inventory {
            Some(operators) => Ok(operators.clone()),
            None => inspected_onnx_operators(self.resource.bytes()),
        }
    }

    /// Borrow the exact little-endian graph default by its semantic input name.
    /// This is inspection, not authority to omit the port during execution.
    pub fn input_default(&self, semantic_port: &str) -> Option<(&[u64], &[u8])> {
        let binding = self
            .sidecar
            .inputs
            .iter()
            .find(|item| item.semantic_port == semantic_port)?;
        let default = self
            .metadata
            .input_defaults
            .iter()
            .find(|item| item.graph_name == binding.graph_name)?;
        Some((
            &default.dimensions,
            &self.resource.bytes()[default.range.clone()],
        ))
    }

    pub fn sidecar(&self) -> &OnnxSidecar {
        &self.sidecar
    }
    pub fn sidecar_identity(&self) -> [u8; 32] {
        self.sidecar_identity
    }
}

fn validate_ports(
    graph: &[OnnxPort],
    semantic: &[ModelPortConstraint],
    bindings: &[ImportedPortBinding],
    symbols: &mut Vec<(String, u64, u64)>,
) -> Result<(), ImportedOnnxRefusal> {
    use ImportedOnnxRefusal as R;
    if graph.len() != semantic.len() || semantic.len() != bindings.len() {
        return Err(R::PortCount);
    }
    for (index, (port, binding)) in semantic.iter().zip(bindings).enumerate() {
        if port.identity.get() != &binding.semantic_port
            || bindings[..index]
                .iter()
                .any(|b| b.graph_name == binding.graph_name)
        {
            return Err(R::PortName);
        }
        let imported = graph
            .iter()
            .find(|p| p.name == binding.graph_name)
            .ok_or(R::PortName)?;
        if port.presence != imported.presence {
            return Err(R::Presence);
        }
        let ModelValueConstraint::Tensor(value) = &port.value else {
            return Err(R::Signature);
        };
        let tensor = value.constraint();
        if tensor.elements.get().as_slice() != [imported.element] {
            return Err(R::Dtype);
        }
        let axes = tensor.axes.get().as_slice();
        if axes.len() != imported.dimensions.len() {
            return Err(R::Rank);
        }
        for (axis, dimension) in axes.iter().zip(&imported.dimensions) {
            let (minimum, maximum) = match &axis.dimension {
                ModelDimensionConstraint::Fixed(v) => (*v.value(), *v.value()),
                ModelDimensionConstraint::Bounded(v) => (*v.minimum(), *v.maximum()),
            };
            match dimension {
                OnnxDimension::Fixed(n) if minimum != *n || maximum != *n => {
                    return Err(R::Dimension)
                }
                OnnxDimension::Symbol(name) => {
                    if minimum == 0 || maximum < minimum {
                        return Err(R::Dimension);
                    }
                    if let Some((_, min, max)) = symbols.iter().find(|(s, _, _)| s == name) {
                        if (*min, *max) != (minimum, maximum) {
                            return Err(R::SymbolBounds);
                        }
                    } else {
                        symbols.push((name.clone(), minimum, maximum));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn push_text(bytes: &mut Vec<u8>, text: &str) {
    // All strings were matched against bounded checked metadata/signature names.
    bytes.extend_from_slice(&(text.len() as u16).to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
}
