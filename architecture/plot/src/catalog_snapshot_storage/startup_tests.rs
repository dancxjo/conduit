use crate::{
    check_syntax_document, parse_syntax_document, KindSignature, StartupCatalog,
    StartupParameterSignature,
};
use alloc::string::ToString;
use alloc::vec::Vec;
use conduit_core::{kind_id, CheckedFront, StructuredInfoType, StructuredInfoValue};

fn insert_kind(catalog: &mut StartupCatalog, name: &str) {
    catalog
        .insert(KindSignature {
            kind: name.to_string(),
            startup_parameters: Vec::new(),
        })
        .unwrap();
    catalog
        .insert_fore(
            name,
            CheckedFront::new(Vec::new(), Vec::new(), Vec::new(), None),
        )
        .unwrap();
}

#[test]
fn startup_catalog_extension_preserves_borrowed_kind_and_fore_and_refusals() {
    fn require_send_sync<T: Send + Sync>() {}
    require_send_sync::<StartupCatalog>();
    let mut original = StartupCatalog::new();
    insert_kind(&mut original, "snapshot/a");
    let mut extended = original.clone();
    insert_kind(&mut extended, "snapshot/b");
    assert_eq!(
        original.signature("snapshot/a"),
        extended.signature("snapshot/a")
    );
    assert_eq!(original.fore("snapshot/a"), extended.fore("snapshot/a"));
    assert!(original.signature("snapshot/b").is_none());
    assert!(original.fore("snapshot/b").is_none());
    #[cfg(target_has_atomic = "ptr")]
    {
        assert!(core::ptr::eq(
            original.signature("snapshot/a").unwrap(),
            extended.signature("snapshot/a").unwrap()
        ));
        assert!(core::ptr::eq(
            original.fore("snapshot/a").unwrap(),
            extended.fore("snapshot/a").unwrap()
        ));
    }
    let before = extended.clone();
    assert!(extended
        .insert(KindSignature {
            kind: "snapshot/a".into(),
            startup_parameters: Vec::new()
        })
        .is_err());
    assert!(extended
        .insert_fore(
            "snapshot/a",
            CheckedFront::new(Vec::new(), Vec::new(), Vec::new(), None)
        )
        .is_err());
    assert_eq!(extended, before);
    let mut independently_installed = StartupCatalog::new();
    insert_kind(&mut independently_installed, "snapshot/b");
    insert_kind(&mut independently_installed, "snapshot/a");
    assert_eq!(independently_installed, extended);
}

#[test]
fn startup_catalog_clone_keeps_exact_native_laws_dependency_conflicts_and_source_scope() {
    let owner = check_syntax_document(
        &parse_syntax_document("type Counted = {\n value: U64\n where .value <= 17\n}\n"),
        &StartupCatalog::new(),
    )
    .unwrap();
    let counted = &owner.native_types[0];
    assert!(!counted.invariants.is_empty());
    let other = check_syntax_document(
        &parse_syntax_document("type Other = {\n value: U16\n where .value <= 9\n}\n"),
        &StartupCatalog::new(),
    )
    .unwrap();
    let other = &other.native_types[0];
    let mut original = StartupCatalog::new();
    original
        .insert_checked_native_type_from_document("snapshot/Counted", &owner, &counted.identity)
        .unwrap();
    let original_source = parse_syntax_document(
        "with snapshot/Counted as Counted\ntype Holder = {\n value: Counted\n}\n",
    );
    let independent = check_syntax_document(&original_source, &original).unwrap();
    let mut extended = original.clone();
    extended
        .insert_checked_native_type("snapshot/Other", other)
        .unwrap();
    extended
        .insert_value_kind_alias("ExactCount", kind_id(conduit_core::COUNT_INFO_ID))
        .unwrap();
    assert_eq!(
        original.structured_type("snapshot/Counted"),
        extended.structured_type("snapshot/Counted")
    );
    assert_eq!(
        original.structured_type_invariants("snapshot/Counted"),
        Some(counted.invariants.as_slice())
    );
    assert_eq!(
        extended.structured_type_invariants("snapshot/Counted"),
        Some(counted.invariants.as_slice())
    );
    #[cfg(target_has_atomic = "ptr")]
    assert!(core::ptr::eq(
        original.structured_type("snapshot/Counted").unwrap(),
        extended.structured_type("snapshot/Counted").unwrap()
    ));
    assert!(original.structured_type("snapshot/Other").is_none());
    assert!(original.value_kind_alias("ExactCount").is_none());
    let fresh = check_syntax_document(&original_source, &extended).unwrap();
    assert_eq!(fresh.source_document_id, independent.source_document_id);
    assert_eq!(fresh.native_types, independent.native_types);
    let other_source =
        parse_syntax_document("with snapshot/Other as Other\ntype Holder = {\n value: Other\n}\n");
    assert!(check_syntax_document(&other_source, &original).is_err());
    assert!(check_syntax_document(&other_source, &extended).is_ok());

    let before_conflict = extended.clone();
    assert!(extended
        .insert_checked_native_type("snapshot/Counted", other)
        .is_err());
    assert_eq!(extended, before_conflict);
    // Independently exercise private retained dependency custody, without
    // installing a second alias for the same root in the Source above.
    let mut custody = StartupCatalog::new();
    custody.retain_native_dependency(counted.clone()).unwrap();
    let before = custody.clone();
    let mut conflicting = counted.clone();
    conflicting.invariants.clear();
    assert!(custody.retain_native_dependency(conflicting).is_err());
    assert_eq!(custody, before);
}

#[test]
fn startup_catalog_shared_checked_default_remains_exact_and_duplicate_refuses() {
    // Installed concrete default is admitted once; the snapshot shares
    // sealed canonical bytes, not an unchecked or source-local value.
    let value_type = StructuredInfoType::leaf(kind_id(conduit_core::BOOL_INFO_ID)).unwrap();
    let value = StructuredInfoValue::leaf(
        value_type.clone(),
        conduit_core::InfoBool::TRUE.encode().to_vec(),
    )
    .unwrap();
    let mut original = StartupCatalog::new();
    original
        .insert_structured_type("BoolSetting", value_type.clone())
        .unwrap();
    original
        .insert(KindSignature {
            kind: "snapshot/default".into(),
            startup_parameters: vec![StartupParameterSignature {
                name: "setting".into(),
                value_type: "BoolSetting".into(),
                default: Some("true".into()),
            }],
        })
        .unwrap();
    original
        .insert_structured_default("snapshot/default", "setting", &value)
        .unwrap();
    let key = ("snapshot/default".to_string(), "setting".to_string());
    let stored = original.structured_defaults.get(&key).unwrap();
    let mut extended = original.clone();
    insert_kind(&mut extended, "snapshot/unrelated");
    assert_eq!(
        stored.resolve().unwrap(),
        extended
            .structured_defaults
            .get(&key)
            .unwrap()
            .resolve()
            .unwrap()
    );
    #[cfg(target_has_atomic = "ptr")]
    assert!(core::ptr::eq(
        stored,
        extended.structured_defaults.get(&key).unwrap()
    ));
    let opposite =
        StructuredInfoValue::leaf(value_type, conduit_core::InfoBool::FALSE.encode().to_vec())
            .unwrap();
    let before = extended.clone();
    assert!(extended
        .insert_structured_default("snapshot/default", "setting", &opposite)
        .is_err());
    assert_eq!(extended, before);
}

#[cfg(target_has_atomic = "ptr")]
#[test]
fn startup_catalog_snapshot_preserves_precise_read_trace_and_whole_type_invalidation() {
    use crate::preparation_cache::read_trace::{CatalogueTable, TraceHandle};
    let mut original = StartupCatalog::new();
    insert_kind(&mut original, "snapshot/a");
    let mut extended = original.clone();
    insert_kind(&mut extended, "snapshot/b");
    let trace = TraceHandle::new();
    let observed = original.traced(trace.clone());
    let snapshot = observed.clone();
    assert!(snapshot.signature("snapshot/a").is_some());
    assert!(snapshot.fore("snapshot/b").is_none());
    drop(snapshot);
    drop(observed);
    let reads = trace.reads().expect("all tracing snapshots retired");
    assert!(reads
        .iter()
        .any(|read| read.table == CatalogueTable::Signature && read.key == "snapshot/a"));
    assert!(reads
        .iter()
        .any(|read| read.table == CatalogueTable::Fore && read.key == "snapshot/b"));
    assert!(original.same_read_context(&original.clone(), &reads));
    assert!(!original.same_read_context(&extended, &reads));
    let mut changed_type = original.clone();
    changed_type
        .insert_structured_type(
            "NewType",
            StructuredInfoType::leaf(kind_id(conduit_core::BOOL_INFO_ID)).unwrap(),
        )
        .unwrap();
    assert!(!original.same_read_context(&changed_type, &reads));
}
