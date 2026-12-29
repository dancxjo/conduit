//! Fixed schema and Kind derivation only. A caller always gets independent
//! owned Kinds and installs the original law witnesses in its own catalogs.
//! No user documents, demands, offers, authority or Play state enter a slot.
use super::*;
use conduit_plot::{CheckedNativeType, CheckedSyntaxDocument};
#[cfg(feature = "hosted-numerical-catalog-cache")]
use std::sync::OnceLock;

fn check_numerical_types() -> Result<CheckedSyntaxDocument, String> {
    conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(NUMERICAL_TYPES_SOURCE),
        &StartupCatalog::new(),
    )
    .map_err(|why| format!("numeric Types: {why:?}"))
}
#[cfg(feature = "hosted-numerical-catalog-cache")]
fn hosted_numerical_types() -> Result<&'static CheckedSyntaxDocument, String> {
    // Only embedded Types under the fixed empty StartupCatalog, including their law witnesses.
    static CHECKED: OnceLock<Result<CheckedSyntaxDocument, String>> = OnceLock::new();
    CHECKED
        .get_or_init(check_numerical_types)
        .as_ref()
        .map_err(Clone::clone)
}
#[cfg(feature = "hosted-numerical-catalog-cache")]
pub(super) fn types() -> &'static [CheckedNativeType] {
    let document = hosted_numerical_types().expect("reviewed finite numerical Types");
    &document.native_types
}
#[cfg(not(feature = "hosted-numerical-catalog-cache"))]
pub(super) fn types() -> Vec<CheckedNativeType> {
    let document = check_numerical_types().expect("reviewed finite numerical Types");
    document.native_types
}
pub(super) fn named(name: &str) -> StructuredInfoType {
    #[cfg(feature = "hosted-numerical-catalog-cache")]
    let ty = types()
        .iter()
        .find(|t| t.name == name)
        .map(|t| t.value_type.clone());
    #[cfg(not(feature = "hosted-numerical-catalog-cache"))]
    let ty = types()
        .into_iter()
        .find(|t| t.name == name)
        .map(|t| t.value_type);
    ty.expect("reviewed numerical Type name")
}
pub fn numerical_request_type() -> StructuredInfoType {
    named("NumericalRequest")
}
pub fn numerical_result_type() -> StructuredInfoType {
    named("NumericalResult")
}
fn check_numerical_demand_types() -> Result<CheckedSyntaxDocument, String> {
    conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(NUMERICAL_DEMAND_TYPES_SOURCE),
        &StartupCatalog::new(),
    )
    .map_err(|why| format!("numeric demand Types: {why:?}"))
}
#[cfg(feature = "hosted-numerical-catalog-cache")]
fn hosted_numerical_demand_types() -> Result<&'static CheckedSyntaxDocument, String> {
    // Only the embedded demand schema. No policy, offer, Host authority or live state.
    static CHECKED: OnceLock<Result<CheckedSyntaxDocument, String>> = OnceLock::new();
    CHECKED
        .get_or_init(check_numerical_demand_types)
        .as_ref()
        .map_err(Clone::clone)
}
pub fn numerical_demand_type() -> StructuredInfoType {
    #[cfg(feature = "hosted-numerical-catalog-cache")]
    let document = hosted_numerical_demand_types().expect("reviewed finite numerical demand Types");
    #[cfg(not(feature = "hosted-numerical-catalog-cache"))]
    let document = check_numerical_demand_types().expect("reviewed finite numerical demand Types");
    document
        .native_types
        .iter()
        .find(|ty| ty.name == "NumericalDemand")
        .expect("reviewed numerical demand Type name")
        .value_type
        .clone()
}

pub(super) fn install_types(startup: &mut StartupCatalog) -> Result<(), String> {
    #[cfg(feature = "hosted-numerical-catalog-cache")]
    let documents = [hosted_numerical_types()?, hosted_numerical_demand_types()?];
    #[cfg(not(feature = "hosted-numerical-catalog-cache"))]
    let documents = [&check_numerical_types()?, &check_numerical_demand_types()?];
    for checked in documents {
        for ty in &checked.native_types {
            if let Some(witness) = checked.native_law_witness(&ty.name) {
                startup.insert_native_law_witness(&ty.name, witness)?;
            } else {
                // A Type without recoverable custody remains a shape, not
                // authority to select an evaluator requiring its Native laws.
                startup.insert_structured_type(&ty.name, ty.value_type.clone())?;
            }
        }
    }
    Ok(())
}

pub fn numerical_realize_semantic_contract() -> Kind {
    #[cfg(feature = "hosted-numerical-catalog-cache")]
    {
        static KIND: OnceLock<Kind> = OnceLock::new();
        KIND.get_or_init(build_realize).clone()
    }
    #[cfg(not(feature = "hosted-numerical-catalog-cache"))]
    build_realize()
}

pub fn numerical_face_semantic_contract() -> Kind {
    #[cfg(feature = "hosted-numerical-catalog-cache")]
    {
        static KIND: OnceLock<Kind> = OnceLock::new();
        KIND.get_or_init(build_face).clone()
    }
    #[cfg(not(feature = "hosted-numerical-catalog-cache"))]
    build_face()
}

pub(super) fn demand_profile() -> KindId {
    fn derive() -> KindId {
        numerical_demand_type()
            .profile()
            .unwrap()
            .value_kind()
            .clone()
    }
    #[cfg(feature = "hosted-numerical-catalog-cache")]
    {
        static PROFILE: OnceLock<KindId> = OnceLock::new();
        PROFILE.get_or_init(derive).clone()
    }
    #[cfg(not(feature = "hosted-numerical-catalog-cache"))]
    derive()
}

#[cfg(all(test, feature = "hosted-numerical-catalog-cache"))]
mod tests;
