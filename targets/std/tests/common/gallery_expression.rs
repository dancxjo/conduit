use conduit_plot::{check_syntax_document, parse_syntax_document, ProfileCatalog, StartupCatalog};
pub(super) fn expression(source: &str, entry: &str) -> conduit_plot::PortableExpressionProgram {
    let checked =
        check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
    let plan =
        conduit_plot::expand_canonical_plot_for_authoring(&checked, entry, &ProfileCatalog::new())
            .unwrap();
    let [gear] = plan.expanded.gears.as_slice() else {
        panic!()
    };
    let conduit_core::ConfigurationValue::Text(hex) = &gear
        .configuration
        .iter()
        .find(|field| field.key == "program")
        .unwrap()
        .value
    else {
        panic!()
    };
    conduit_plot::PortableExpressionProgram::from_canonical_hex(hex).unwrap()
}
