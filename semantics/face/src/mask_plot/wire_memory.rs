//! Owning-model preparation bound for the explicitly selected generic Mask.
//! This intentionally excludes configured/recursive Plan families. Fence before
//! deserializing: a post-parse refusal would not bound constructor workspace.
use crate::json_model_preflight::{
    generic_mask_plan_json_shape, native_mask_plan_json_shape, JsonModelShape,
};
use alloc::vec::Vec;
use core::mem::size_of;

pub(super) fn generic_preparation_bytes(bytes: &[u8]) -> Result<usize, &'static str> {
    if bytes.is_empty() || bytes.len() > super::MAX_EXPANDED_BYTES {
        return Err("generic Mask Plan expanded capacity");
    }
    let shape =
        generic_mask_plan_json_shape(bytes).map_err(|_| "unsupported generic Mask Plan model")?;
    model_preparation_bytes(shape).ok_or("generic Mask Plan storage overflow")
}

pub(super) fn native_preparation_bytes(bytes: &[u8]) -> Result<usize, &'static str> {
    if bytes.is_empty() || bytes.len() > super::MAX_EXPANDED_BYTES {
        return Err("native Mask Plan expanded capacity");
    }
    let shape =
        native_mask_plan_json_shape(bytes).map_err(|_| "unsupported native Mask Plan model")?;
    model_preparation_bytes(shape).ok_or("native Mask Plan storage overflow")
}

/// Conditional on the generic-family preparse fence above. Includes owning Vec
/// growth, boxed fixed Quantities, all strings and parser scratch. Excludes the
/// expanded input, inflater, caller clones and subsequent validation workspace.
pub(super) fn model_preparation_bytes(shape: JsonModelShape) -> Option<usize> {
    use conduit_core::*;
    let largest = [
        size_of::<PlanFragment>(),
        size_of::<KindSemanticLaw>(),
        size_of::<KindConfigurationField>(),
        size_of::<ConfigurationEntry>(),
        size_of::<ResourcePortContract>(),
        size_of::<PlannedResourceConnection>(),
        size_of::<BaseProviderBinding>(),
        size_of::<PlannedGear>(),
        size_of::<PlannedConnection>(),
        size_of::<PlannedForePort>(),
        size_of::<PortDescriptor>(),
        size_of::<HostCallRequirement>(),
        size_of::<ResourceBinding>(),
        size_of::<AuthorityBinding>(),
        size_of::<AdmittedLine>(),
        size_of::<StartupDependency>(),
        size_of::<ExpectedTerminal>(),
        size_of::<ExpectedSign>(),
        size_of::<FragmentCommitment>(),
        size_of::<PlacementId>(),
        size_of::<CheckedValueContract>(),
        size_of::<ValueConstraint>(),
        size_of::<TextPatternState>(),
        size_of::<TextPatternTransition>(),
        size_of::<Vec<u8>>(),
        size_of::<alloc::string::String>(),
    ]
    .into_iter()
    .max()?;
    let complex = shape
        .object_or_string_array_elements
        .checked_mul(2)?
        .checked_add(shape.arrays.checked_mul(4)?)?
        .checked_mul(largest)?;
    // Numeric arrays only own bytes; use eight bytes per scalar conservatively,
    // including Vec's minimum first allocation for each array.
    let numeric = shape
        .numeric_array_elements
        .checked_mul(2)?
        .checked_add(shape.arrays.checked_mul(8)?)?
        .checked_mul(8)?;
    let boxes = shape.arrays.checked_mul(size_of::<Quantity>())?;
    let strings_and_scratch = shape.string_source_bytes.checked_mul(4)?;
    size_of::<Plan>()
        .checked_add(complex)?
        .checked_add(numeric)?
        .checked_add(boxes)?
        .checked_add(strings_and_scratch)?
        .checked_add(8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generic_fence_accepts_ordinary_owners_and_refuses_custom_families_before_parse() {
        assert!(generic_preparation_bytes(br#"{"fragments":[{"placements":[{"configuration":[],"semantic_contract":{"configuration":[],"laws":[]},"resources":[{"protected":null,"compute":null}]}]}]}"#).is_ok());
        for bytes in [
            br#"{"activations":[{}]}"#.as_slice(),
            br#"{"configuration":[{"value":{"Structured":{}}}]}"#,
            br#"{"semantic_contract":{"laws":["custom"]}}"#,
            br#"{"resources":[{"content":{}}]}"#,
            br#"{"execution_regions":[{}]}"#,
            br#"{"base":{}}"#,
        ] {
            assert!(generic_preparation_bytes(bytes).is_err());
        }
        assert!(generic_preparation_bytes(br#"{"\u0063onfiguration":[{}]}"#).is_err());
    }
    #[test]
    fn native_fence_admits_plain_local_resource_family_only() {
        let native = br#"{"base":{"base_id":"display"},"laws":[{"ResourcePorts":[{"mobility":"HostLocal"}]}],"resource":{"contract":{"mobility":"HostLocal"},"source_binding":{"content":null,"compute":null,"protected":null}},"value_contract":null}"#;
        assert!(native_preparation_bytes(native).is_ok());
        assert!(generic_preparation_bytes(native).is_err());
        for bytes in [
            br#"{"laws":[{"ResourcePorts":[],"Other":[]}] }"#.as_slice(),
            br#"{"laws":[{"Other":[]}] }"#,
            br#"{"laws":[{"ResourcePorts":[]},"Other"]}"#,
            br#"{"laws":[{"ResourcePorts":[]}],"mobility":"AdmittedTransfer"}"#,
            br#"{"resource":{"source_binding":{"content":{}}}}"#,
            br#"{"value_contract":{}}"#,
            br#"{"realization_properties":[{}]}"#,
        ] {
            assert!(native_preparation_bytes(bytes).is_err());
        }
    }
    #[test]
    fn native_configuration_accepts_only_the_checked_label() {
        let label = br#"{"configuration":[{"key":"label","value":{"Text":"Resource view"}}]}"#;
        assert!(native_preparation_bytes(label).is_ok());
        assert!(generic_preparation_bytes(label).is_err());
        for bytes in [
            br#"{"configuration":[{"key":"other","value":{"Text":"Resource view"}}]}"#.as_slice(),
            br#"{"configuration":[{"key":"label","value":{"Structured":{}}}]}"#,
            br#"{"configuration":[{"key":"label","value":{"Text":" "}}]}"#,
            br#"{"configuration":[{"key":"label","default_value":{"Text":""},"rule":{"DataLabel":{"maximum":129}}}]}"#,
        ] {
            assert!(native_preparation_bytes(bytes).is_err());
        }
    }
    #[test]
    fn model_bound_fences_overflow() {
        assert!(model_preparation_bytes(JsonModelShape::default()).is_some());
        assert!(model_preparation_bytes(JsonModelShape {
            arrays: usize::MAX,
            ..Default::default()
        })
        .is_none());
    }
}
