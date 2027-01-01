//! Speech Types and their exact refinement laws in ordinary `.conduit` authoring.
#[path = "../build_support/audio_imports.rs"]
mod audio_imports;
#[path = "../build_support/authoring_types.rs"]
mod authoring_types;
#[path = "../build_support/semantic_source.rs"]
// The runtime imports Language identities; complete Speech source is build-only.
#[allow(dead_code)]
mod semantic_source;
use alloc::{string::String, vec::Vec};
use conduit_plot::{CheckedNativeType, StartupCatalog};

/// Owner-checked Speech Types with their complete refinements and laws.
/// Selective composition can import one exact Type without installing unrelated
/// owner names that the caller's own Source declares separately.
pub fn checked_types() -> Result<Vec<CheckedNativeType>, String> {
    authoring_types::decode(
        include_bytes!(concat!(env!("OUT_DIR"), "/authoring_types.bin")),
        crate::semantic::IPA_CONSTRUCTOR_SOURCE_ID,
    )
}

/// Domain preparation only. Imports retain the same declarations, bounds and
/// invariants used by generated Native bindings; no renderer or speaking grant.
pub fn install(startup: &mut StartupCatalog) -> Result<(), String> {
    let audio = conduit_audio::authoring::checked_types()
        .map_err(|error| alloc::format!("Audio Type metadata: {error:?}"))?;
    for &(name, _, _) in audio_imports::PATHS {
        let ty = audio
            .iter()
            .find(|ty| ty.name == name)
            .ok_or_else(|| alloc::format!("missing Audio owner Type '{name}'"))?;
        startup.insert_checked_native_type(name, ty)?;
    }
    let identities = semantic_source::language_identities()?;
    for (name, ty) in conduit_language::identity_types() {
        if let Some(checked) = identities.native_types.iter().find(|ty| ty.name == name) {
            if checked.value_type != ty {
                return Err(alloc::format!(
                    "Language Type '{name}' differs from its owner"
                ));
            }
            // Language's broad catalog may already have installed the bare
            // shape. A qualified import retains the owner's laws without
            // overwriting that registration or copying its declarations.
            startup.insert_checked_native_type(alloc::format!("language/{name}"), checked)?;
        }
        startup.ensure_structured_type(name, ty)?;
    }
    for (name, ty) in conduit_language::prosody::prosody_types() {
        if matches!(
            name,
            "LanguageProsodyChoice"
                | "LanguageProsodyBoundary"
                | "LanguageProsodyProminence"
                | "LanguageProsodyPitch"
        ) {
            startup.ensure_structured_type(name, ty)?;
        }
    }
    let types = installation_types()?;
    for ty in types.iter() {
        startup.insert_checked_native_type(ty.name.clone(), ty)?;
    }
    Ok(())
}

// The installed CLI and the Birth editor have different catalogs. Only the
// embedded owner table and its Source ID are identical for this executable.
// Keep every catalog-specific insertion and conflict check in install.
fn installation_types() -> Result<alloc::borrow::Cow<'static, [CheckedNativeType]>, String> {
    #[cfg(feature = "hosted-catalog-cache")]
    {
        extern crate std;
        static TYPES: std::sync::OnceLock<Result<Vec<CheckedNativeType>, String>> =
            std::sync::OnceLock::new();
        TYPES
            .get_or_init(checked_types)
            .as_deref()
            .map(alloc::borrow::Cow::Borrowed)
            .map_err(Clone::clone)
    }
    #[cfg(not(feature = "hosted-catalog-cache"))]
    checked_types().map(alloc::borrow::Cow::Owned)
}

#[cfg(all(test, feature = "hosted-catalog-cache"))]
mod tests {
    use super::*;

    #[test]
    fn installed_metadata_preserves_every_checked_type_and_law() {
        let direct = checked_types().unwrap();
        assert!(!direct.is_empty());
        let first = installation_types().unwrap();
        assert_eq!(first.as_ref(), direct.as_slice());
        let second = installation_types().unwrap();
        assert!(core::ptr::eq(first.as_ref(), second.as_ref()));
        let mut private = first.into_owned();
        private[0].name.clear();
        assert_eq!(installation_types().unwrap().as_ref(), direct.as_slice());
    }

    #[test]
    fn independent_catalogs_still_check_their_own_conflicts() {
        let mut first = StartupCatalog::new();
        install(&mut first).unwrap();
        let mut second = StartupCatalog::new();
        install(&mut second).unwrap();
        assert_eq!(first, second);
        let mut conflict = StartupCatalog::new();
        let ty = installation_types().unwrap();
        let last = ty.last().unwrap();
        conflict
            .insert_checked_native_type(last.name.clone(), last)
            .unwrap();
        assert!(install(&mut conflict).unwrap_err().contains(&last.name));
        let mut next = StartupCatalog::new();
        install(&mut next).unwrap();
        assert_eq!(first, next);
    }
}
