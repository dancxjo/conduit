//! Bounded materialization from the original checked Body containment witness.
use super::*;
use conduit_body::PreparedBodyFragment;

/// Account the materializer after Body verification has retained the exact
/// fragment. The bounds for Body verification and runtime storage are separate.
pub fn prepared_body_fragment_lowering_bytes(
    scope: PreparedBodyFragment<'_>,
) -> Result<usize, LoweringError> {
    if !scope.plot_plan().activations.is_empty()
        || !scope.plot_plan().activation_preparations.is_empty()
    {
        return Err(LoweringError::UnsupportedOwnedLayout);
    }
    let layout = remote_fragment_lowering_layout(scope.fragment())?;
    layout
        .retained_owned_bytes
        .checked_add(layout.refusal_owned_bytes)
        .ok_or(LoweringError::CapacityOverflow)
}

/// Lower after the caller admits the measured allocation in its own ledger.
/// Only a witness produced by the Body verifier can select this entrance.
pub fn lower_prepared_body_fragment(
    scope: PreparedBodyFragment<'_>,
    admitted_bytes: usize,
) -> Result<LoweredPlanFragment, LoweringError> {
    if prepared_body_fragment_lowering_bytes(scope)? > admitted_bytes {
        return Err(LoweringError::CapacityOverflow);
    }
    let fragment = scope.fragment();
    admission::validate_verified_fragment(fragment, FIXED_KERNEL_STORAGE_PROFILE)?;
    lower_verified_fragment_for_profile(fragment, FIXED_KERNEL_STORAGE_PROFILE)
}
