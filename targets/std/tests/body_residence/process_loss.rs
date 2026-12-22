//! Abrupt writer loss after publication, before any stop or terminal receipt.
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
    let (mut host, selected, session, compiled) =
        qualification::prepare(&root, "boot/interrupted", 2, Some(previous), 2);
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
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "process_loss::publish_and_exit",
            "--ignored",
            "--nocapture",
        ])
        .env("CONDUIT_LOSS_FIXTURE", root)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(LOST));

    let old = execution::expected(&compiled, Some(selected.reference()));
    let (mut writer, next, play, _) =
        qualification::prepare(root, "boot/retry", 3, Some(previous.clone()), 3);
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
}
