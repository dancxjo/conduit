//! Validate canonical named tensor values against the existing semantic signature.
use crate::{
    ModelDimensionConstraint, ModelPortConstraint, ModelPortPresence, ModelSignature,
    ModelValueConstraint,
};
use conduit_data::{
    NamedTensorBundle, NamedTensorBundleRefusal, NamedTensorBundleView, NamedTensorView,
    TensorAxisRole, TensorBacking, TensorBackingView, TensorElement, TensorValue,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelTensorIoRefusal {
    Signature,
    Bundle(NamedTensorBundleRefusal),
    UnknownPort,
    MissingPort,
    Dtype,
    Rank,
    Dimension,
    AxisRole,
    ByteBound,
    NonFinite,
    NumericPolicyUnverifiable,
    ResourceBinding,
    ResourceContentMismatch,
}

impl ModelSignature {
    pub fn validate_named_inputs(
        &self,
        inputs: &NamedTensorBundle,
    ) -> Result<(), ModelTensorIoRefusal> {
        self.validate()
            .map_err(|_| ModelTensorIoRefusal::Signature)?;
        inputs.validate().map_err(ModelTensorIoRefusal::Bundle)?;
        validate_ports(self.inputs.get().as_slice(), TensorValues::Owned(inputs))
    }

    pub fn validate_named_outputs(
        &self,
        outputs: &NamedTensorBundle,
    ) -> Result<(), ModelTensorIoRefusal> {
        self.validate()
            .map_err(|_| ModelTensorIoRefusal::Signature)?;
        outputs.validate().map_err(ModelTensorIoRefusal::Bundle)?;
        validate_ports(self.outputs.get().as_slice(), TensorValues::Owned(outputs))
    }
}

/// Immutable bytes already held by the caller for one named tensor. The
/// reference is the full canonical encoding, including version and lifetime.
/// Constructing this view confers no authority to acquire or retain a resource.
#[derive(Clone, Copy)]
pub struct ModelTensorResource<'a> {
    pub port: &'a str,
    pub encoded_reference: &'a [u8],
    pub bytes: &'a [u8],
}

/// Output bindings use the same custody contract as inputs.
pub use ModelTensorResource as ModelOutputResource;

/// Signature laws are checked once before Play. Input views retain the Data
/// owner's exact canonical schema and validation; they never open resources.
pub struct PreparedModelTensorIo {
    signature: ModelSignature,
}
impl PreparedModelTensorIo {
    pub fn prepare(signature: &ModelSignature) -> Result<Self, ModelTensorIoRefusal> {
        signature
            .validate()
            .map_err(|_| ModelTensorIoRefusal::Signature)?;
        Ok(Self {
            signature: signature.clone(),
        })
    }
    pub fn signature(&self) -> &ModelSignature {
        &self.signature
    }
    pub fn validate_inputs(
        &self,
        values: &NamedTensorBundleView<'_>,
    ) -> Result<(), ModelTensorIoRefusal> {
        validate_ports(
            self.signature.inputs.get().as_slice(),
            TensorValues::Borrowed(values),
        )
    }
    /// Validate the complete binding of an already admitted input. Every
    /// resource-backed port needs its exact canonical reference and contents,
    /// even when the numeric policy permits arbitrary bit patterns. The
    /// caller keeps the underlying read grant live through consumption.
    pub fn validate_inputs_with_resources(
        &self,
        values: &NamedTensorBundleView<'_>,
        resources: &[ModelTensorResource<'_>],
    ) -> Result<(), ModelTensorIoRefusal> {
        validate_bound_ports(
            self.signature.inputs.get().as_slice(),
            TensorValues::Borrowed(values),
            Some(resources),
        )
    }
    pub fn validate_outputs(
        &self,
        values: &NamedTensorBundleView<'_>,
    ) -> Result<(), ModelTensorIoRefusal> {
        validate_ports(
            self.signature.outputs.get().as_slice(),
            TensorValues::Borrowed(values),
        )
    }
    /// Check the exact bytes of every resource-backed output in caller custody.
    /// The Host remains responsible for admission, lifetime and immutability
    /// through consumption. This check performs no acquisition or copying.
    pub fn validate_outputs_with_resources(
        &self,
        values: &NamedTensorBundleView<'_>,
        resources: &[ModelOutputResource<'_>],
    ) -> Result<(), ModelTensorIoRefusal> {
        validate_bound_ports(
            self.signature.outputs.get().as_slice(),
            TensorValues::Borrowed(values),
            Some(resources),
        )
    }

    /// Commit a single resource-backed result only after every output passes
    /// the signature and content checks. Other outputs must be inline. The
    /// caller owns admission and must check request and runtime identity first.
    pub fn publish_tensor_output<'a>(
        &self,
        values: &NamedTensorBundleView<'_>,
        port: &str,
        candidate: conduit_data::TensorGenerationCandidate<'a>,
    ) -> Result<&'a [u8], ModelTensorIoRefusal> {
        self.validate_outputs_with_resources(
            values,
            &[ModelOutputResource {
                port,
                encoded_reference: candidate.encoded_reference(),
                bytes: candidate.bytes(),
            }],
        )?;
        Ok(candidate.publish())
    }

    pub fn validate_owned_outputs(
        &self,
        values: &NamedTensorBundle,
    ) -> Result<(), ModelTensorIoRefusal> {
        values.validate().map_err(ModelTensorIoRefusal::Bundle)?;
        validate_ports(
            self.signature.outputs.get().as_slice(),
            TensorValues::Owned(values),
        )
    }
}

pub(crate) enum TensorValues<'borrow, 'data> {
    Owned(&'borrow NamedTensorBundle),
    Borrowed(&'borrow NamedTensorBundleView<'data>),
}
enum Tensor<'borrow, 'data> {
    Owned(&'borrow TensorValue),
    Borrowed(&'borrow NamedTensorView<'data>),
}
impl<'borrow, 'data> TensorValues<'borrow, 'data> {
    fn unknown_port(&self, ports: &[ModelPortConstraint]) -> bool {
        let known = |name: &str| ports.iter().any(|port| port.identity.get() == name);
        match self {
            Self::Owned(values) => values.get().iter().any(|value| !known(&value.name)),
            Self::Borrowed(values) => values.values().any(|value| !known(value.name)),
        }
    }
    fn find(&self, name: &str) -> Option<Tensor<'borrow, 'data>> {
        match self {
            Self::Owned(values) => values
                .get()
                .iter()
                .find(|value| value.name == name)
                .map(|value| Tensor::Owned(&value.value)),
            Self::Borrowed(values) => values
                .values()
                .find(|value| value.name == name)
                .map(Tensor::Borrowed),
        }
    }
}
impl Tensor<'_, '_> {
    fn element(&self) -> TensorElement {
        match self {
            Self::Owned(value) => value.element,
            Self::Borrowed(value) => value.element,
        }
    }
    fn dimensions(&self) -> &[u64] {
        match self {
            Self::Owned(value) => value.dimensions.as_slice(),
            Self::Borrowed(value) => value.dimensions(),
        }
    }
    fn axis_matches(&self, index: usize, role: &TensorAxisRole) -> bool {
        match self {
            Self::Owned(value) => value
                .axes
                .as_slice()
                .get(index)
                .is_some_and(|axis| &axis.role == role),
            Self::Borrowed(value) => value
                .axis_role(index)
                .is_ok_and(|actual| actual.matches(role)),
        }
    }
    fn inline_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Owned(value) => match &value.backing {
                TensorBacking::Inline(payload) => Some(payload.as_slice()),
                TensorBacking::Resource(_) => None,
            },
            Self::Borrowed(value) => match value.backing {
                TensorBackingView::Inline(payload) => Some(payload),
                TensorBackingView::Resource { .. } => None,
            },
        }
    }
    fn byte_count(&self) -> Result<u64, ModelTensorIoRefusal> {
        match self {
            Self::Owned(value) => value
                .byte_count()
                .map_err(|_| ModelTensorIoRefusal::ByteBound),
            Self::Borrowed(value) => Ok(value.byte_count()),
        }
    }
}

pub(crate) fn validate_ports(
    ports: &[ModelPortConstraint],
    values: TensorValues<'_, '_>,
) -> Result<(), ModelTensorIoRefusal> {
    validate_bound_ports(ports, values, None)
}

fn validate_bound_ports(
    ports: &[ModelPortConstraint],
    values: TensorValues<'_, '_>,
    resources: Option<&[ModelTensorResource<'_>]>,
) -> Result<(), ModelTensorIoRefusal> {
    let mut matched = 0;
    use ModelTensorIoRefusal as R;
    if resources.is_some_and(|held| held.len() > conduit_data::MAXIMUM_NAMED_TENSORS) {
        return Err(R::ResourceBinding);
    }
    if values.unknown_port(ports) {
        return Err(R::UnknownPort);
    }
    for port in ports {
        let Some(tensor) = values.find(port.identity.get()) else {
            if port.presence == ModelPortPresence::Required {
                return Err(R::MissingPort);
            }
            continue;
        };
        let constraint = match &port.value {
            ModelValueConstraint::Tensor(value) => value.constraint(),
            ModelValueConstraint::SampledSignal(value) => value.constraint(),
            ModelValueConstraint::ProbabilisticTensor(value) => value.constraint(),
            ModelValueConstraint::ProbabilisticSignal(value) => value.constraint(),
        };
        if !constraint
            .elements
            .get()
            .as_slice()
            .contains(&tensor.element())
        {
            return Err(R::Dtype);
        }
        let axes = constraint.axes.get().as_slice();
        if axes.len() != tensor.dimensions().len() {
            return Err(R::Rank);
        }
        for (index, (axis, dimension)) in axes.iter().zip(tensor.dimensions()).enumerate() {
            let valid = match &axis.dimension {
                ModelDimensionConstraint::Fixed(value) => dimension == value.value(),
                ModelDimensionConstraint::Bounded(value) => {
                    dimension >= value.minimum() && dimension <= value.maximum()
                }
            };
            if !valid {
                return Err(R::Dimension);
            }
            if !tensor.axis_matches(index, &axis.role) {
                return Err(R::AxisRole);
            }
        }
        if tensor.byte_count()? > constraint.maximum_bytes {
            return Err(R::ByteBound);
        }
        let mut bytes = tensor.inline_bytes();
        if let (Some(resources), Tensor::Borrowed(value)) = (resources, &tensor) {
            if let TensorBackingView::Resource { encoded, .. } = value.backing {
                let mut bindings = resources
                    .iter()
                    .filter(|resource| resource.port == value.name);
                let resource = bindings.next().ok_or(R::ResourceBinding)?;
                // Never select one of two competing bindings by list order.
                if bindings.next().is_some() || resource.encoded_reference != encoded {
                    return Err(R::ResourceBinding);
                }
                if resource.bytes.len() as u64 != value.byte_count() {
                    return Err(R::ByteBound);
                }
                if conduit_data::tensor_content_digest(resource.bytes) != value.content_digest {
                    return Err(R::ResourceContentMismatch);
                }
                matched += 1;
                bytes = Some(resource.bytes);
            }
        }
        crate::model_tensor_numeric::validate(constraint.numeric_policy, tensor.element(), bytes)?;
    }
    // Bundle and signature names are unique. An unmatched entry includes
    // duplicates, unknown names and attempts to replace inline values.
    if resources.is_some_and(|resources| matched != resources.len()) {
        return Err(R::ResourceBinding);
    }
    Ok(())
}

/// Retention is a separate owner decision after a model emits a value.
/// Preserve storage pressure separately from model and descriptor refusals.
#[derive(Debug, PartialEq, Eq)]
pub enum ModelOutputRetentionRefusal {
    Model(ModelTensorIoRefusal),
    Storage(conduit_data::DataGenerationRefusal),
    Descriptor(conduit_data::NamedTensorOutputRefusal),
    NotSingleInlineOutput,
    MetadataMismatch,
}

impl PreparedModelTensorIo {
    /// Retain one complete inline result in caller-admitted storage. The
    /// returned descriptor borrows the reusable writer. Only its backing
    /// changes, including when the signature allows several valid dtypes or
    /// does not constrain axis identities and units.
    pub fn retain_inline_output<'a>(
        &self,
        values: &NamedTensorBundleView<'_>,
        store: &mut conduit_data::PreparedTensorGenerationStore,
        writer: &'a mut conduit_data::PreparedTensorGenerationOutput,
    ) -> Result<NamedTensorBundleView<'a>, ModelOutputRetentionRefusal> {
        use ModelOutputRetentionRefusal as R;
        self.validate_outputs(values).map_err(R::Model)?;
        let mut outputs = values.values();
        let source = outputs.next().ok_or(R::NotSingleInlineOutput)?;
        let TensorBackingView::Inline(bytes) = source.backing else {
            return Err(R::NotSingleInlineOutput);
        };
        if outputs.next().is_some() {
            return Err(R::NotSingleInlineOutput);
        }
        let candidate = store.stage(bytes).map_err(R::Storage)?;
        let descriptor = writer
            .write(&candidate, source.dimensions())
            .map_err(R::Descriptor)?;
        let retained = descriptor.values().next().ok_or(R::MetadataMismatch)?;
        if retained.name != source.name
            || retained.element != source.element
            || retained.dimensions() != source.dimensions()
            || retained.axes().value_node() != source.axes().value_node()
            || retained.content_digest != source.content_digest
        {
            return Err(R::MetadataMismatch);
        }
        self.publish_tensor_output(&descriptor, source.name, candidate)
            .map_err(R::Model)?;
        Ok(descriptor)
    }
}
