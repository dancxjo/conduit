//! Resolve only checked finite collection extents during specialization.
use super::{Resolver, StartupCatalog, SyntaxCheckDiagnostic};
use crate::{ActivationSyntax, Span};
use alloc::format;

pub(super) fn check(
    mode: &mut ActivationSyntax,
    catalog: &StartupCatalog,
    resolver: &Resolver<'_>,
    span: Span,
) -> Result<(), SyntaxCheckDiagnostic> {
    if let crate::ActivationCapacity::Parameter(name) = mode.capacity() {
        if !resolver.is_u16_parameter(name) {
            return Err(SyntaxCheckDiagnostic {
                code: "CND-FRM-062",
                span,
                message: format!(
                    "activation capacity '{name}' must be a declared U16 startup parameter"
                ),
            });
        }
    }
    if let crate::ActivationCapacity::CollectionExtent(name) = mode.capacity() {
        let count = collection_extent(catalog, name).ok_or_else(|| SyntaxCheckDiagnostic {
            code: "CND-FRM-062",
            span,
            message: format!(
                "activation extent({name}) requires an exact, positive fixed collection Type"
            ),
        })?;
        mode.specialize_capacity(count);
    }
    Ok(())
}

fn collection_extent(catalog: &StartupCatalog, name: &str) -> Option<u16> {
    use conduit_core::StructuredInfoTypeShape as Shape;
    let mut collection = catalog.structured_type(name).or_else(|| {
        let kind = conduit_core::kind_id(name);
        catalog
            .structured_type_name(&kind)
            .and_then(|name| catalog.structured_type(name))
    })?;
    while let Shape::Nominal { representation, .. } = collection.shape() {
        collection = representation;
    }
    match collection.shape() {
        Shape::Collection { length, .. } if length > 0 => Some(length),
        _ => None,
    }
}
