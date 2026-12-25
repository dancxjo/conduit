//! Selected, independently replayable declaration closure for checked expressions.
use conduit_core::{
    kind_id, CapabilityOffer, StructuredConfigurationValue as Property, StructuredInfoType as Type,
    StructuredInfoValue as Value, StructuredInfoValueShape as Shape,
    MAXIMUM_STRUCTURED_CANONICAL_BYTES,
};
use conduit_plot::rust_binding::{
    PreparedNativeAdmission as Admission, PreparedNativeBounds, PreparedNativeProgress,
};
use conduit_plot::{
    check_syntax_document, parse_syntax_document, CheckedSyntaxDocument as Document,
    NativeLawMaterial, NativeLawWitness as Witness, PortableExpressionProgram as Program,
    StartupCatalog,
};

pub(crate) const PROFILE: &str = "std/pure-expression-native-checked-integer@1";
pub(crate) const ARTIFACT: &str = "conduit-plot/native-checked-integer-evaluator@1";
const PROPERTY: &str = "std/expression-native-declarations@1";
const LIMIT: usize = 65536;

fn append(
    material: &NativeLawMaterial,
    source: &mut String,
    seen: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    if !material.families.is_empty() {
        return Err("native expression family context unsupported".into());
    }
    for (name, import) in &material.imports {
        if name != &import.declaration {
            return Err("native expression alias unsupported".into());
        }
        append(import, source, seen)?;
    }
    let syntax = parse_syntax_document(&material.source);
    if !syntax.uses.is_empty() {
        return Err("native expression imports require direct names".into());
    }
    for ty in syntax.types {
        let piece = &material.source[ty.span.start..ty.span.end];
        if let Some(previous) = seen.get(&ty.name.text) {
            if previous != piece {
                return Err("conflicting native expression declarations".into());
            }
            continue;
        }
        if source.len() + piece.len() + 1 > LIMIT || seen.len() >= 256 {
            return Err("native expression declaration capacity".into());
        }
        seen.insert(ty.name.text, piece.into());
        source.push_str(piece);
        source.push('\n');
    }
    Ok(())
}

/// The numerical catalogue owns these exact checked result projections. The
/// authored source and represented endpoints are different facts. Each input
/// still needs the complete Native guard; each output is independently checked
/// as the existing primitive MathematicalValue carrier.
pub(super) fn numerical_result_projection(program: &Program) -> bool {
    use conduit_plot::{PortableExpressionOperation as Op, PortableExpressionProjection as Member};
    let Op::Projection {
        value,
        member: Member::Field(member),
    } = &program.root.operation
    else {
        return false;
    };
    if !matches!(member.as_str(), "source" | "lower" | "upper")
        || !matches!(value.operation, Op::Input)
        || value.value_type != program.input_type
        || program.root.value_type != program.output_type
        || !matches!(program.output_type.shape(), conduit_core::StructuredInfoTypeShape::Leaf(kind)
            if kind.as_str() == conduit_core::MATHEMATICAL_VALUE_ID)
    {
        return false;
    }
    program.input_type == conduit_semantic_catalog::numerical_result_type()
}

pub(super) fn numerical_result_offer(
    program: &Program,
    baseline: CapabilityOffer,
) -> Result<CapabilityOffer, String> {
    let doc = check_syntax_document(
        &parse_syntax_document(conduit_semantic_catalog::NUMERICAL_TYPES_SOURCE),
        &StartupCatalog::new(),
    )
    .map_err(|e| format!("numerical catalogue declarations: {e:?}"))?;
    let root = doc
        .native_law_witness("NumericalResult")
        .ok_or("numerical result witness unavailable")?;
    offer(program, baseline, &[root])
}

/// Text explanations use the existing Core UTF-8 codec, not a Native
/// declaration. Keep the MathematicalValue exemption restricted to the exact
/// catalogue numerical result projections; other outputs still require a root.
fn primitive_output(program: &Program) -> Option<&str> {
    if numerical_result_projection(program) {
        return Some(conduit_core::MATHEMATICAL_VALUE_ID);
    }
    if program.root.value_type != program.output_type {
        return None;
    }
    match program.output_type.shape() {
        conduit_core::StructuredInfoTypeShape::Leaf(kind)
            if kind.as_str() == conduit_core::TEXT_INFO_ID =>
        {
            Some(kind.as_str())
        }
        _ => None,
    }
}

/// Select only independently compiler-verified roots matching the exact
/// boundary representation, never a caller's declaration name or field shape.
pub(super) fn source_offer(
    program: &Program,
    baseline: CapabilityOffer,
    checked: &Document,
    startup: &StartupCatalog,
) -> Result<CapabilityOffer, String> {
    let mut roots = Vec::with_capacity(2);
    for expected in [&program.input_type, &program.output_type] {
        if expected == &program.output_type && primitive_output(program).is_some() {
            continue;
        }
        let checked_root = checked.native_law_witness_for_type(expected)?;
        let startup_root = startup.native_law_witness_for_type(expected)?;
        if let (Some(local), Some(installed)) = (checked_root, startup_root) {
            if local != installed {
                return Err("ambiguous native expression root witness".into());
            }
        }
        let witness = checked_root
            .or(startup_root)
            .ok_or("native expression root witness unavailable")?;
        roots.push(witness);
    }
    offer(program, baseline, &roots)
}

fn closure(program: &Program, witnesses: &[&Witness]) -> Result<String, String> {
    let mut source = String::new();
    let mut seen = std::collections::BTreeMap::new();
    for expected in [&program.input_type, &program.output_type] {
        if expected == &program.output_type && primitive_output(program).is_some() {
            continue;
        }
        let root = witnesses
            .iter()
            .find(|w| &w.checked_type().value_type == expected)
            .ok_or("native expression root witness unavailable")?;
        let material = root
            .material()
            .map_err(|e| format!("native expression export: {e:?}"))?;
        append(&material, &mut source, &mut seen)?;
    }
    Ok(source)
}
fn property(source: &str) -> Result<Property, String> {
    let ty = Type::leaf(kind_id(PROPERTY)).map_err(|e| format!("{e:?}"))?;
    let value = Value::leaf(ty, source.as_bytes().to_vec()).map_err(|e| format!("{e:?}"))?;
    Property::new(
        value
            .value_type()
            .profile()
            .map_err(|e| format!("{e:?}"))?
            .value_kind()
            .clone(),
        value.canonical_bytes().map_err(|e| format!("{e:?}"))?,
    )
    .ok_or("invalid native declaration property".into())
}
fn check(program: &Program, source: &str) -> Result<Document, String> {
    if source.len() > LIMIT {
        return Err("native expression Source capacity".into());
    }
    let syntax = parse_syntax_document(source);
    if syntax.types.len() > 256
        || !syntax.diagnostics.is_empty()
        || !syntax.uses.is_empty()
        || !syntax.plots.is_empty()
    {
        return Err("invalid native expression declarations".into());
    }
    let mut cursor = 0;
    for ty in &syntax.types {
        if ty.span.start != cursor || source.as_bytes().get(ty.span.end) != Some(&b'\n') {
            return Err("foreign native expression Source".into());
        }
        cursor = ty.span.end + 1;
    }
    if cursor != source.len() {
        return Err("trailing native expression Source".into());
    }
    let doc = check_syntax_document(&syntax, &StartupCatalog::new())
        .map_err(|e| format!("native expression declarations: {e:?}"))?;
    let witnesses: Vec<_> = doc
        .native_types
        .iter()
        .filter_map(|ty| doc.native_law_witness(&ty.name))
        .collect();
    if closure(program, &witnesses)? != source {
        return Err("noncanonical native expression closure".into());
    }
    Ok(doc)
}
pub(crate) fn decode(program: &Program, props: &[Property]) -> Result<Document, String> {
    let profile = property("x")?;
    let prop = props
        .iter()
        .find(|p| p.profile() == profile.profile())
        .ok_or("missing native expression declarations")?;
    let value =
        Value::from_canonical_bytes(prop.canonical_value()).map_err(|e| format!("{e:?}"))?;
    let Shape::Leaf(bytes) = value.shape() else {
        return Err("invalid native expression property".into());
    };
    check(
        program,
        std::str::from_utf8(bytes).map_err(|_| "invalid native expression Source")?,
    )
}
pub(crate) fn offer(
    program: &Program,
    baseline: CapabilityOffer,
    witnesses: &[&Witness],
) -> Result<CapabilityOffer, String> {
    if baseline.kind_contract_revision.as_str() == conduit_plot::PURE_FILTER_REVISION {
        return Err("native expression filter unsupported".into());
    }
    let source = closure(program, witnesses)?;
    let doc = check(program, &source)?;
    selected(program, baseline, &doc)
}

/// Reconstruct the selected offer from compiler-owned declarations. Placement
/// validation compares every property, including the exact declaration bytes.
pub(crate) fn selected(
    program: &Program,
    mut baseline: CapabilityOffer,
    doc: &Document,
) -> Result<CapabilityOffer, String> {
    if baseline.kind_contract_revision.as_str() == conduit_plot::PURE_FILTER_REVISION {
        return Err("native expression filter unsupported".into());
    }
    let witnesses: Vec<_> = doc
        .native_types
        .iter()
        .filter_map(|ty| doc.native_law_witness(&ty.name))
        .collect();
    let source = closure(program, &witnesses)?;
    super::reference_validation::with_roots(program, doc)?;
    Guards::new(doc, program)?;
    conduit_plot::PreparedPortableExpressionEvaluator::new_checked_arithmetic(program)
        .map_err(|e| format!("native checked evaluator: {e:?}"))?;
    baseline.implementation.execution_profile_id = PROFILE.into();
    baseline.implementation.artifact_id = ARTIFACT.into();
    baseline.capability_id = format!("{}{}", super::OWNED, baseline.kind_id.as_str()).into();
    baseline.realization_properties.push(property(&source)?);
    baseline
        .realization_properties
        .sort_by(|a, b| a.profile().cmp(b.profile()));
    Ok(baseline)
}
pub(crate) struct Guards<'a> {
    pub input: Admission<'a>,
    pub output: Option<Admission<'a>>,
    pub primitive_output: Option<conduit_core::KindId>,
}
impl<'a> Guards<'a> {
    pub fn new(doc: &'a Document, p: &Program) -> Result<Self, String> {
        let prepare = |ty: &Type| {
            let root = doc
                .native_types
                .iter()
                .find(|t| &t.value_type == ty)
                .ok_or("native expression root missing")?;
            Admission::new(
                doc,
                &root.identity,
                PreparedNativeBounds {
                    canonical_bytes: MAXIMUM_STRUCTURED_CANONICAL_BYTES,
                    scopes: 256,
                    invariants: 256,
                    contracts: 256,
                },
            )
            .map_err(|e| format!("native expression admission: {e:?}"))
        };
        let primitive_output = primitive_output(p).map(kind_id);
        Ok(Self {
            input: prepare(&p.input_type)?,
            output: if primitive_output.is_some() {
                None
            } else {
                Some(prepare(&p.output_type)?)
            },
            primitive_output,
        })
    }
}
pub(crate) fn admit(a: &mut Admission<'_>, bytes: &[u8]) -> Result<(), ()> {
    a.begin(bytes).map_err(|_| ())?;
    for _ in 0..8192 {
        match a.step() {
            Ok(PreparedNativeProgress::Admitted) => return a.retire_admitted().map_err(|_| ()),
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    a.cancel();
    Err(())
}

#[cfg(test)]
mod numerical_source_tests {
    use super::*;
    use conduit_plot::{
        PortableExpressionNode as Node, PortableExpressionOperation as Op,
        PortableExpressionProjection as Member,
    };

    #[test]
    fn source_text_explanation_keeps_native_input_guard_even_when_unused() {
        let startup = StartupCatalog::new();
        let doc = check_syntax_document(
            &parse_syntax_document("type Positive = {\n number: U64\n where .number > 0\n}\n"),
            &startup,
        )
        .unwrap();
        let root = doc.native_law_witness("Positive").unwrap();
        let input = root.checked_type().value_type.clone();
        let text = Type::leaf(kind_id(conduit_core::TEXT_INFO_ID)).unwrap();
        let program = Program {
            input_type: input.clone(),
            input_maximum_bytes: None,
            output_type: text.clone(),
            root: Node {
                value_type: text,
                operation: Op::Literal("\"ok\"".into()),
            },
        };
        let baseline = conduit_std_offers::pure_expression_std_offer(
            &program,
            conduit_core::PortTemporal::Value,
        )
        .unwrap();
        let foreign = check_syntax_document(
            &parse_syntax_document("type Positive = {\n number: U64\n}\n"),
            &startup,
        )
        .unwrap();
        assert!(source_offer(&program, baseline.clone(), &foreign, &startup).is_err());
        assert!(super::super::automatic_offer(&program, baseline.clone()).is_err());
        let selected_offer = source_offer(&program, baseline.clone(), &doc, &startup).unwrap();
        let selected_doc = decode(&program, &selected_offer.realization_properties).unwrap();
        assert_eq!(
            selected(&program, baseline, &selected_doc).unwrap(),
            selected_offer
        );
        assert!(decode(&program, &[]).is_err());
        let mut guards = Guards::new(&selected_doc, &program).unwrap();
        assert!(guards.output.is_none());
        assert_eq!(
            guards.primitive_output.as_ref().unwrap().as_str(),
            conduit_core::TEXT_INFO_ID
        );
        let conduit_core::StructuredInfoTypeShape::Record { fields, .. } = input.shape() else {
            panic!("record")
        };
        let bytes = |number: u64| {
            let field = conduit_core::StructuredFieldValue::new(
                "number",
                Value::leaf(
                    fields[0].value_type().clone(),
                    number.to_le_bytes().to_vec(),
                )
                .unwrap(),
            )
            .unwrap();
            Value::record(input.clone(), vec![field])
                .unwrap()
                .canonical_bytes()
                .unwrap()
        };
        admit(&mut guards.input, &bytes(1)).unwrap();
        assert!(admit(&mut guards.input, &bytes(0)).is_err());

        let mut fabricated = program.clone();
        fabricated.root = Node {
            value_type: program.output_type.clone(),
            operation: Op::Binding {
                initializer: Box::new(Node {
                    value_type: input.clone(),
                    operation: Op::Constant(Value::from_canonical_bytes(&bytes(0)).unwrap()),
                }),
                body: Box::new(program.root.clone()),
            },
        };
        assert_eq!(
            super::super::reference_validation::with_roots(&fabricated, &selected_doc).unwrap_err(),
            "std/source-expression/unguarded-native-intermediate@1"
        );
    }

    #[test]
    fn catalogue_endpoints_admit_the_actual_interval_and_reject_foreign_record() {
        use conduit_core::{
            ExactNumericWork, ExactRational as Q, MathematicalValue, NumericalAlgorithm,
            PreparedNumericalRealization,
        };
        let input = conduit_semantic_catalog::numerical_result_type();
        let output = Type::leaf(kind_id(conduit_core::MATHEMATICAL_VALUE_ID)).unwrap();
        let value =
            MathematicalValue::parse_literal("0.3", &mut ExactNumericWork::new(100_000_000))
                .unwrap();
        let prepared = PreparedNumericalRealization::prepare(
            &value,
            NumericalAlgorithm::OutwardI64,
            Q::ONE,
            &mut ExactNumericWork::new(100_000_000),
        )
        .unwrap();
        let encoded = conduit_semantic_catalog::numerical_result_value(&prepared)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        for (name, expected) in [("lower", Q::ZERO), ("upper", Q::ONE)] {
            let mut program = Program {
                input_type: input.clone(),
                input_maximum_bytes: None,
                output_type: output.clone(),
                root: Node {
                    value_type: output.clone(),
                    operation: Op::Projection {
                        value: Box::new(Node {
                            value_type: input.clone(),
                            operation: Op::Input,
                        }),
                        member: Member::Field(name.into()),
                    },
                },
            };
            let baseline = conduit_std_offers::pure_expression_std_offer(
                &program,
                conduit_core::PortTemporal::Value,
            )
            .unwrap();
            let offer = super::super::automatic_offer(&program, baseline.clone()).unwrap();
            let doc = decode(&program, &offer.realization_properties).unwrap();
            assert_eq!(selected(&program, baseline, &doc).unwrap(), offer);
            assert!(decode(&program, &[]).is_err());
            let mut guards = Guards::new(&doc, &program).unwrap();
            assert!(guards.output.is_none());
            assert_eq!(
                guards.primitive_output.as_ref().unwrap().as_str(),
                conduit_core::MATHEMATICAL_VALUE_ID
            );
            admit(&mut guards.input, &encoded).unwrap();
            let mut evaluator =
                conduit_plot::PreparedPortableExpressionEvaluator::new_checked_arithmetic(&program)
                    .unwrap();
            let result = evaluator.evaluate(&encoded).unwrap();
            conduit_core::validate_primitive_info(conduit_core::MATHEMATICAL_VALUE_ID, result)
                .unwrap();
            assert_eq!(
                MathematicalValue::decode(result, &mut ExactNumericWork::new(100_000_000))
                    .unwrap()
                    .as_rational(),
                Some(expected)
            );
            assert!(admit(&mut guards.input, &encoded[..encoded.len() - 1]).is_err());

            // Identical fields do not supply the compiler-owned numerical root.
            let conduit_core::StructuredInfoTypeShape::Record { fields, .. } = input.shape() else {
                panic!("record")
            };
            let foreign =
                Type::record(kind_id("foreign/numerical-result"), fields.to_vec()).unwrap();
            program.input_type = foreign.clone();
            let Op::Projection { value, .. } = &mut program.root.operation else {
                panic!("projection")
            };
            value.value_type = foreign;
            assert!(!numerical_result_projection(&program));
            let baseline = conduit_std_offers::pure_expression_std_offer(
                &program,
                conduit_core::PortTemporal::Value,
            )
            .unwrap();
            assert!(super::super::automatic_offer(&program, baseline).is_err());
            assert!(decode(&program, &offer.realization_properties).is_err());
        }
    }

    #[test]
    fn catalogue_projection_replays_witness_and_refuses_missing_or_unsupported_root() {
        let input = conduit_semantic_catalog::numerical_result_type();
        let output = Type::leaf(kind_id(conduit_core::MATHEMATICAL_VALUE_ID)).unwrap();
        let program = Program {
            input_type: input.clone(),
            input_maximum_bytes: None,
            output_type: output.clone(),
            root: Node {
                value_type: output,
                operation: Op::Projection {
                    value: Box::new(Node {
                        value_type: input,
                        operation: Op::Input,
                    }),
                    member: Member::Field("source".into()),
                },
            },
        };
        let baseline = conduit_std_offers::pure_expression_std_offer(
            &program,
            conduit_core::PortTemporal::Value,
        )
        .unwrap();
        let selected = super::super::automatic_offer(&program, baseline.clone()).unwrap();
        assert_eq!(
            selected.implementation.execution_profile_id.as_str(),
            PROFILE
        );
        let doc = decode(&program, &selected.realization_properties).unwrap();
        assert_eq!(super::selected(&program, baseline, &doc).unwrap(), selected);
        assert!(decode(&program, &[]).is_err());
        let mut guards = Guards::new(&doc, &program).unwrap();
        assert!(guards.output.is_none());
        let value = conduit_core::MathematicalValue::rational(conduit_core::ExactRational::ONE);
        let prepared = conduit_core::PreparedNumericalRealization::prepare(
            &value,
            conduit_core::NumericalAlgorithm::ExactRational,
            conduit_core::ExactRational::ONE,
            &mut conduit_core::ExactNumericWork::new(100_000_000),
        )
        .unwrap();
        let encoded = conduit_semantic_catalog::numerical_result_value(&prepared)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        admit(&mut guards.input, &encoded).unwrap();
        assert!(admit(&mut guards.input, &encoded[..encoded.len() - 1]).is_err());
        // Prepared Native admission keeps failed custody terminal, not silently reusable.
        assert!(admit(&mut guards.input, &encoded).is_err());
        let mut evaluator =
            conduit_plot::PreparedPortableExpressionEvaluator::new_checked_arithmetic(&program)
                .unwrap();
        let result = evaluator.evaluate(&encoded).unwrap();
        conduit_core::validate_primitive_info(conduit_core::MATHEMATICAL_VALUE_ID, result).unwrap();
        assert_eq!(
            conduit_core::MathematicalValue::decode(
                result,
                &mut conduit_core::ExactNumericWork::new(100_000_000)
            )
            .unwrap(),
            value
        );
        let mut other = program;
        let Op::Projection { member, .. } = &mut other.root.operation else {
            panic!("projection")
        };
        *member = Member::Field("maximum-error".into());
        assert!(!numerical_result_projection(&other));
        assert!(decode(&other, &selected.realization_properties).is_err());
        // Even the new Source-aware fallback cannot substitute a foreign
        // document or an empty catalogue for an exact boundary root.
        let empty = check_syntax_document(
            &parse_syntax_document("plot empty {\n}\n"),
            &StartupCatalog::new(),
        )
        .unwrap();
        let baseline = conduit_std_offers::pure_expression_std_offer(
            &other,
            conduit_core::PortTemporal::Value,
        )
        .unwrap();
        assert!(source_offer(&other, baseline, &empty, &StartupCatalog::new()).is_err());
    }
}
