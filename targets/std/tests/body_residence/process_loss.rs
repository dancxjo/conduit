//! Abrupt writer loss during candidate I/O and after committed Current.
//! The parent retains only the previous Body. This does not simulate power loss.
use super::*;
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest, StatePrecondition},
    BodyExecutionResidence, ExternalForeDelivery, RunControl,
};
use std::{path::PathBuf, process::Command};

const LOST: i32 = 73;

struct ExitOnSuccessor {
    expected: std::array::IntoIter<Vec<u8>, 2>,
}

impl BodyForeOutputAdapter for ExitOnSuccessor {
    fn deliver(&mut self, value: &ExternalForeDelivery) -> Result<(), String> {
        assert_eq!(value.front_port_id.as_str(), "current");
        assert_eq!(value.track, conduit_core::ConnectionTrack::Payload);
        assert_eq!(value.bytes.as_ref(), self.expected.next().unwrap());
        if self.expected.len() == 0 {
            // Skip Rust destructors while the Play is still running.
            std::process::exit(LOST);
        }
        Ok(())
    }
}

#[test]
#[ignore = "invoked in a disposable child by committed_successor_survives_writer_loss"]
fn publish_and_exit() {
    let root = PathBuf::from(std::env::var_os("CONDUIT_LOSS_FIXTURE").unwrap());
    let previous = serde_json::from_slice(&std::fs::read(root.join("body.json")).unwrap()).unwrap();
    let limit = std::env::var("CONDUIT_TORN_STATE_LIMIT").ok();
    let (boot, version, sequence) = if limit.is_some() {
        ("boot/torn", 4, 2)
    } else {
        ("boot/interrupted", 2, 3)
    };
    let (mut host, selected, session, compiled) =
        qualification::prepare(&root, boot, version, Some(previous), sequence);
    if let Some(limit) = limit {
        let limit = limit.parse().unwrap();
        let bounds = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        // SAFETY: disposable Linux child only. The initialized limit lives
        // through setrlimit. Restore default termination for a short write.
        unsafe {
            assert_ne!(libc::signal(libc::SIGXFSZ, libc::SIG_DFL), libc::SIG_ERR);
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &bounds), 0);
        }
    }
    let old = execution::expected(&compiled, Some(&residence::reference(1)));
    let next = execution::expected(&compiled, Some(selected.reference()));
    let mut output = ExitOnSuccessor {
        expected: [old.clone(), next].into_iter(),
    };
    let mut timer = allocation::Timer::new(&host);
    let result = host.run_selected_image_body_plan_with_residence_to_with_start(
        BodyRunRequest {
            wake: session.wake(),
            plan: session.current_plan(),
            control: &RunControl::default(),
            keyboard: None,
        },
        BodyExecutionResidence {
            state_precondition: Some(StatePrecondition::Exact(&old)),
            state_root: &root.join("state"),
            json_snapshot: Some(&selected),
            recording_recovery_digest: None,
            current_output_capacity: 2,
        },
        &[execution::input(residence::JSON)],
        &mut output,
        &mut Vec::with_capacity(64 * 1024),
        &mut timer,
        |_, _| Ok(()),
    );
    panic!(
        "writer returned before committed Current: {:?}",
        result.err()
    );
}

#[test]
fn committed_successor_survives_writer_loss() {
    let fixture = qualification::directories();
    let root = fixture.path();
    let (mut host, selected, session, compiled) =
        qualification::prepare(root, "boot/original", 1, None, 1);
    let state = root.join("state");
    let input = [execution::input(residence::JSON)];
    use conduit_std_host::state_value::{
        DurableStateBinding, FileDurableStateResidence, RecoveryDisposition,
    };
    let (id, kind, bound) = body::seed_identity(&session.current_plan().plots[0].plan);
    assert_eq!(bound, source::SEED_BYTES);
    let disk = FileDurableStateResidence::open(
        &state,
        DurableStateBinding {
            body: session.wake().body_id.as_str().into(),
            state: id.clone(),
            value_kind: kind.clone(),
            maximum_value_bytes: bound,
        },
    )
    .unwrap();
    assert_eq!(
        disk.recover_value().unwrap(),
        (RecoveryDisposition::Absent, None)
    );
    let first = execution::run_guarded(
        &mut host,
        &session,
        &state,
        Some(&selected),
        &input,
        2,
        2,
        false,
        Some(StatePrecondition::Absent),
    );
    let previous = body::retained(&session, first.report.unwrap().report());
    std::fs::write(
        root.join("body.json"),
        serde_json::to_vec(&previous).unwrap(),
    )
    .unwrap();
    let old = execution::expected(&compiled, Some(selected.reference()));
    assert_eq!(
        disk.recover_value().unwrap(),
        (
            RecoveryDisposition::Recovered { generation: 1 },
            Some(old.clone())
        )
    );
    let before = residence::images(root);
    let stale = host::initialize(&compiled, root, "boot/reopened", Some(selected.clone()))
        .err()
        .expect("old Boot grant");
    assert!(
        stale.contains("current original authority/local binding differs"),
        "{stale}"
    );
    assert_eq!(residence::images(root), before);
    interrupt_candidate(root, &compiled);
    assert_eq!(
        disk.recover_value().unwrap(),
        (
            RecoveryDisposition::Recovered { generation: 1 },
            Some(old.clone())
        )
    );

    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "process_loss::publish_and_exit",
            "--ignored",
            "--nocapture",
        ])
        .env("CONDUIT_LOSS_FIXTURE", root)
        .env_remove("CONDUIT_TORN_STATE_LIMIT")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(LOST));

    assert_eq!(
        disk.recover_value().unwrap(),
        (
            RecoveryDisposition::Recovered { generation: 2 },
            Some(execution::expected(
                &compiled,
                Some(&residence::reference(2))
            ))
        )
    );
    assert_eq!(residence::images(&state).len(), 1);
    let (mut writer, next, play, _) =
        qualification::prepare(root, "boot/retry", 3, Some(previous.clone()), 4);
    let before = residence::images(root);
    let retry = execution::run_guarded(
        &mut writer,
        &play,
        &state,
        Some(&next),
        &input,
        2,
        2,
        false,
        Some(StatePrecondition::Exact(&old)),
    );
    assert!(retry.report.err().unwrap().contains("StaleRecovery"));
    assert!(!retry.started && !retry.timer.started() && retry.output.values.is_empty());
    assert_eq!(residence::images(root), before);
    let recovered = qualification::recover(
        root,
        previous.clone(),
        Some(&residence::reference(2)),
        "boot/after-loss",
    )
    .unwrap();
    assert_eq!(
        readback::read(root, previous, recovered, 11, |_, _, _| ()).0,
        residence::JSON
    );
    println!("verified committed successor and stale replay refusal");
}

// Limit only the disposable writer. The shorter snapshot fits. The final
// byte of the State candidate triggers SIGXFSZ before sync or rename.
fn interrupt_candidate(root: &std::path::Path, compiled: &source::Compiled) {
    use std::os::unix::process::ExitStatusExt;
    let state = root.join("state");
    let before = residence::images(&state);
    assert_eq!(before.len(), 1);
    let (current, bytes) = before.first_key_value().unwrap();
    assert!(current.ends_with("current"));
    let limit = bytes.len() - 1;
    let expected = execution::expected(compiled, Some(&residence::reference(4)));
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "process_loss::publish_and_exit",
            "--ignored",
            "--nocapture",
        ])
        .env("CONDUIT_LOSS_FIXTURE", root)
        .env("CONDUIT_TORN_STATE_LIMIT", limit.to_string())
        .output()
        .unwrap()
        .status;
    assert_eq!(status.signal(), Some(libc::SIGXFSZ));
    let after = residence::images(&state);
    assert_eq!(after.len(), 2);
    assert_eq!(&after[current], bytes);
    let candidate = &after[&current.with_file_name("candidate")];
    assert_eq!(candidate.len(), limit);
    assert!(candidate.ends_with(&expected[..expected.len() - 1]));

    // Read through an independent Body process, Boot and file grant. A
    // zero-test child or an accidentally successful setup is insufficient.
    let frozen = residence::images(root);
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "qualification::fresh_process_recovery",
            "--ignored",
            "--nocapture",
        ])
        .env("CONDUIT_BODY_RESIDENCE_CHILD", root)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(String::from_utf8_lossy(&child.stdout)
        .contains("test result: ok. 1 passed; 0 failed; 0 ignored;"));
    assert_eq!(residence::images(root), frozen);
    println!("verified torn candidate and independent predecessor read");
}
