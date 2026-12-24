//! Owner-checked Audio Types for downstream authored composition.
//!
//! Import retains nominal identities, primitive field refinements and complete
//! portable Boolean laws from the same checked source as Audio's Native ABI.
//! The default import uses build-time metadata. Explicit witness preparation rechecks Source.

use alloc::{string::String, vec::Vec};
use conduit_plot::{rust_binding::NativeBindingRefusal, CheckedNativeType, StartupCatalog};

/// Returns every checked Type owned by Audio's generated Native bindings.
///
/// Allocation and metadata reconstruction belong to authoring/preparation.
/// Invariant programs are reconstructed from their exact canonical bytes.
pub fn checked_types() -> Result<Vec<CheckedNativeType>, NativeBindingRefusal> {
    crate::generated::checked_authoring_types()
}

/// Installs the owner names and their complete checked contracts for authoring.
pub fn install(startup: &mut StartupCatalog) -> Result<(), String> {
    for ty in conduit_data::clock_authoring::checked_types()
        .map_err(|error| alloc::format!("Data clock Type metadata: {error:?}"))?
    {
        startup.insert_checked_native_type(ty.name.clone(), &ty)?;
    }
    for ty in checked_types().map_err(|error| alloc::format!("Audio Type metadata: {error:?}"))? {
        startup.insert_checked_native_type(ty.name.clone(), &ty)?;
    }
    Ok(())
}

/// Prepare a standalone catalog with replayable declaration custody for the
/// core Audio and trajectory Types. Unlike `install`, this opt-in path checks
/// the owner Source during preparation. No partial catalog escapes a refusal.
pub fn trajectory_catalog() -> Result<StartupCatalog, String> {
    let source = concat!(
        include_str!("../types.conduit"),
        "\n",
        include_str!("../trajectory_types.conduit")
    );
    let mut catalog = StartupCatalog::new();
    let checked =
        conduit_plot::check_syntax_document(&conduit_plot::parse_syntax_document(source), &catalog)
            .map_err(|error| alloc::format!("Audio trajectory declarations: {error:?}"))?;
    let generated =
        checked_types().map_err(|error| alloc::format!("Audio Type metadata: {error:?}"))?;
    for ty in &checked.native_types {
        let witness = checked
            .native_law_witness(&ty.name)
            .ok_or_else(|| alloc::format!("missing Audio declaration witness: {}", ty.name))?;
        if witness.checked_type() != ty || !generated.contains(ty) {
            return Err(alloc::format!(
                "Audio declaration differs from generated Type: {}",
                ty.name
            ));
        }
        catalog.insert_native_law_witness(ty.name.clone(), witness)?;
    }
    Ok(catalog)
}
