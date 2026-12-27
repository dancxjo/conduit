//! Actual filesystem, admission and Core Return; fixture files never run.
//! The board, reviewed destination ABI and loader require native qualification.
use super::*;
use serde_json::json;

const MACHINE: &str = "raspberry-pi-3-model-b-plus-rev-1.3";
fn release(state: &Path, id: u8) -> (Vec<u8>, ReleaseManifest) {
    let mut image = [0; 64];
    image[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    image[16] = 2;
    image[18] = 183;
    image[63] = id;
    let files = vec![ReleaseFile {
        path: PRODUCT.into(),
        bytes: 64,
        sha256: digest(&image),
    }];
    let bundle = bundle_digest(&files);
    let bytes = serde_json::to_vec_pretty(&json!({
        "schema":RELEASE_SCHEMA,"target_id":format!("std/aarch64/{MACHINE}"),
        "source_identity":format!("{id:040x}"),"bundle_sha256":bundle,
        "make_package_id":"conduit-host-raspberry-pi@1","output":"native-bundle",
        "builder_adapter":"conduit-host-raspberry-pi/build-raspios-native@1",
        "deployment_adapter":"conduit-host-raspberry-pi/install-raspios-package@1",
        "files":files
    }))
    .unwrap();
    let root = state.join("releases").join(&bundle[7..]);
    fs::create_dir(&root).unwrap();
    fs::write(root.join(PRODUCT), image).unwrap();
    make_executable(&root.join(PRODUCT)).unwrap();
    let manifest = serde_json::from_slice(&bytes).unwrap();
    (bytes, manifest)
}

pub(super) fn setup(state: &Path, key: [u8; 32]) -> (MemberMigration, ReleaseManifest) {
    let (bytes, old) = release(state, 1);
    let (new, next) = release(state, 2);
    let original = read_installation(&state.join(SELECTOR)).unwrap();
    let legacy = replacement(state, original.clone(), &old).unwrap();
    commit(state, &legacy, Some(&original)).unwrap();
    let binding = legacy.joined_body_state.unwrap();
    let review = serde_json::to_vec(&json!({
        "schema":"conduit.install/arm64-member-migration@1",
        "target_id":old.target_id,"legacy_manifest_sha256":digest(&bytes),
        "manifest_sha256":digest(&new),"member_key_sha256":digest(&key),
        "host_id":legacy.host_id,"part_id":binding.part_id,"body_id":binding.body_id,
        "credential_sha256":binding.credential_sha256,
        "selector_sha256":digest(&fs::read(state.join(SELECTOR)).unwrap()),
        "unit_sha256":digest(&fs::read(state.join(UNIT)).unwrap())
    }))
    .unwrap();
    let options = MemberMigration {
        manifest: state.join("destination.json"),
        state_dir: state.into(),
        legacy_manifest: state.join("legacy.json"),
        review: state.join("review.json"),
        review_sha256: digest(&review),
        authorize_stopped_migration: true,
        recover_interrupted: false,
    };
    fs::write(&options.review, review).unwrap();
    fs::write(&options.legacy_manifest, bytes).unwrap();
    fs::write(&options.manifest, new).unwrap();
    (options, next)
}

#[test]
fn stopped_transition_keeps_admitted_key_for_independent_fresh_boot_return() {
    let (f, mut manager, mut members, current, challenge) = membership::returning_fixture(true);
    f.finish_member_setup();
    let (options, next) = setup(&f.root, f.verifying_key());
    let review = Review::open(&options).unwrap();
    let state = &f.root;
    let files = [
        "body/member-continuity-key.json",
        "body/membership-credential.json",
        "control.token",
    ];
    let snapshot = || files.map(|p| digest(&fs::read(state.join(p)).unwrap()));
    let saved = snapshot();
    {
        let _locks = locked(state).unwrap();
        let (before, legacy) = checked_predecessor(&options, &review).unwrap();
        let ordinary = Reviewed {
            manifest_name: format!("linux-aarch64-{MACHINE}.json"),
        };
        assert!(ordinary.predecessor(state, &legacy).is_err());
        let new = replacement(state, legacy, &next).unwrap();
        transaction::select(&options, before, Pair::destination(state, &new).unwrap()).unwrap();
        assert!(checked_predecessor(&options, &review).is_err());
    }
    let installed = read_installation(&state.join(SELECTOR)).unwrap();
    assert_eq!(installed.release_bundle_sha256, next.bundle_sha256);
    let credential = membership::load_joined_credential(state, &installed).unwrap();
    assert_eq!(credential, f.receipt.credential);
    assert!(saved == snapshot());
    assert!(!state.join("runtime.json").exists());
    let proof =
        membership::sign_return_challenge(state, &credential, &current, &challenge, 11).unwrap();
    let returned = manager
        .complete_return(&mut members, &current, &proof, 12, "return".into())
        .unwrap();
    assert_eq!(returned.host_id, credential.host_id);
    assert_eq!(returned.body_id, credential.body_id);
    assert_eq!(returned.part_id, credential.part_id);
    assert_ne!(returned.boot_id, credential.boot_id);
    assert!(manager
        .complete_return(&mut members, &current, &proof, 13, "replay".into())
        .is_err());
    membership::retain_returned_membership(state, &credential, &returned, &current).unwrap();
    assert_eq!(
        membership::load_joined_credential(
            state,
            &read_installation(&state.join(SELECTOR)).unwrap()
        )
        .unwrap(),
        returned
    );
    assert!(saved == snapshot());
}

#[test]
fn no_adoption_by_missing_review_substitution_or_reassignment() {
    let f = membership::producer_fixture();
    membership::complete_fixture_join(&f).unwrap();
    let (mut options, _) = setup(&f.root, f.verifying_key());
    let selector = fs::read(f.root.join(SELECTOR)).unwrap();
    options.authorize_stopped_migration = false;
    assert!(Review::open(&options).is_err());
    options.authorize_stopped_migration = true;
    let review = Review::open(&options).unwrap();
    #[cfg(not(target_arch = "aarch64"))]
    assert!(migrate(MemberMigration {
        manifest: options.manifest.clone(),
        state_dir: options.state_dir.clone(),
        legacy_manifest: options.legacy_manifest.clone(),
        review: options.review.clone(),
        review_sha256: options.review_sha256.clone(),
        authorize_stopped_migration: true,
        recover_interrupted: false,
    })
    .unwrap_err()
    .contains("actual ARM64 board"));
    options.review_sha256 = digest(b"foreign");
    assert!(Review::open(&options).is_err());
    options.review_sha256 = digest(&fs::read(&options.review).unwrap());
    let (_, legacy) = checked_predecessor(&options, &review).unwrap();
    for field in [
        "body_id",
        "part_id",
        "host_id",
        "member_key_sha256",
        "credential_sha256",
        "selector_sha256",
        "unit_sha256",
        "target_id",
    ] {
        let mut altered: serde_json::Value =
            serde_json::from_slice(&fs::read(&options.review).unwrap()).unwrap();
        altered[field] = if field == "member_key_sha256" {
            json!(digest(&[8u8; 32]))
        } else {
            json!("wrong")
        };
        assert!(
            checked_predecessor(&options, &serde_json::from_value(altered).unwrap()).is_err(),
            "{field}"
        );
    }
    let mut owner = legacy.clone();
    owner.body_state = Some(BodyBinding {
        body_id: review.body_id.clone(),
        biography_sha256: digest(b"x"),
        biography_path: "unrelated".into(),
    });
    assert!(review.member(&f.root, &owner).is_err());
    let path = Path::new(&legacy.product_executable);
    let original = fs::read(path).unwrap();
    fs::write(path, [0; 64]).unwrap();
    assert!(checked_predecessor(&options, &review).is_err());
    fs::write(path, original).unwrap();
    let link = f.root.join("link");
    fs::hard_link(path, &link).unwrap();
    assert!(checked_predecessor(&options, &review).is_err());
    fs::remove_file(link).unwrap();
    fs::remove_file(&options.legacy_manifest).unwrap();
    assert!(checked_predecessor(&options, &review).is_err());
    assert_eq!(fs::read(f.root.join(SELECTOR)).unwrap(), selector);
    require_no_pending(&f.root).unwrap();
}

#[test]
fn concurrent_owners_runtime_and_missing_control_custody_refuse() {
    let f = membership::producer_fixture();
    let state = &f.root;
    for held in [owner_lock::acquire, owner_lock::body] {
        let _lock = held(state).unwrap();
        assert!(locked(state).is_err());
    }
    let runtime = state.join("runtime.json");
    fs::write(&runtime, b"unknown").unwrap();
    assert!(locked(state).is_err());
    fs::remove_file(runtime).unwrap();
    let token = state.join("control.token");
    fs::remove_file(&token).unwrap();
    assert!(locked(state).is_err());
    assert!(!token.exists());
}

/// Supplemental on-disk check. Never execute or ask an x86 loader to inspect
/// the ARM image. Normal tests need no network access or published archive.
#[test]
#[ignore = "requires the independently authenticated hosted-linux-arm64 install-bundle under target/arm64-migration-proof"]
fn published_profiles_stage_exact_bytes_and_reject_changed_retention() {
    let bundle = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/arm64-migration-proof/install-bundle");
    for machine in [MACHINE, "raspberry-pi-5-model-b-rev-1.1-8gb"] {
        let f = membership::producer_fixture();
        membership::complete_fixture_join(&f).unwrap();
        let (mut options, _) = setup(&f.root, f.verifying_key());
        let reviewed = Reviewed {
            manifest_name: format!("linux-aarch64-{machine}.json"),
        };
        options.manifest = bundle.join(reviewed.manifest_name());
        let bytes = bounded_read(&options.manifest, 256 * 1024).unwrap();
        let actual: ReleaseManifest = serde_json::from_slice(&bytes).unwrap();
        validate_manifest(&actual).unwrap();
        let target = format!("std/aarch64/{machine}");
        for file in &actual.files {
            verify_release_file(&bundle, file).unwrap();
        }
        validate_basis(&bundle, &actual, &target, machine).unwrap();
        assert!(validate_basis(&bundle, &actual, "std/aarch64/foreign", machine).is_err());
        let _locks = locked(&f.root).unwrap();
        let original = fs::read(f.root.join(SELECTOR)).unwrap();
        stage(&options, &reviewed, &actual, &bytes).unwrap();
        let root = f.root.join("releases").join(&actual.bundle_sha256[7..]);
        verify_installed_release(&root, &actual.files).unwrap();
        validate_basis(&root, &actual, &target, machine).unwrap();
        options.recover_interrupted = true;
        stage(&options, &reviewed, &actual, &bytes).unwrap();
        let mut edited = bytes.clone();
        edited.push(b' ');
        fs::write(root.join(reviewed.manifest_name()), edited).unwrap();
        assert!(stage(&options, &reviewed, &actual, &bytes).is_err());
        assert_eq!(fs::read(f.root.join(SELECTOR)).unwrap(), original);
        require_no_pending(&f.root).unwrap();
        eprintln!(
            "portable release staging {target} {} {} files={}",
            actual.source_identity,
            actual.bundle_sha256,
            actual.files.len()
        );
    }
}
