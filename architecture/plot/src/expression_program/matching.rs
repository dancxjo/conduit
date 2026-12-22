//! Exact case selection shared by portable decoding and preparation.
use super::*;
use alloc::collections::BTreeSet;
use conduit_core::{StructuredInfoTypeShape, StructuredSelector, UnmatchedVariantDisposition};

pub(crate) fn selectors(
    variant: &StructuredInfoType,
    output: &StructuredInfoType,
    arms: &[(String, PortableExpressionNode)],
) -> Result<Vec<StructuredSelector>, PortableExpressionProgramRefusal> {
    let invalid = PortableExpressionProgramRefusal::MalformedEncoding;
    let StructuredInfoTypeShape::Variant { cases, .. } = variant.shape() else {
        return Err(invalid);
    };
    if arms.is_empty() || arms.len() != cases.len() {
        return Err(invalid);
    }
    let mut seen = BTreeSet::new();
    arms.iter()
        .map(|(tag, body)| {
            if body.value_type != *output || !seen.insert(tag) {
                return Err(PortableExpressionProgramRefusal::MalformedEncoding);
            }
            StructuredSelector::variant(
                variant.clone(),
                tag.clone(),
                UnmatchedVariantDisposition::Refuse,
            )
            .map_err(|_| PortableExpressionProgramRefusal::MalformedEncoding)
        })
        .collect()
}
