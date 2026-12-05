//! Canonical inputs come from the actual authored Types, not a parallel policy.
use conduit_core as c;
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram as Program, ProfileCatalog, StartupCatalog,
};

pub fn program() -> Program {
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias("ResourceRef", c::kind_id(c::RESOURCE_REFERENCE_INFO_ID))
        .unwrap();
    let syntax = parse_syntax_document(include_str!("../../../profiles/catalogue-match.conduit"));
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked = check_syntax_document(&syntax, &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(
        &checked,
        "recorder-catalogue-match",
        &ProfileCatalog::new(),
    )
    .unwrap()
    .expanded;
    let [gear] = plot.gears.as_slice() else {
        panic!("one ordinary pure operation")
    };
    assert_eq!(
        gear.kind_contract_revision.as_str(),
        conduit_plot::PURE_EXPRESSION_REVISION
    );
    let c::ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!("ordinary program")
    };
    Program::from_canonical_hex(encoded).unwrap()
}
pub fn reference(seed: u8) -> c::BoundedResourceRef {
    c::BoundedResourceRef {
        identity: c::ResourceSemanticIdentity::from_digest([seed; 32]),
        content_profile: "text/json-utf8@1".into(),
        access_class: "resource/snapshot@1".into(),
        extent: c::ResourceExtent {
            bytes: 1024,
            items: Some(1),
        },
        lifetime: c::ResourceLifetime {
            version: c::ResourceVersionIdentity::from_digest([seed; 32]),
            expires_at: None,
        },
    }
}
pub struct Pending {
    pub producer: [String; 4],
    pub first: u64,
    pub last: u64,
    pub samples: u64,
    pub chunk: c::BoundedResourceRef,
    pub catalogue: c::BoundedResourceRef,
}
impl Pending {
    pub fn new() -> Self {
        Self {
            producer: [
                "host/producer",
                "boot/producer",
                "plan/producer",
                "play/producer",
            ]
            .map(String::from),
            first: 7,
            last: 9,
            samples: 3,
            chunk: reference(1),
            catalogue: reference(2),
        }
    }
}
pub fn field<'a>(ty: &'a c::StructuredInfoType, name: &str) -> &'a c::StructuredInfoType {
    let c::StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        panic!("authored record")
    };
    fields
        .iter()
        .find(|f| f.name() == name)
        .unwrap()
        .value_type()
}
fn context(ty: &c::StructuredInfoType, text: &str) -> c::StructuredInfoValue {
    let c::StructuredInfoTypeShape::Nominal { representation, .. } = ty.shape() else {
        panic!("bounded reported text")
    };
    c::StructuredInfoValue::nominal(
        ty.clone(),
        c::StructuredInfoValue::leaf(representation.clone(), text.as_bytes().to_vec()).unwrap(),
    )
    .unwrap()
}
pub fn pending_value(ty: &c::StructuredInfoType, p: &Pending) -> c::StructuredInfoValue {
    let c::StructuredInfoTypeShape::Record { fields, .. } = ty.shape() else {
        panic!("pending record")
    };
    c::StructuredInfoValue::record(
        ty.clone(),
        fields
            .iter()
            .map(|f| {
                let ty = f.value_type();
                let value = match f.name() {
                    "host" => context(ty, &p.producer[0]),
                    "boot" => context(ty, &p.producer[1]),
                    "plan" => context(ty, &p.producer[2]),
                    "play" => context(ty, &p.producer[3]),
                    "first" => {
                        c::StructuredInfoValue::leaf(ty.clone(), p.first.to_le_bytes().to_vec())
                            .unwrap()
                    }
                    "last" => {
                        c::StructuredInfoValue::leaf(ty.clone(), p.last.to_le_bytes().to_vec())
                            .unwrap()
                    }
                    "samples" => {
                        c::StructuredInfoValue::leaf(ty.clone(), p.samples.to_le_bytes().to_vec())
                            .unwrap()
                    }
                    "chunk" => {
                        c::StructuredInfoValue::leaf(ty.clone(), p.chunk.encode().unwrap()).unwrap()
                    }
                    "catalogue" => {
                        c::StructuredInfoValue::leaf(ty.clone(), p.catalogue.encode().unwrap())
                            .unwrap()
                    }
                    _ => panic!("unexpected authored pending field"),
                };
                c::StructuredFieldValue::new(f.name(), value).unwrap()
            })
            .collect(),
    )
    .unwrap()
}
fn optional(
    ty: &c::StructuredInfoType,
    value: Option<c::StructuredInfoValue>,
) -> c::StructuredInfoValue {
    let c::StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        panic!("optional")
    };
    let tag = if value.is_some() { "some" } else { "none" };
    let case = cases.iter().find(|c| c.tag() == tag).unwrap();
    let value = value.unwrap_or_else(|| {
        c::StructuredInfoValue::leaf(case.payload_type().clone(), Vec::new()).unwrap()
    });
    c::StructuredInfoValue::variant(ty.clone(), tag, value).unwrap()
}
pub fn input(program: &Program, p: &Pending, current: Option<&c::BoundedResourceRef>) -> Vec<u8> {
    let current_type = field(&program.input_type, "current");
    let c::StructuredInfoTypeShape::Variant { cases, .. } = current_type.shape() else {
        panic!("optional reference")
    };
    let payload = cases
        .iter()
        .find(|c| c.tag() == "some")
        .unwrap()
        .payload_type();
    let current = optional(
        current_type,
        current
            .map(|r| c::StructuredInfoValue::leaf(payload.clone(), r.encode().unwrap()).unwrap()),
    );
    c::StructuredInfoValue::record(
        program.input_type.clone(),
        vec![
            c::StructuredFieldValue::new(
                "pending",
                pending_value(field(&program.input_type, "pending"), p),
            )
            .unwrap(),
            c::StructuredFieldValue::new("current", current).unwrap(),
        ],
    )
    .unwrap()
    .canonical_bytes()
    .unwrap()
}
pub fn expected(program: &Program, p: Option<&Pending>) -> Vec<u8> {
    let c::StructuredInfoTypeShape::Variant { cases, .. } = program.output_type.shape() else {
        panic!("optional pending")
    };
    let payload = cases
        .iter()
        .find(|c| c.tag() == "some")
        .unwrap()
        .payload_type();
    optional(&program.output_type, p.map(|p| pending_value(payload, p)))
        .canonical_bytes()
        .unwrap()
}
