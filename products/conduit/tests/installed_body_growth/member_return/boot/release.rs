//! Two real independent owners, one installed Linux member. Only test-owned
//! selectors, kernels, processes, and files are used. No board qualification.
use super::*;

fn birth(state: &Path, name: &str) {
    let input=format!("focus creche.name\nedit value {name}\nactivate\nfocus creche.plot.1\nedit value true\nactivate\nreview\nfocus creche.birth\nactivate\nread all\nquit\n");
    let out = product_with_stdin(
        &["body", "birth", "--screen-free", "--state-dir", path(state)],
        input.as_bytes(),
    );
    assert_success(&out, "independent Birth");
    assert!(String::from_utf8_lossy(&out.stdout).contains("Body retained by this installed Host:"));
}

fn invitation(state: &Path) -> Vec<u8> {
    let out = product(&[
        "body",
        "invite",
        "--state-dir",
        path(state),
        "--ttl-seconds",
        "300",
    ]);
    assert_success(&out, "independent invitation");
    out.stdout
}
fn accept(member: &Path, inv: &[u8]) -> Output {
    product_with_stdin(
        &[
            "body",
            "accept",
            "-",
            "--state-dir",
            path(member),
            "--authorize-join",
        ],
        inv,
    )
}
fn complete(member: &Path, receipt: &Path) -> Output {
    product(&[
        "body",
        "complete-join",
        path(receipt),
        "--state-dir",
        path(member),
        "--authorize-membership",
    ])
}
fn refused(out: &Output) {
    assert!(
        !out.status.success() && out.stdout.is_empty(),
        "expected refusal without a proof or claim"
    )
}
fn credential(inv: &[u8]) -> String {
    let original: conduit_body::PortableInvitation = serde_json::from_slice(inv).unwrap();
    digest(
        &conduit_body::SpawnInvitationSecret::from_csprng_bytes(original.secret)
            .unwrap()
            .verifying_key(),
    )
}
fn admission(owner: &Path, member: &Path, request: &[u8], receipt: &Path) {
    let out = product_with_stdin(
        &[
            "body",
            "admit",
            "-",
            "--state-dir",
            path(owner),
            "--authorize-admission",
        ],
        request,
    );
    assert_success(&out, "consume winning Join proof");
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["membership_admitted"], true);
    assert_eq!(value["plan_created"], false);
    assert_eq!(value["play_created"], false);
    fs::write(receipt, &out.stdout).unwrap();
    assert_success(&complete(member, receipt), "retain membership");
}
fn biography(state: &Path) -> BodyBiographyEvidence {
    let bytes = fs::read(state.join("body/biography.json")).unwrap();
    let evidence: BodyBiographyEvidence = serde_json::from_slice(&bytes).unwrap();
    evidence.validate().unwrap();
    evidence
}

#[test]
#[ignore = "requires a release-profile product under the hosted installer file bound"]
fn independent_bodies_exclusive_join_revoke_recover_then_join() {
    let image = Path::new(env!("CARGO_BIN_EXE_conduit"));
    let root = unique_root();
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let clean = Private(root);
    let root = &clean.0;
    let member = root.join("member");
    let member_exe = install_bundle(image, &member, 1);
    let first = boot(&member, &member_exe, None);
    let mut owners = ["North", "South"].map(|name| {
        let state = root.join(name);
        let exe = install_bundle(image, &state, 1);
        let child = boot(&state, &exe, None);
        birth(&state, name);
        let inv = invitation(&state);
        (state, exe, child, inv)
    });
    assert_ne!(
        biography(&owners[0].0).body_id,
        biography(&owners[1].0).body_id
    );
    // The loser cannot obtain even a signed request until explicit handover.
    let mut requests = thread::scope(|s| {
        let a = s.spawn(|| accept(&member, &owners[0].3));
        let b = s.spawn(|| accept(&member, &owners[1].3));
        [a.join().unwrap(), b.join().unwrap()]
    });
    if !requests[0].status.success() {
        owners.swap(0, 1);
        requests.swap(0, 1)
    }
    let [(original, exe, mut supervisor, used), (other, _exe, _supervisor, waiting)] = owners;
    assert_success(&requests[0], "one exclusive claim");
    refused(&requests[1]);
    let pending = member.join("body/pending-join.json");
    let saved = fs::read(&pending).unwrap();
    refused(&accept(&member, &waiting));
    assert_eq!(fs::read(&pending).unwrap(), saved);
    let old = root.join("old-receipt.json");
    admission(&original, &member, &requests[0].stdout, &old);
    let prior = status(&member);
    let reviewed = confirm(&original, &prior, &credential(&used));
    let old_selector = fs::read(member.join("installation.json")).unwrap();
    let old_key = digest(&fs::read(member.join("body/member-continuity-key.json")).unwrap());
    let other_body = biography(&other);
    let other_id = other_body.body_id.as_str();
    let delayed = invitation(&original);
    refused(&accept(&member, &waiting));
    assert_eq!(other_body, biography(&other));
    assert!(!pending.exists());
    let review = root.join("release-review.json");
    fs::write(&review, serde_json::to_vec(&reviewed).unwrap()).unwrap();
    let release = |approved: bool, resume: bool, target: &str| {
        let mut args = vec![
            "host",
            "service",
            "release-member",
            "--state-dir",
            path(&member),
            "--owner-state-dir",
            path(&original),
            "--owner-review",
            path(&review),
            "--next-owner-state-dir",
            path(&other),
            "--next-body",
            target,
            "--confirm-restarts-fenced",
            "--authorize-revoke",
        ];
        if approved {
            args.push("--authorize-release")
        }
        if resume {
            args.push("--resume")
        }
        product(&args)
    };
    refused(&release(true, false, other_id));
    stop::supervised(first, &member, &original, &reviewed);
    let before = biography(&original);
    refused(&release(false, false, other_id));
    refused(&release(true, false, "body/foreign"));
    refused(&release(true, true, other_id));
    assert_eq!(before, biography(&original));
    assert_eq!(
        fs::read(member.join("installation.json")).unwrap(),
        old_selector
    );
    eprintln!("two independent Births, one winning pending claim, denied live and unapproved handover without mutation");

    // Force a real write error after the durable owner WAL, before publication.
    let conflict = original.join("body/biography.tmp");
    fs::create_dir(&conflict).unwrap();
    let interrupted = release(true, false, other_id);
    assert_failure_contains(&interrupted, "directory", "owner publication fault");
    let deadline = Instant::now() + Duration::from_secs(5);
    while supervisor.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10))
    }
    assert!(original.join("body/owner-transaction.json").is_file());
    assert!(member.join("member-release-pending.json").is_file());
    assert_eq!(
        fs::read(member.join("installation.json")).unwrap(),
        old_selector
    );
    assert_eq!(before, biography(&original));
    assert_failure_contains(
        &product(&[
            "host",
            "service",
            "status",
            "--state-dir",
            path(&member),
            "--json",
        ]),
        "release pending",
        "member fenced",
    );
    fs::remove_dir(conflict).unwrap();
    let _reopened = boot(&original, &exe, None);
    let revoked = biography(&original);
    let part = revoked
        .membership
        .parts
        .iter()
        .find(|p| p.part_id.as_str() == prior["part_id"].as_str().unwrap())
        .unwrap();
    assert_eq!(part.state, conduit_body::MembershipState::Revoked);
    assert!(part.current.is_none());
    reject(&original, &prior, "retired credential");
    refused(&release(true, true, "body/stale"));
    // A power cut may leave a prefix in the dedicated release stage.
    use std::os::unix::fs::OpenOptionsExt;
    let mut stage = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(member.join("member-release-selector.tmp"))
        .unwrap();
    stage.write_all(b"{").unwrap();
    drop(stage);
    assert_success(
        &release(true, true, other_id),
        "finish exact recovered release",
    );
    assert_eq!(biography(&original), revoked);
    assert_eq!(
        digest(&fs::read(member.join("retired-member/member-continuity-key.json")).unwrap()),
        old_key
    );
    assert!(!member.join("body").exists());
    refused(&release(true, true, other_id));
    eprintln!("owner stopped on unknown, replayed durable revocation on reopen, explicit exact member recovery, old Part retained revoked");

    let reserved = fs::read(member.join("installation.json")).unwrap();
    assert_failure_contains(
        &product(&[
            "host",
            "service",
            "configure",
            "--state-dir",
            path(&member),
            "--clear",
        ]),
        "reserved Join",
        "configuration cannot replace reservation",
    );
    assert_eq!(
        fs::read(member.join("installation.json")).unwrap(),
        reserved
    );
    let next = boot(&member, &member_exe, Some(&prior["boot_id"]));
    refused(&accept(&member, &used));
    refused(&accept(&member, &delayed));
    refused(&complete(&member, &old));
    assert!(!pending.exists());
    let mut substituted: Value = serde_json::from_slice(&waiting).unwrap();
    substituted["secret"][0] = json!(substituted["secret"][0].as_u64().unwrap() ^ 1);
    refused(&accept(&member, &serde_json::to_vec(&substituted).unwrap()));
    assert!(!pending.exists());
    let req = accept(&member, &waiting);
    assert_success(&req, "authorized destination only");
    refused(&complete(&member, &old));
    admission(&other, &member, &req.stdout, &root.join("new-receipt.json"));
    let after = status(&member);
    assert_eq!(after["host_id"], prior["host_id"]);
    assert_ne!(after["boot_id"], prior["boot_id"]);
    assert_eq!(after["body_id"], other_id);
    assert_ne!(
        after["membership_credential_sha256"],
        prior["membership_credential_sha256"]
    );
    let current = confirm(&other, &after, &credential(&waiting));
    assert_ne!(current["member_key_sha256"], reviewed["member_key_sha256"]);
    reject(&original, &after, "foreign Body");
    assert_eq!(biography(&original), revoked);
    assert_eq!(after, status(&member));
    stop::lost_reply(next, &member, &reviewed, &current);
    eprintln!("same Host, fresh Boot and credential, new Body, no old invitation or receipt replay, no Play");
}
