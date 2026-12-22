//! Prepared Value-to-closing-Flow traversal of an exact bounded collection.
use alloc::{vec, vec::Vec};
use conduit_core::{
    validate_canonical_structured_value, CheckedValueContract, StructuredInfoType,
    StructuredInfoTypeShape,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    Failure, FailureCode, PortId,
};
use core::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowTraversePreparationError {
    CollectionType,
    ElementType,
    Capacity,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Input,
    Loaded,
    Emit,
    Staged,
    Complete,
}

/// Holds one admitted collection and emits its leaves in canonical order.
pub struct FlowTraverseBack {
    type_bytes: Vec<u8>,
    element: CheckedValueContract,
    input: Vec<u8>,
    ranges: Vec<Range<usize>>,
    element_schema: Vec<u8>,
    output: Vec<u8>,
    index: usize,
    phase: Phase,
}

impl FlowTraverseBack {
    pub fn prepare(
        collection: &StructuredInfoType,
        element: CheckedValueContract,
        input_maximum: u32,
        maximum_items: u16,
    ) -> Result<Self, FlowTraversePreparationError> {
        let mut representation = collection;
        while let StructuredInfoTypeShape::Nominal {
            representation: inner,
            ..
        } = representation.shape()
        {
            representation = inner;
        }
        let (member, shape_capacity) = match representation.shape() {
            StructuredInfoTypeShape::Collection { element, length } => (element, length),
            StructuredInfoTypeShape::Sequence {
                element,
                maximum_items,
                ..
            } => (element, maximum_items),
            _ => return Err(FlowTraversePreparationError::CollectionType),
        };
        let member_kind = match member.shape() {
            StructuredInfoTypeShape::Leaf(kind) => kind.clone(),
            _ => member
                .profile()
                .map_err(|_| FlowTraversePreparationError::ElementType)?
                .value_kind()
                .clone(),
        };
        if member_kind != element.value_kind {
            return Err(FlowTraversePreparationError::ElementType);
        }
        let element_schema = match member.shape() {
            StructuredInfoTypeShape::Leaf(_) => Vec::new(),
            _ => member
                .canonical_bytes()
                .map_err(|_| FlowTraversePreparationError::ElementType)?,
        };
        if shape_capacity > maximum_items
            || maximum_items == 0
            || element.maximum_bytes as usize > conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES
            || input_maximum == 0
            || input_maximum as usize > conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES
        {
            return Err(FlowTraversePreparationError::Capacity);
        }
        let type_bytes = collection
            .canonical_bytes()
            .map_err(|_| FlowTraversePreparationError::CollectionType)?;
        if type_bytes.len() + 5 > input_maximum as usize {
            return Err(FlowTraversePreparationError::Capacity);
        }
        if element_schema.len() > element.maximum_bytes as usize {
            return Err(FlowTraversePreparationError::Capacity);
        }
        let output = Vec::with_capacity(if element_schema.is_empty() {
            0
        } else {
            element.maximum_bytes as usize
        });
        Ok(Self {
            type_bytes,
            element,
            input: vec![0; input_maximum as usize],
            ranges: Vec::with_capacity(usize::from(shape_capacity)),
            element_schema,
            output,
            index: 0,
            phase: Phase::Input,
        })
    }

    pub fn allocation_capacity(&self) -> usize {
        self.type_bytes.capacity()
            + self.input.capacity()
            + self.element_schema.capacity()
            + self.output.capacity()
            + self.ranges.capacity() * core::mem::size_of::<Range<usize>>()
    }

    fn stage_collection(&mut self, bytes: &[u8]) -> Result<(), ()> {
        if bytes.len() > self.input.len() {
            return Err(());
        }
        let collection = validate_canonical_structured_value(bytes).map_err(|_| ())?;
        if collection.type_bytes() != self.type_bytes {
            return Err(());
        }
        let elements = collection.collection_elements().map_err(|_| ())?;
        if elements.remaining() > self.ranges.capacity() {
            return Err(());
        }
        self.ranges.clear();
        for element in elements {
            let element = element.map_err(|_| ())?;
            let payload = if self.element_schema.is_empty() {
                let [0, _, _, _, _, payload @ ..] = element.value_node() else {
                    return Err(());
                };
                self.element.validate(payload).map_err(|_| ())?;
                payload
            } else {
                if element.type_bytes() != self.element_schema
                    || self
                        .element_schema
                        .len()
                        .saturating_add(element.value_node().len())
                        > self.output.capacity()
                {
                    return Err(());
                }
                self.output.clear();
                self.output.extend_from_slice(&self.element_schema);
                self.output.extend_from_slice(element.value_node());
                self.element.validate(&self.output).map_err(|_| ())?;
                element.value_node()
            };
            let start = payload
                .as_ptr()
                .addr()
                .checked_sub(bytes.as_ptr().addr())
                .ok_or(())?;
            self.ranges.push(start..start + payload.len());
        }
        self.output.clear();
        self.input[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
}

impl<const PORTS: usize> StepBack<PORTS> for FlowTraverseBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, inputs: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let port = PortId(0);
        match self.phase {
            Phase::Input | Phase::Loaded => {
                let Some(reference) = io.input(port) else {
                    return StepOutcome::Await;
                };
                let Some(bytes) = inputs.input(port) else {
                    return invalid();
                };
                if bytes.len() != reference.byte_len as usize
                    || self.stage_collection(bytes).is_err()
                {
                    return invalid();
                }
                if io.consume(port).is_err() {
                    return invalid();
                }
                self.phase = Phase::Loaded;
                StepOutcome::Progress
            }
            Phase::Emit if self.index == self.ranges.len() => StepOutcome::Complete,
            Phase::Emit | Phase::Staged => {
                if !io.output_ready(port) {
                    return StepOutcome::Await;
                }
                let payload = &self.input[self.ranges[self.index].clone()];
                let length = if self.element_schema.is_empty() {
                    payload.len()
                } else {
                    self.output.clear();
                    self.output.extend_from_slice(&self.element_schema);
                    self.output.extend_from_slice(payload);
                    self.output.len()
                };
                let length = length as u32;
                if io.send_prepared(port, length).is_err() {
                    return invalid();
                }
                self.phase = Phase::Staged;
                StepOutcome::Progress
            }
            Phase::Complete => StepOutcome::Complete,
        }
    }

    fn step_committed(&mut self) {
        match self.phase {
            Phase::Loaded => self.phase = Phase::Emit,
            Phase::Staged => {
                self.index += 1;
                self.phase = Phase::Emit;
            }
            _ => (),
        }
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0) && self.phase == Phase::Staged).then(|| {
            if self.element_schema.is_empty() {
                &self.input[self.ranges[self.index].clone()]
            } else {
                self.output.as_slice()
            }
        })
    }

    fn cancel(&mut self) {
        self.ranges.clear();
        self.output.clear();
        self.index = 0;
        self.phase = Phase::Complete;
    }
}

const fn invalid() -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidLifecycle,
        detail: 956,
    })
}

#[cfg(test)]
#[path = "flow_traverse_back_tests.rs"]
mod tests;
