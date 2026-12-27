//! This test owns the foreground child and is its only supervisor. Real
//! deployments must independently fence service-manager activation too.
use super::*;
use std::os::unix::net::UnixStream;

fn command(state: &Path, review: &Value, pid: u32, authorized: bool) -> Output {
    let file = state.parent().unwrap().join("review.json");
    fs::write(&file, serde_json::to_vec(review).unwrap()).unwrap();
    let pid = pid.to_string();
    let mut args = vec![
        "host",
        "service",
        "stop-member",
        "--state-dir",
        path(state),
        "--owner-review",
        path(&file),
        "--process-id",
        &pid,
        "--confirm-restarts-fenced",
    ];
    if authorized {
        args.push("--authorize-stop");
    }
    product(&args)
}

fn refused(response: Output) {
    assert!(!response.status.success() && response.stdout.is_empty());
}

fn reaped(mut child: RunningHost, state: &Path, selector: &[u8]) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(result) = child.0.try_wait().unwrap() {
            assert!(result.success(), "service did not exit cleanly: {result}");
            break;
        }
        assert!(Instant::now() < end, "accepted retirement did not finish");
        thread::sleep(Duration::from_millis(20));
    }
    let host_lock = fs::File::open(state.join("host-owner.lock")).unwrap();
    let body_lock = fs::File::open(state.join("body-owner.lock")).unwrap();
    host_lock.try_lock().unwrap();
    body_lock.try_lock().unwrap();
    assert_eq!(fs::read(state.join("installation.json")).unwrap(), selector);
    assert_eq!(
        fs::symlink_metadata(state.join("runtime.json"))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::NotFound
    );
    assert_eq!(status(state)["presence"], "admitted-offline");
    eprintln!(
        "child reaped successfully, locks available, marker absent, identical installed membership"
    );
}

pub(super) fn supervised(child: RunningHost, state: &Path, owner: &Path, review: &Value) {
    let pid = child.0.id();
    let selector = fs::read(state.join("installation.json")).unwrap();
    let marker = fs::read(state.join("runtime.json")).unwrap();
    refused(command(state, review, pid, false));
    refused(command(state, review, pid + 1, true));
    refused(command(owner, review, pid, true));
    for field in [
        "host_id",
        "part_id",
        "body_id",
        "admitted_boot_id",
        "admitted_offer_generation",
        "member_key_sha256",
        "credential_sha256",
    ] {
        let mut changed = review.clone();
        changed[field] = match field {
            "admitted_offer_generation" => json!(review[field].as_u64().unwrap() + 1),
            "member_key_sha256" | "credential_sha256" => json!(digest(b"other member")),
            _ => json!("foreign/identity"),
        };
        refused(command(state, &changed, pid, true));
    }
    // Only inject test-owned negative inputs in the disposable process root.
    for pending in [
        "body/pending-join.json",
        "body/owner-transaction.json",
        "body/admission-transaction.json",
        "remote-cancellation.signal.pending",
        "arm64-install-pending.json",
        "body/recording-generation.json",
        "remote-cancellation.signal",
    ] {
        let p = state.join(pending);
        fs::File::create_new(&p)
            .unwrap()
            .write_all(b"uncertain")
            .unwrap();
        refused(command(state, review, pid, true));
        assert_eq!(fs::read(&p).unwrap(), b"uncertain");
        fs::remove_file(p).unwrap();
    }
    let fake = state.parent().unwrap().join("wrong-member-token");
    fs::create_dir(&fake).unwrap();
    fs::write(fake.join("control.token"), [1_u8; 32]).unwrap();
    std::os::unix::fs::symlink(state.join("control.sock"), fake.join("control.sock")).unwrap();
    assert_failure_contains(
        &command(&fake, review, pid, true),
        "unauthorized",
        "wrong member token",
    );
    assert_eq!(marker, fs::read(state.join("runtime.json")).unwrap());
    assert_eq!(status(state)["presence"], "current");
    let response = command(state, review, pid, true);
    assert_success(&response, "stop original joined Boot");
    assert!(String::from_utf8_lossy(&response.stdout).contains("Stop accepted"));
    reaped(child, state, &selector);
    refused(command(state, review, pid, true));
}

pub(super) fn lost_reply(child: RunningHost, state: &Path, previous: &Value, current: &Value) {
    let selector = fs::read(state.join("installation.json")).unwrap();
    let pid = child.0.id();
    refused(command(state, previous, pid, true));
    assert_eq!(status(state)["presence"], "current");
    // Drop the local reply after a complete authenticated request. The
    // supervisor must still observe exact retirement without another attempt.
    let mut stream = UnixStream::connect(state.join("control.sock")).unwrap();
    let frame = json!({"kind":"stop-member","protocol":1,
        "token":fs::read(state.join("control.token")).unwrap(),
        "command":{"review":current,"process_id":pid,"authorize_stop":true,"confirm_restarts_fenced":true}});
    stream
        .write_all(&serde_json::to_vec(&frame).unwrap())
        .unwrap();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    drop(stream);
    reaped(child, state, &selector);
}
