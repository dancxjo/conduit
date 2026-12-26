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

#[test]
fn native_arm64_renamed_executable_cannot_fall_back_to_legacy_install() {
    let root = state();
    let next = installation(&root, "a");
    let mut manifest = requested(&next);
    manifest.target_id = Some("std/aarch64/raspberry-pi-3-model-b-plus-rev-1.3".into());
    manifest.files.push(ReleaseFile {
        path: "conduit-renamed-executable".into(),
        bytes: 7,
        sha256: digest(b"fixture"),
    });
    assert!(requires_reviewed_receipt(true, &manifest)
        .unwrap_err()
        .contains("requires its reviewed ABI receipt"));
    manifest.target_id = Some("std/x86_64/computer".into());
    assert!(!requires_reviewed_receipt(false, &manifest).unwrap());
    if cfg!(target_arch = "x86_64") {
        assert!(Reviewed::validate(&root, &manifest).unwrap().is_none());
    }
    manifest.files[0].path = PRODUCT.into();
    assert!(requires_reviewed_receipt(false, &manifest).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_immutable_promotion_syncs_exact_regular_files_and_refuses_symlink_reuse() {
    use std::os::unix::fs::PermissionsExt;
    let root = state();
    let bundle = root.join("bundle");
    fs::create_dir(&bundle).unwrap();
    let payload = b"fixture executable, not executed";
    fs::write(bundle.join(PRODUCT), payload).unwrap();
    let state = prepare_state_directory(&root.join("missing/ancestors/state")).unwrap();
    let next = installation(&state, "a");
    let mut manifest = requested(&next);
    manifest.files.push(ReleaseFile {
        path: PRODUCT.into(),
        bytes: payload.len() as u64,
        sha256: digest(payload),
    });
    manifest.bundle_sha256 = bundle_digest(&manifest.files);
    let retained = (
        "linux-aarch64-fixture.json",
        b"exact retained fixture bytes".as_slice(),
    );
    let release = install_immutable_release(&bundle, &state, &manifest, Some(retained)).unwrap();
    assert_eq!(fs::read(release.join(PRODUCT)).unwrap(), payload);
    assert_eq!(fs::read(release.join(retained.0)).unwrap(), retained.1);
    assert_eq!(
        fs::metadata(release.join(PRODUCT))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        install_immutable_release(&bundle, &state, &manifest, Some(retained)).unwrap(),
        release
    );
    // Exact bytes at a substituted symlink cannot inherit regular-file custody.
    let foreign = root.join("foreign");
    fs::write(&foreign, payload).unwrap();
    fs::set_permissions(&foreign, fs::Permissions::from_mode(0o600)).unwrap();
    fs::remove_file(release.join(PRODUCT)).unwrap();
    std::os::unix::fs::symlink(&foreign, release.join(PRODUCT)).unwrap();
    assert!(
        install_immutable_release(&bundle, &state, &manifest, Some(retained))
            .unwrap_err()
            .contains("not regular")
    );
    assert_eq!(
        fs::metadata(&foreign).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!state.join(SELECTOR).exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_stale_executable_path_and_changed_executing_bytes_refuse() {
    let root = state();
    let old = installation(&root, "a");
    let selected = installation(&root, "b");
    let actual_process = std::env::current_exe().unwrap();
    assert!(compare_executable(&selected, &actual_process).is_err());
    let mut actual_selection = selected.clone();
    actual_selection.product_executable = actual_process.display().to_string();
    compare_executable(&actual_selection, &actual_process).unwrap();
    let current = Path::new(&selected.product_executable);
    // The fixture files have identical bytes but the old path cannot represent
    // the selected immutable release (e.g. a stale systemd ExecStart).
    assert!(compare_executable(&selected, Path::new(&old.product_executable)).is_err());
    compare_executable(&selected, current).unwrap();
    let bytes = fs::read(current).unwrap();
    let mut manifest = requested(&selected);
    manifest.files.push(ReleaseFile {
        path: PRODUCT.into(),
        bytes: bytes.len() as u64,
        sha256: digest(&bytes),
    });
    verify_running_image(&manifest, current).unwrap();
    fs::write(current, b"substituted executing bytes").unwrap();
    assert!(verify_running_image(&manifest, current).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn loader_success_with_diagnostics_or_oversize_is_not_accepted() {
    use std::io::Read;
    assert!(loader_diagnostics_clean(
        b"libc.so.6 => /lib/libc.so.6",
        b""
    ));
    assert!(!loader_diagnostics_clean(b"libc.so.6 => not found", b""));
    assert!(!loader_diagnostics_clean(
        b"resolved",
        b"weak version warning"
    ));
    assert_eq!(
        read_loader_diagnostic(b"bounded".as_slice()).unwrap(),
        b"bounded"
    );
    assert!(read_loader_diagnostic(std::io::repeat(0).take(MAX_LOADER_DIAGNOSTIC + 1)).is_err());
}
