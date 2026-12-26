use super::*;

fn state() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(fresh_identity("conduit-arm-install", "fixture"));
    fs::create_dir_all(&root).unwrap();
    root
}
fn installation(state: &Path, revision: &str) -> Installation {
    let product = state.join(format!("product-{revision}"));
    fs::write(&product, b"fixture only, never executed").unwrap();
    Installation {
        schema: INSTALL_SCHEMA.into(),
        host_id: "host/unchanged".into(),
        release_source_identity: revision.into(),
        release_bundle_sha256: format!("sha256:{}", revision.repeat(64)),
        product_executable: product.display().to_string(),
        body_state: None,
        joined_body_state: None,
        selected_speech: None,
        selected_model: None,
        selected_todo_checkpoint: None,
        selected_host_configuration: None,
    }
}
fn requested(next: &Installation) -> ReleaseManifest {
    ReleaseManifest {
        schema: RELEASE_SCHEMA.into(),
        target_id: None,
        make_package_id: None,
        output: None,
        builder_adapter: None,
        deployment_adapter: None,
        source_identity: next.release_source_identity.clone(),
        bundle_sha256: next.release_bundle_sha256.clone(),
        files: Vec::new(),
    }
}

#[test]
fn actual_atomic_writes_first_install_failure_restore_absence_without_activation() {
    let root = state();
    let next = installation(&root, "a");
    // The real atomic selector writer refuses this occupied staging pathname.
    fs::create_dir(root.join("installation.tmp")).unwrap();
    let failure = commit(&root, &next, None).unwrap_err();
    assert!(failure.contains("predecessor restored"), "{failure}");
    assert!(!root.join(SELECTOR).exists());
    assert!(!root.join(UNIT).exists());
    require_no_pending(&root).unwrap();
    fs::remove_dir(root.join("installation.tmp")).unwrap();
    commit(&root, &next, None).unwrap();
    assert_eq!(
        read_installation(&root.join(SELECTOR)).unwrap().host_id,
        "host/unchanged"
    );
    assert_eq!(
        fs::read_to_string(root.join(UNIT)).unwrap(),
        linux_service_definition(&root, &next).unwrap()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_upgrade_write_failure_fences_then_exact_private_predecessor_restore() {
    let root = state();
    let prior = installation(&root, "a");
    let next = installation(&root, "b");
    commit(&root, &prior, None).unwrap();
    let old_selector = fs::read(root.join(SELECTOR)).unwrap();
    let old_unit = fs::read(root.join(UNIT)).unwrap();
    fs::create_dir(root.join("installation.tmp")).unwrap();
    let failure = commit(&root, &next, Some(&prior)).unwrap_err();
    assert!(failure.contains("fenced"), "{failure}");
    assert!(read_installation(&root.join(SELECTOR))
        .unwrap_err()
        .contains("interrupted ARM64"));
    let pending: Pending = serde_json::from_slice(&fs::read(root.join(MARKER)).unwrap()).unwrap();
    assert_eq!(
        pending.predecessor.as_deref(),
        Some(prior.release_bundle_sha256.as_str())
    );
    assert_eq!(pending.selector.as_deref(), Some(old_selector.as_slice()));
    assert_eq!(pending.unit.as_deref(), Some(old_unit.as_slice()));
    fs::remove_dir(root.join("installation.tmp")).unwrap();
    // The public recovery path additionally verifies an actual ARM predecessor;
    // this private filesystem fixture exercises only the real restoration seam.
    restore(&root, &pending).unwrap();
    assert_eq!(fs::read(root.join(SELECTOR)).unwrap(), old_selector);
    assert_eq!(fs::read(root.join(UNIT)).unwrap(), old_unit);
    require_no_pending(&root).unwrap();
    commit(&root, &next, Some(&prior)).unwrap();
    assert_eq!(
        read_installation(&root.join(SELECTOR))
            .unwrap()
            .release_bundle_sha256,
        next.release_bundle_sha256
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn interrupted_first_install_only_accepts_same_reviewed_request() {
    let root = state();
    let next = installation(&root, "a");
    let other = installation(&root, "b");
    let pending = Pending {
        predecessor: None,
        requested: next.release_bundle_sha256.clone(),
        selector: None,
        unit: None,
    };
    write_json_atomic(&root.join(MARKER), &pending).unwrap();
    fs::write(root.join(UNIT), b"interrupted preparation").unwrap();
    let reviewed = Reviewed {
        manifest_name: "fixture-only".into(),
    };
    assert!(recover(&reviewed, &root, &requested(&other)).is_err());
    assert!(root.join(MARKER).exists());
    recover(&reviewed, &root, &requested(&next)).unwrap();
    assert!(!root.join(UNIT).exists());
    assert!(!root.join(SELECTOR).exists());
    require_no_pending(&root).unwrap();
    fs::remove_dir_all(root).unwrap();
}
