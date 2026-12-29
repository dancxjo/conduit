use super::*;
#[test]
fn immutable_checked_demand_cache_preserves_direct_source_and_type_laws() {
    let direct = check_numerical_demand_types().unwrap();
    let cached = hosted_numerical_demand_types().unwrap();
    assert_eq!(cached, &direct);
    let ty = direct
        .native_types
        .iter()
        .find(|ty| ty.name == "NumericalDemand")
        .unwrap();
    assert_eq!(numerical_demand_type(), ty.value_type);
    let mut detached = cached.clone();
    detached.native_types.clear();
    assert_eq!(hosted_numerical_demand_types().unwrap(), &direct);
}

#[test]
fn embedded_types_reuse_the_complete_checked_document_only() {
    let direct = check_numerical_types().unwrap();
    let cached = hosted_numerical_types().unwrap();
    assert_eq!(cached, &direct);
    assert!(core::ptr::eq(cached, hosted_numerical_types().unwrap()));
    assert!(core::ptr::eq(types(), cached.native_types.as_slice()));
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    for ty in &direct.native_types {
        assert_eq!(named(&ty.name), ty.value_type);
        assert_eq!(
            startup.native_law_witness(&ty.name),
            direct.native_law_witness(&ty.name)
        );
    }
    let mut detached = cached.clone();
    detached.native_types.clear();
    assert_eq!(hosted_numerical_types().unwrap(), &direct);
}

#[test]
fn detached_kinds_cannot_change_built_in_contracts() {
    let face = build_face();
    let producer = build_realize();
    let mut owned = numerical_face_semantic_contract();
    assert_eq!(owned, face);
    owned.inputs.clear();
    owned.configuration.clear();
    let mut owned = numerical_realize_semantic_contract();
    assert_eq!(owned, producer);
    owned.outputs.clear();
    owned.semantic_laws.clear();
    assert_eq!(numerical_face_semantic_contract(), face);
    assert_eq!(numerical_realize_semantic_contract(), producer);
    assert_eq!(
        &demand_profile(),
        numerical_demand_type().profile().unwrap().value_kind()
    );
}
