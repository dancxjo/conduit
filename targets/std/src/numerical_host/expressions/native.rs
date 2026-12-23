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

fn closure(program: &Program, witnesses: &[&Witness]) -> Result<String, String> {
    let mut source = String::new();
    let mut seen = std::collections::BTreeMap::new();
    for expected in [&program.input_type, &program.output_type] {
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
    pub output: Admission<'a>,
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
        Ok(Self {
            input: prepare(&p.input_type)?,
            output: prepare(&p.output_type)?,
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
