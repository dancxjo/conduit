//! Use the actual recovered seed reference against the original immutable file,
//! with a new Boot's independent read grant and an ordinarily planned read Back.
use super::{body, execution, host, residence, source};
use conduit_core::*;
use std::{path::Path, sync::Arc};

pub fn read<T>(
    root: &Path,
    previous: conduit_body::Body,
    recovered: BoundedResourceRef,
    sequence: u64,
    finish: impl FnOnce(
        conduit_body::Body,
        &conduit_body::BodyPlanningSession,
        &conduit_std_host::body_execution::BodyRunReport,
    ) -> T,
) -> (Vec<u8>, T) {
    let boot = format!("boot/fresh-file-read/{sequence}");
    let original = Arc::new(residence::selected_operation(
        &root.join("snapshots"),
        &boot,
        recovered.clone(),
        false,
        false,
    ));
    let compiled = source::compile_readback(&recovered);
    let (mut host, selected) = host::initialize(&compiled, root, &boot, Some(original)).unwrap();
    let selected = selected.unwrap();
    let plan = body::plan(&compiled, host.advertisement(), Some(&selected));
    let staged = body::staged_body(&plan, Some(previous), sequence, "readback");
    let session = body::session(plan, Some(staged.clone()), sequence, "readback");
    let result = execution::run(
        &mut host,
        &session,
        &root.join("state"),
        Some(&selected),
        &[conduit_std_host::ExternalForeInput {
            front_port_id: "reference".into(),
            track: ConnectionTrack::Payload,
            bytes: recovered.encode().unwrap(),
        }],
        1,
        2,
        false,
    );
    let report = result.report.unwrap();
    assert!(
        !matches!(report.report().terminal, TerminalDisposition::Failed { .. }),
        "{:?}",
        report.report()
    );
    result.timer.assert_no_play_allocation();
    assert_eq!(result.output.values.len(), 2);
    let json = result
        .output
        .values
        .iter()
        .find(|value| value.front_port_id.as_str() == "json")
        .unwrap();

    let current = result
        .output
        .values
        .iter()
        .find(|value| value.front_port_id.as_str() == "current")
        .unwrap();
    assert_eq!(
        current.bytes.as_ref(),
        execution::expected(&compiled, Some(&recovered))
    );
    (
        json.bytes.to_vec(),
        finish(staged, &session, report.report()),
    )
}
