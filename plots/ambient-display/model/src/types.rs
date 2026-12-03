//! Authored observation Types, including complete original image owner custody.
use alloc::{format, string::String};
use conduit_plot::{
    check_syntax_document, parse_syntax_document, CheckedSyntaxDocument, StartupCatalog,
};

pub const AMBIENT_DISPLAY_TYPES_SOURCE: &str = include_str!("../../types.conduit");

/// Allocating preparation only. No observation or effect is created.
pub fn prepare_ambient_display_types() -> Result<CheckedSyntaxDocument, String> {
    #[cfg(feature = "hosted-catalog-cache")]
    {
        // Both inputs are compiled Source. Per-Host offers, observations and
        // authority are prepared separately from these immutable declarations.
        static CHECKED: std::sync::OnceLock<Result<CheckedSyntaxDocument, String>> =
            std::sync::OnceLock::new();
        CHECKED.get_or_init(check_ambient_display_types).clone()
    }
    #[cfg(not(feature = "hosted-catalog-cache"))]
    check_ambient_display_types()
}

fn check_ambient_display_types() -> Result<CheckedSyntaxDocument, String> {
    let image_owner = conduit_face::image_resource_source_catalog()?;
    check_syntax_document(
        &parse_syntax_document(AMBIENT_DISPLAY_TYPES_SOURCE),
        &image_owner,
    )
    .map_err(|error| format!("ambient display Types: {error:?}"))
}

/// Install exact checked Types/laws without granting their external effects.
pub fn install_ambient_display_types(startup: &mut StartupCatalog) -> Result<(), String> {
    let checked = prepare_ambient_display_types()?;
    let mut staged = startup.clone();
    for value_type in &checked.native_types {
        staged.insert_checked_native_type_from_document(
            &value_type.name,
            &checked,
            &value_type.identity,
        )?;
    }
    *startup = staged;
    Ok(())
}

#[cfg(all(test, feature = "hosted-catalog-cache"))]
mod tests {
    use super::*;

    #[test]
    fn hosted_results_preserve_checked_source_and_are_independently_owned() {
        let direct = check_ambient_display_types().unwrap();
        let mut first = prepare_ambient_display_types().unwrap();
        assert_eq!(first, direct);
        first.native_types.clear();
        assert_eq!(prepare_ambient_display_types().unwrap(), direct);
    }
}
