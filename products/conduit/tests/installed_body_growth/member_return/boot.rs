//! Process Boot and Return on this machine, never ARM activation evidence.
use super::*;
#[path = "boot/stop.rs"]
mod stop;
use std::os::unix::fs::DirBuilderExt;

struct Private(PathBuf);
impl Drop for Private {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn current_owner_confirms_original_key_across_process_return() {
    // Same real service, admission and key custody. Synthetic installation only.
    exercise(None);
}

#[test]
#[ignore = "requires a release-profile product under the hosted installer file bound"]
fn installed_release_replacement_preserves_the_original_member_across_return() {
    exercise(Some(Path::new(env!("CARGO_BIN_EXE_conduit"))));
}

fn exercise(product_image: Option<&Path>) {
    let root = unique_root();
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let cleanup = Private(root);
    let root = &cleanup.0;
    let owner = root.join("owner");
    let member = root.join("member");
    let install = |state: &Path, version: u8| match product_image {
        Some(image) => install_bundle(image, state, version),
        None => {
            fs::create_dir(state).unwrap();
            seed_installation(state, false);
            PathBuf::from(env!("CARGO_BIN_EXE_conduit"))
        }
    };
    let owner_exe = install(&owner, 1);
    let original = install(&member, 1);
    let _owner = boot(&owner, &owner_exe, None);
    let joining = boot(&member, &original, None);
    let birth=product_with_stdin(&["body","birth","--screen-free","--state-dir",path(&owner)],
        b"focus creche.name\nedit value Return\nactivate\nfocus creche.plot.1\nedit value true\nactivate\nreview\nfocus creche.birth\nactivate\nread all\nquit\n");
    assert_success(&birth, "original local Birth");
    assert!(
        String::from_utf8_lossy(&birth.stdout).contains("Body retained by this installed Host:")
    );
    let expected = join(root, &owner, &member);
    let credential = member.join("body/membership-credential.json");
    let prior = status(&member);
    let initial = confirm(&owner, &prior, &expected);
    assert_eq!(
        initial["credential_sha256"],
        digest(&fs::read(&credential).unwrap())
    );
    negatives(root, &owner, &member, &prior);
    assert_eq!(confirm(&owner, &prior, &expected), initial);

    if product_image.is_some() {
        stop::supervised(joining, &member, &owner, &initial);
    } else {
        // Seeded selectors do not establish executable or unit custody.
        drop(joining);
    }
    let offline = status(&member);
    assert_eq!(offline["presence"], "admitted-offline");
    assert_eq!(confirm(&owner, &offline, &expected), initial);
    let selected = if product_image.is_some() {
        let next = install(&member, 2);
        assert_ne!(next, original);
        assert_eq!(status(&member), offline);
        next
    } else {
        original
    };
    let next_process = boot(&member, &selected, Some(&prior["boot_id"]));
    let pending = status(&member);
    assert_ne!(pending["boot_id"], prior["boot_id"]);
    assert_eq!(
        pending["membership_credential_sha256"],
        prior["membership_credential_sha256"]
    );
    reject(&owner, &pending, "unadmitted new Boot");
    leave(&owner, &credential);
    reject(&owner, &prior, "withdrawn member");
    reject(&owner, &offline, "withdrawn offline credential");
    let returned = return_member(root, &owner, &member, &credential);
    let current = status(&member);
    for field in ["body_id", "part_id", "host_id"] {
        assert_eq!(returned[field], prior[field]);
        assert_eq!(current[field], prior[field]);
    }
    assert_eq!(current["boot_id"], pending["boot_id"]);
    assert_eq!(returned["boot_id"], current["boot_id"]);
    assert_ne!(
        current["membership_credential_sha256"],
        prior["membership_credential_sha256"]
    );
    let after = confirm(&owner, &current, &expected);
    assert!(
        after["membership_revision"].as_u64().unwrap()
            > initial["membership_revision"].as_u64().unwrap()
    );
    reject(&owner, &prior, "stale boot and receipt");
    reject(&owner, &offline, "superseded credential without Boot claim");
    assert_eq!(confirm(&owner, &current, &expected), after);
    assert_eq!(status(&member), current);
    if product_image.is_some() {
        stop::lost_reply(next_process, &member, &initial, &after);
    }
    eprintln!("actual installed selector={} Body/Part/Host unchanged, new Boot, new credential, exact retained key fingerprint, owner revisions {} -> {}, no Play",product_image.is_some(),initial["membership_revision"],after["membership_revision"]);
}

fn status(state: &Path) -> Value {
    let output = product(&["body", "status", "--state-dir", path(state), "--json"]);
    assert_success(&output, "inspect actual installed membership");
    let status: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(status["membership"], "admitted");
    assert_eq!(status["plan_created"], false);
    assert_eq!(status["play_created"], false);
    status
}

fn review(state: &Path, status: &Value) -> Output {
    let file = state.parent().unwrap().join("status.json");
    fs::write(&file, serde_json::to_vec(status).unwrap()).unwrap();
    product(&[
        "host",
        "service",
        "review-member",
        "--state-dir",
        path(state),
        "--member-status",
        path(&file),
    ])
}

fn confirm(owner: &Path, status: &Value, expected: &str) -> Value {
    let output = review(owner, status);
    assert_success(&output, "authenticated owner review");
    let reviewed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reviewed.as_object().unwrap().len(), 9);
    assert_eq!(
        reviewed["schema"],
        "conduit.install/current-member-review@1"
    );
    for field in ["body_id", "part_id", "host_id"] {
        assert_eq!(reviewed[field], status[field]);
    }
    if status["presence"] == "current" {
        assert_eq!(reviewed["admitted_boot_id"], status["boot_id"]);
        assert_eq!(
            reviewed["admitted_offer_generation"],
            status["offer_generation"]
        );
    }
    assert_eq!(reviewed["member_key_sha256"], expected);
    assert_eq!(
        reviewed["credential_sha256"],
        status["membership_credential_sha256"]
    );
    reviewed
}

fn reject(state: &Path, status: &Value, why: &str) {
    let output = review(state, status);
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "unexpected review for {why}"
    );
}

fn negatives(root: &Path, owner: &Path, member: &Path, prior: &Value) {
    reject(member, prior, "member is not the owner");
    for field in [
        "body_id",
        "host_id",
        "part_id",
        "boot_id",
        "membership_credential_sha256",
        "offer_generation",
    ] {
        let mut foreign = prior.clone();
        foreign[field] = match field {
            "offer_generation" => json!(prior[field].as_u64().unwrap() + 1),
            "membership_credential_sha256" => json!(digest(b"foreign")),
            _ => json!("foreign/identity"),
        };
        reject(owner, &foreign, field);
    }
    let impostor = root.join("impostor");
    fs::create_dir(&impostor).unwrap();
    fs::write(impostor.join("control.token"), [9u8; 32]).unwrap();
    std::os::unix::fs::symlink(owner.join("control.sock"), impostor.join("control.sock")).unwrap();
    let refused = review(&impostor, prior);
    assert_failure_contains(&refused, "unauthorized", "wrong owner token");
    assert!(refused.stdout.is_empty());
}

// Change one included file to select a new immutable directory. Both releases
// run identical real product bytes. This tests installation, not version skew.
fn install_bundle(image: &Path, state: &Path, version: u8) -> PathBuf {
    let bundle = state.with_extension(format!("bundle-{version}"));
    fs::create_dir(&bundle).unwrap();
    let name = "conduit-linux-x86_64";
    let bytes = fs::copy(image, bundle.join(name)).unwrap();
    let sha = digest(&fs::read(image).unwrap());
    fs::write(bundle.join("revision"), [version]).unwrap();
    let note = digest(&[version]);
    let identity = digest(
        format!("conduit.release/host-bundle-content@1\0{name}\0{sha}\nrevision\0{note}\n")
            .as_bytes(),
    );
    let manifest = bundle.join("release.json");
    fs::write(&manifest,serde_json::to_vec(&json!({
        "schema":"conduit.release/host-bundle@1","target_id":"std/x86_64/computer",
        "make_package_id":"hosted-native@1","output":"native-bundle",
        "builder_adapter":"return-fixture/build@1","deployment_adapter":"return-fixture/install@1",
        "source_identity":"return-fixture/actual-product","bundle_sha256":identity,
        "files":[{"path":name,"bytes":bytes,"sha256":sha},{"path":"revision","bytes":1,"sha256":note}]
    })).unwrap()).unwrap();
    let output = product(&[
        "host",
        "service",
        "install",
        path(&manifest),
        "--state-dir",
        path(state),
        "--no-start",
    ]);
    assert_success(&output, "stopped no-start install");
    let selector: Value =
        serde_json::from_slice(&fs::read(state.join("installation.json")).unwrap()).unwrap();
    let selected = state.join("releases").join(&identity[7..]).join(name);
    assert_eq!(selector["product_executable"], path(&selected));
    assert_eq!(selector["release_bundle_sha256"], identity);
    assert_eq!(digest(&fs::read(&selected).unwrap()), sha);
    selected
}

#[path = "boot/release.rs"]
mod release;
