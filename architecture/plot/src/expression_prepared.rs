//! Pre-Play preparation and allocation-free evaluation for primitive expressions.

use crate::{
    BinaryOperator, PortableExpressionEvaluationRefusal as Refusal, PortableExpressionNode,
    PortableExpressionOperation, PortableExpressionProgram, UnaryOperator,
};
use alloc::{borrow::Cow, boxed::Box, vec::Vec};
use conduit_core::{PrimitiveInfoKind, StructuredInfoTypeShape};

mod byte_observation;
mod equality;
mod evaluate;
mod fixed_projection;
mod native_u64;
mod quantity_profile;
mod resource_reference;
mod scalar_tape;
use evaluate::{evaluate_node, Local};
pub use native_u64::PreparedNativeU64Expression;
pub use scalar_tape::{
    generate_static_scalar_expression, ScalarTapeInstruction, ScalarTapeOperation,
    StaticScalarExpression,
};
mod inspection;
mod shared_input;
use shared_input::SharedBytes;
mod matching;
mod member_selection;
mod nominal;
mod sequence_selection;
use member_selection::PreparedMemberSelection;
mod predicate_bounds;
mod prepare;
mod primitive;
pub use predicate_bounds::ExpressionValueContractBounds;
use prepare::prepare_node;
mod angle_reference;
mod inverse_trigonometry;
mod owned_program;
mod owned_storage;
mod square_root;
mod storage_bound;
pub use owned_program::QualifiedExpressionProgramStorage;
pub use owned_storage::{QualifiedExpressionStorage, QualifiedExpressionStorageRefusal};
mod structured;
mod structured_contract;
mod text_material;
mod trigonometry;
use primitive::{
    decode_bool, evaluate_binary, evaluate_unary, kind_name, leaf_info_kind, leaf_kind,
    PrimitiveValue,
};
use structured::PreparedStructuredExpression;

fn prepare_info_kind(
    value_type: &conduit_core::StructuredInfoType,
) -> Result<Cow<'static, str>, Refusal> {
    let name = leaf_info_kind(value_type)?;
    let standard = kind_name(leaf_kind(value_type)?);
    Ok(if name == standard {
        Cow::Borrowed(standard)
    } else {
        // Dynamic profiles and other exact names keep their original identity.
        Cow::Owned(name.into())
    })
}

/// A prepared primitive-only evaluator. Construction owns every allocation;
/// `evaluate` uses fixed stack values and one capacity-stable output buffer.
pub struct PreparedPortableExpressionEvaluator {
    root: PreparedRoot,
    input: PreparedInput,
    input_maximum_bytes: Option<u32>,
    input_value_contract: Option<conduit_core::CheckedValueContract>,
    output_value_contract: Option<conduit_core::CheckedValueContract>,
    output: Vec<u8>,
}

#[derive(Clone, Copy)]
enum IntegerArithmetic {
    HonorProof,
    AlwaysCheck,
}

#[derive(Clone)]
enum PreparedInput {
    Primitive {
        kind: PrimitiveInfoKind,
        info_kind: Cow<'static, str>,
        nominal_type: Option<SharedBytes>,
        quantity_profile: conduit_core::QuantityValueProfile,
        maximum_bytes: Option<u32>,
        arithmetic: IntegerArithmetic,
    },
    Structured(shared_input::SharedSchema, Option<u32>, IntegerArithmetic),
    ResourceReference(Option<u32>, IntegerArithmetic),
}

impl PreparedInput {
    fn for_type(
        value_type: &conduit_core::StructuredInfoType,
        maximum_bytes: Option<u32>,
        quantity_profile: conduit_core::QuantityValueProfile,
        arithmetic: IntegerArithmetic,
    ) -> Result<Self, Refusal> {
        Ok(match value_type.shape() {
            StructuredInfoTypeShape::Leaf(_) if resource_reference::is_reference(value_type) => {
                PreparedInput::ResourceReference(maximum_bytes, arithmetic)
            }
            StructuredInfoTypeShape::Leaf(_) => PreparedInput::Primitive {
                kind: leaf_kind(value_type)?,
                info_kind: prepare_info_kind(value_type)?,
                nominal_type: None,
                quantity_profile,
                arithmetic,
                maximum_bytes,
            },
            StructuredInfoTypeShape::Nominal { representation, .. }
                if matches!(representation.shape(), StructuredInfoTypeShape::Leaf(_)) =>
            {
                PreparedInput::Primitive {
                    kind: leaf_kind(value_type)?,
                    info_kind: prepare_info_kind(value_type)?,
                    quantity_profile,
                    arithmetic,
                    maximum_bytes,
                    nominal_type: Some(
                        value_type
                            .canonical_bytes()
                            .map_err(|_| Refusal::InvalidProgram)?
                            .into(),
                    ),
                }
            }
            _ => PreparedInput::Structured(
                conduit_core::PreparedStructuredValueValidator::new(
                    value_type,
                    conduit_core::MAXIMUM_STRUCTURED_CANONICAL_BYTES,
                )
                .map_err(|_| Refusal::InvalidProgram)?
                .into(),
                maximum_bytes,
                arithmetic,
            ),
        })
    }

    fn arithmetic(&self) -> IntegerArithmetic {
        match self {
            Self::Primitive { arithmetic, .. }
            | Self::Structured(_, _, arithmetic)
            | Self::ResourceReference(_, arithmetic) => *arithmetic,
        }
    }

    fn quantity_profile(&self) -> conduit_core::QuantityValueProfile {
        match self {
            Self::Primitive {
                quantity_profile, ..
            } => *quantity_profile,
            Self::Structured(..) | Self::ResourceReference(..) => {
                conduit_core::QuantityValueProfile::Decimal
            }
        }
    }
    fn maximum_bytes(&self) -> Option<u32> {
        match self {
            Self::Primitive { maximum_bytes, .. }
            | Self::Structured(_, maximum_bytes, _)
            | Self::ResourceReference(maximum_bytes, _) => *maximum_bytes,
        }
    }
}

#[derive(Clone, Copy)]
struct ProgramView<'a> {
    input_maximum_bytes: Option<u32>,
    input_type: &'a conduit_core::StructuredInfoType,
    output_type: &'a conduit_core::StructuredInfoType,
    root: &'a PortableExpressionNode,
}

enum PreparedRoot {
    ScalarTape {
        tape: scalar_tape::ScalarTape,
        nominal_type: Option<Vec<u8>>,
    },
    Primitive {
        node: PreparedNode,
        nominal_type: Option<Vec<u8>>,
    },
    Structured(PreparedStructuredExpression),
    ResourceReference(resource_reference::PreparedReference),
}

struct PreparedNode {
    quantity_profile: conduit_core::QuantityValueProfile,
    kind: PrimitiveInfoKind,
    info_kind: Cow<'static, str>,
    operation: PreparedOperation,
}

enum PreparedOperation {
    SquareRoot {
        argument: Box<PreparedNode>,
        writer: Box<crate::expression_square_root::Writer>,
        output: Vec<u8>,
    },
    InverseTrigonometry {
        function: crate::expression_inverse_trigonometry::Function,
        left: Box<PreparedNode>,
        right: Option<Box<PreparedNode>>,
        output: Vec<u8>,
    },
    AngleReference {
        argument: Box<PreparedNode>,
        output: Vec<u8>,
    },
    Trigonometry {
        function: conduit_core::AngleTrigonometricFunction,
        argument: Box<PreparedNode>,
        output: Vec<u8>,
    },
    QuantityBinary {
        profile: conduit_core::QuantityValueProfile,
        operator: BinaryOperator,
        left: Box<PreparedNode>,
        right: Box<PreparedNode>,
        output: Vec<u8>,
    },
    MathematicalBinary {
        // Only the root of a connected arithmetic tree owns scratch. Each
        // descendant keeps its own encoded output while siblings run.
        writer: Option<Box<crate::mathematical_value::PreparedArithmetic>>,
        binary: evaluate::MathematicalBinary,
    },
    Equality(Box<equality::PreparedEquality>),
    Input,
    Literal(Vec<u8>),
    Unary {
        operator: UnaryOperator,
        operand: Box<PreparedNode>,
    },
    Binary {
        operator: BinaryOperator,
        proven: bool,
        left: Box<PreparedNode>,
        right: Box<PreparedNode>,
    },
    Match(Box<matching::PreparedMatch>),
    Binding {
        initializer: Box<PreparedNode>,
        body: Box<PreparedNode>,
    },
    Local(u16),
    Conditional {
        condition: Box<PreparedNode>,
        when_true: Box<PreparedNode>,
        when_false: Box<PreparedNode>,
    },
    // Reserve selector objects only for nodes that use them, during preparation.
    // Keeping selector buffers inline inflated arithmetic nodes as well.
    Projection(Box<PreparedMemberSelection>),
    SequenceSelection(Box<sequence_selection::PreparedSequenceSelection>),
    Widen(Box<PreparedNode>),
    FiniteFloat {
        call: crate::expression_float::FiniteFloatCall,
        operand: Box<PreparedNode>,
    },
    TextMaterial(Box<PreparedNode>),
    Inspection(inspection::PreparedInspection),
    Bytes(byte_observation::PreparedByteObservation),
}

use storage_bound::maximum_input_type_bytes;
pub use storage_bound::maximum_prepared_canonical_value_bytes;

impl PortableExpressionProgram {
    /// Conservative canonical transport ceiling, computed before Play from the exact input Type.
    pub fn maximum_prepared_input_bytes(&self) -> Result<u32, Refusal> {
        self.validate_input_bound()
            .map_err(|_| Refusal::InvalidProgram)?;
        let structural = maximum_input_type_bytes(&self.input_type)?;
        Ok(self
            .input_maximum_bytes
            .map_or(structural, |maximum| maximum.min(structural)))
    }

    /// Conservative transport ceiling from the operation and finite checked Types.
    /// Literals and constructors retain their own bounds without an input envelope.
    pub fn maximum_prepared_output_bytes(&self) -> Result<u32, Refusal> {
        if self.input_type == self.output_type
            && matches!(self.root.operation, PortableExpressionOperation::Input)
        {
            return self.maximum_prepared_input_bytes();
        }
        self.validate_input_bound()
            .map_err(|_| Refusal::InvalidProgram)?;
        u32::try_from(storage_bound::expression(
            &self.root,
            &self.input_type,
            self.input_maximum_bytes,
        )?)
        .map_err(|_| Refusal::InvalidProgram)
    }
}

impl PreparedPortableExpressionEvaluator {
    pub fn new(program: &PortableExpressionProgram) -> Result<Self, Refusal> {
        Self::new_profile(
            program,
            conduit_core::QuantityValueProfile::Decimal,
            IntegerArithmetic::HonorProof,
        )
    }

    /// Check integer operations even when a portable hint claims a range proof.
    /// This preserves the canonical program and does not verify Native laws.
    pub fn new_checked_arithmetic(program: &PortableExpressionProgram) -> Result<Self, Refusal> {
        Self::new_profile(
            program,
            conduit_core::QuantityValueProfile::Decimal,
            IntegerArithmetic::AlwaysCheck,
        )
    }

    /// Explicit finite exact-coordinate evaluator profile. Currently restricted
    /// to primitive input/output Types; composite and nominal profiles refuse
    /// before allocating execution state. This constructor is not a Host offer.
    pub fn new_with_exact_quantities(program: &PortableExpressionProgram) -> Result<Self, Refusal> {
        if !matches!(program.input_type.shape(), StructuredInfoTypeShape::Leaf(_))
            || !matches!(
                program.output_type.shape(),
                StructuredInfoTypeShape::Leaf(_)
            )
        {
            return Err(Refusal::UnsupportedType(
                "exact Quantity profile requires primitive ports".into(),
            ));
        }
        quantity_profile::admit_primitive_nodes(&program.root)?;
        Self::new_profile(
            program,
            conduit_core::QuantityValueProfile::Exact,
            IntegerArithmetic::HonorProof,
        )
    }

    fn new_profile(
        program: &PortableExpressionProgram,
        quantity_profile: conduit_core::QuantityValueProfile,
        arithmetic: IntegerArithmetic,
    ) -> Result<Self, Refusal> {
        let input = PreparedInput::for_type(
            &program.input_type,
            program.input_maximum_bytes,
            quantity_profile,
            arithmetic,
        )?;
        program
            .validate_input_bound()
            .map_err(|_| Refusal::InvalidProgram)?;
        let mut prepared = Self::prepare_with_output_capacity(
            ProgramView {
                input_maximum_bytes: program.input_maximum_bytes,
                input_type: &program.input_type,
                output_type: &program.output_type,
                root: &program.root,
            },
            input,
            quantity_profile::output_capacity(
                &program.root,
                &program.input_type,
                program.input_maximum_bytes,
                quantity_profile,
            )?,
        )?;
        prepared.input_maximum_bytes = program.input_maximum_bytes;
        Ok(prepared)
    }

    fn prepare(program: ProgramView<'_>, input: PreparedInput) -> Result<Self, Refusal> {
        Self::prepare_scoped(program, input, &[])
    }

    fn prepare_scoped(
        program: ProgramView<'_>,
        input: PreparedInput,
        locals: &[conduit_core::StructuredInfoType],
    ) -> Result<Self, Refusal> {
        let capacity = quantity_profile::output_capacity(
            program.root,
            program.input_type,
            program.input_maximum_bytes,
            input.quantity_profile(),
        )?;
        Self::prepare_with_scoped_capacity(program, input, capacity, locals)
    }

    fn prepare_with_output_capacity(
        program: ProgramView<'_>,
        input: PreparedInput,
        capacity: usize,
    ) -> Result<Self, Refusal> {
        Self::prepare_with_scoped_capacity(program, input, capacity, &[])
    }

    fn prepare_with_scoped_capacity(
        program: ProgramView<'_>,
        input: PreparedInput,
        capacity: usize,
        locals: &[conduit_core::StructuredInfoType],
    ) -> Result<Self, Refusal> {
        if matches!(
            program.root.operation,
            PortableExpressionOperation::QualifiedQuantity { .. }
        ) {
            return Err(Refusal::UnsupportedType(
                "qualified physical computation requires a certified host profile".into(),
            ));
        }
        let (input_contract, output_contract, body) =
            crate::expression_program::value_contract::boundary(program.root);
        let input_value_contract = input_contract.cloned();
        let output_value_contract = output_contract.cloned();
        let program = ProgramView {
            root: body,
            ..program
        };
        let root = match program.output_type.shape() {
            StructuredInfoTypeShape::Leaf(_)
                if resource_reference::is_reference(program.output_type) =>
            {
                PreparedRoot::ResourceReference(resource_reference::PreparedReference::new(
                    program, &input,
                )?)
            }
            StructuredInfoTypeShape::Leaf(_) | StructuredInfoTypeShape::Nominal { .. }
                if leaf_kind(program.output_type).is_ok() =>
            {
                let root =
                    prepare::prepare_scoped(program.root, program.input_type, &input, locals)?;
                if root.kind != leaf_kind(program.output_type)? {
                    return Err(Refusal::InvalidProgram);
                }
                PreparedRoot::Primitive {
                    node: root,
                    nominal_type: matches!(
                        program.output_type.shape(),
                        StructuredInfoTypeShape::Nominal { .. }
                    )
                    .then(|| {
                        program
                            .output_type
                            .canonical_bytes()
                            .map_err(|_| Refusal::InvalidProgram)
                    })
                    .transpose()?,
                }
            }
            _ => PreparedRoot::Structured(PreparedStructuredExpression::new(
                program, &input, locals,
            )?),
        };
        Ok(Self {
            root,
            input,
            input_maximum_bytes: program.input_maximum_bytes,
            input_value_contract,
            output_value_contract,
            output: Vec::with_capacity(capacity),
        })
    }

    // Immutable after preparation. Structured children compare against this
    // admitted prefix without retaining another identical schema byte buffer.
    fn output_type_prefix(&self) -> Option<&[u8]> {
        match &self.root {
            PreparedRoot::ResourceReference(_) => None,
            PreparedRoot::Primitive { nominal_type, .. }
            | PreparedRoot::ScalarTape { nominal_type, .. } => nominal_type.as_deref(),
            PreparedRoot::Structured(root) => Some(root.type_prefix()),
        }
    }

    /// Most recent prepared result, borrowed by a kernel Back until its Step
    /// commits. Evaluation/refusal ownership remains with the caller.
    pub fn output_bytes(&self) -> &[u8] {
        &self.output
    }

    pub fn output_capacity(&self) -> usize {
        self.output.capacity()
    }
}
