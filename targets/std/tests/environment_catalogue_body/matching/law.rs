//! Ordinary Source expansion plus exact borrowed composition of the real Current.
use super::facts;
use conduit_core::*;
use conduit_plot::{
    ExpandedAuthoringPlot, PortableExpressionProgram, ProfileCatalog, StartupCatalog,
};
pub(super) struct Law {
    pub plot: ExpandedAuthoringPlot,
    pub program: PortableExpressionProgram,
}
pub(super) fn compile() -> Law {
    let mut startup = StartupCatalog::new();
    startup
        .insert_value_kind_alias("ResourceRef", kind_id(RESOURCE_REFERENCE_INFO_ID))
        .unwrap();
    let syntax = conduit_plot::parse_syntax_document(include_str!(
        "../../../../../bodies/environment/profiles/catalogue-match.conduit"
    ));
    assert!(syntax.diagnostics.is_empty(), "{:?}", syntax.diagnostics);
    let checked = conduit_plot::check_syntax_document(&syntax, &startup).unwrap();
    let plot = conduit_plot::expand_canonical_plot_for_authoring(
        &checked,
        "recorder-catalogue-match",
        &ProfileCatalog::new(),
    )
    .unwrap();
    let [gear] = plot.expanded.gears.as_slice() else {
        panic!("single ordinary expression")
    };
    let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
        panic!("checked expression")
    };
    let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
    assert_eq!(program.input_maximum_bytes, Some(8192));
    Law { plot, program }
}
pub(super) fn candidate(
    program: &PortableExpressionProgram,
    pending: &facts::Pending,
    current: &[u8],
) -> Vec<u8> {
    let pending = facts::pending_value(facts::field(&program.input_type, "pending"), pending)
        .canonical_bytes()
        .unwrap();
    let current_value = validate_canonical_structured_value(current).unwrap();
    let pending_value = validate_canonical_structured_value(&pending).unwrap();
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("candidate record")
    };
    assert_eq!(
        fields.iter().map(|field| field.name()).collect::<Vec<_>>(),
        ["current", "pending"]
    );
    assert_eq!(
        current_value.type_bytes(),
        facts::field(&program.input_type, "current")
            .canonical_bytes()
            .unwrap()
    );
    let mut composer = PreparedStructuredComposer::new(&program.input_type, 8192).unwrap();
    let candidate = composer.record(&[current_value, pending_value]).unwrap();
    let checked = validate_canonical_structured_value(candidate).unwrap();
    let copied = checked.record_field("current").unwrap().unwrap();
    assert_eq!(copied.type_bytes(), current_value.type_bytes());
    assert_eq!(copied.value_node(), current_value.value_node());
    assert_eq!(
        checked
            .record_field("pending")
            .unwrap()
            .unwrap()
            .value_node(),
        pending_value.value_node()
    );
    candidate.to_vec()
}
