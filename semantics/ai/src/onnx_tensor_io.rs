//! Preparation validation of actual tensor shapes against imported symbols.
use crate::{
    imported_onnx::{ImportedOnnxResource, ImportedPortBinding},
    onnx_metadata::{OnnxDimension, OnnxPort},
    ModelPortPresence, ModelTensorIoRefusal,
};
use conduit_data::NamedTensorBundle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedOnnxTensorRefusal {
    Semantic(ModelTensorIoRefusal),
    InvalidBinding,
    SymbolMismatch,
    SymbolBound,
}

impl ImportedOnnxResource {
    pub fn validate_named_inputs(
        &self,
        inputs: &NamedTensorBundle,
    ) -> Result<(), ImportedOnnxTensorRefusal> {
        self.resource()
            .signature()
            .validate_named_inputs(inputs)
            .map_err(ImportedOnnxTensorRefusal::Semantic)?;
        symbols(
            &self.metadata().inputs,
            &self.sidecar().inputs,
            inputs,
            true,
            &mut [None; 256],
            &mut 0,
        )
    }

    /// Outputs must agree with symbols in the actual corresponding inputs,
    /// not merely fall within independently matching dimension envelopes.
    pub fn validate_named_outputs(
        &self,
        inputs: &NamedTensorBundle,
        outputs: &NamedTensorBundle,
    ) -> Result<(), ImportedOnnxTensorRefusal> {
        self.resource()
            .signature()
            .validate_named_inputs(inputs)
            .map_err(ImportedOnnxTensorRefusal::Semantic)?;
        self.resource()
            .signature()
            .validate_named_outputs(outputs)
            .map_err(ImportedOnnxTensorRefusal::Semantic)?;
        let mut values = [None; 256];
        let mut count = 0;
        symbols(
            &self.metadata().inputs,
            &self.sidecar().inputs,
            inputs,
            true,
            &mut values,
            &mut count,
        )?;
        symbols(
            &self.metadata().outputs,
            &self.sidecar().outputs,
            outputs,
            false,
            &mut values,
            &mut count,
        )
    }
}

fn symbols<'a>(
    graph: &'a [OnnxPort],
    bindings: &[ImportedPortBinding],
    tensors: &NamedTensorBundle,
    input: bool,
    values: &mut [Option<(&'a str, u64)>; 256],
    count: &mut usize,
) -> Result<(), ImportedOnnxTensorRefusal> {
    use ImportedOnnxTensorRefusal as R;
    for binding in bindings {
        let port = graph
            .iter()
            .find(|p| p.name == binding.graph_name)
            .ok_or(R::InvalidBinding)?;
        let Some(named) = tensors
            .get()
            .iter()
            .find(|t| t.name == binding.semantic_port)
        else {
            if input && port.presence == ModelPortPresence::Optional {
                continue;
            }
            return Err(R::InvalidBinding);
        };
        let tensor = &named.value;
        if port.dimensions.len() != tensor.dimensions.len() {
            return Err(R::InvalidBinding);
        }
        for (dimension, actual) in port.dimensions.iter().zip(tensor.dimensions.iter()) {
            if let OnnxDimension::Symbol(name) = dimension {
                if let Some((_, previous)) = values[..*count]
                    .iter()
                    .flatten()
                    .find(|(s, _)| *s == name.as_str())
                {
                    if previous != actual {
                        return Err(R::SymbolMismatch);
                    }
                } else {
                    let slot = values.get_mut(*count).ok_or(R::SymbolBound)?;
                    *slot = Some((name, *actual));
                    *count += 1;
                }
            }
        }
    }
    Ok(())
}

impl ImportedOnnxResource {
    /// Opt into graph defaults during preparation. Only absent inputs with a
    /// verified inline initializer are filled. A supplied value always wins,
    /// including when invalid. The resulting bundle is ordinary explicit input.
    /// The caller budgets the total number of initializer bytes to copy.
    pub fn prepare_inputs_with_defaults(
        &self,
        mut supplied: alloc::vec::Vec<conduit_data::NamedTensor>,
        mut default_bytes: usize,
    ) -> Result<NamedTensorBundle, ImportedOnnxTensorRefusal> {
        use crate::ModelValueConstraint;
        use conduit_data::{
            tensor_content_digest, NamedTensor, NamedTensorBundleRefusal, TensorAxis,
            TensorBacking, TensorValue, MAXIMUM_NAMED_TENSORS,
        };
        use conduit_plot::rust_binding::{BoundedBytes, BoundedSequence};
        use ImportedOnnxTensorRefusal::{InvalidBinding, Semantic};
        use ModelTensorIoRefusal::{Bundle, ByteBound};

        let count = Semantic(Bundle(NamedTensorBundleRefusal::Count));
        if supplied.len() > MAXIMUM_NAMED_TENSORS {
            return Err(count);
        }
        for port in self.resource().signature().inputs.get().as_slice() {
            let name = port.identity.get();
            if supplied.iter().any(|item| &item.name == name) {
                continue;
            }
            let Some((shape, bytes)) = self.input_default(name) else {
                continue;
            };
            if supplied.len() == MAXIMUM_NAMED_TENSORS {
                return Err(count);
            }
            default_bytes = default_bytes
                .checked_sub(bytes.len())
                .ok_or(Semantic(ByteBound))?;
            let ModelValueConstraint::Tensor(value) = &port.value else {
                return Err(InvalidBinding);
            };
            let tensor = value.constraint();
            let [element] = tensor.elements.get().as_slice() else {
                return Err(InvalidBinding);
            };
            let axes = tensor.axes.get().as_slice().iter().map(|axis| TensorAxis {
                role: axis.role.clone(),
                identity: None,
                unit: None,
            });
            supplied.push(NamedTensor {
                name: name.clone(),
                value: TensorValue {
                    element: *element,
                    dimensions: BoundedSequence::try_from_iter(shape.iter().copied())
                        .map_err(|_| InvalidBinding)?,
                    axes: BoundedSequence::try_from_iter(axes).map_err(|_| InvalidBinding)?,
                    backing: TensorBacking::Inline(
                        BoundedBytes::new(bytes).ok_or(Semantic(ByteBound))?,
                    ),
                    content_digest: tensor_content_digest(bytes),
                },
            });
        }
        let bundle = NamedTensorBundle::from_values(supplied).map_err(|e| Semantic(Bundle(e)))?;
        self.validate_named_inputs(&bundle)?;
        Ok(bundle)
    }
}
