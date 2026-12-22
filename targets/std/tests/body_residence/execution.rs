//! The actual selected Body kernel, finite external Fore and prepared Current
//! custody. A controlled stop follows observation; no idle timeout is ignored.
use super::{allocation::Timer, source::Compiled};
use conduit_body::BodyPlanningSession;
use conduit_core::*;
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest},
    BodyExecutionResidence, ExternalForeDelivery, ExternalForeInput, RunControl,
    RunControlRequestId, StdHost,
};
use std::path::Path;

pub struct Output {
    pub values: Vec<ExternalForeDelivery>,
    control: RunControl,
    stop_after: usize,
    stop: Option<RunControlRequestId>,
}
impl BodyForeOutputAdapter for Output {
    fn deliver(&mut self, value: &ExternalForeDelivery) -> Result<(), String> {
        assert!(["current", "json"].contains(&value.front_port_id.as_str()));
        assert_eq!(value.track, ConnectionTrack::Payload);
        assert!(self.values.len() < self.values.capacity());
        self.values.push(value.clone());
        if self.values.len() == self.stop_after {
            self.control
                .request_stop(self.stop.take().expect("one ordinary stop"))
                .map_err(|e| format!("{e:?}"))?;
        }
        Ok(())
    }
}

pub struct RunResult {
    pub report: std::result::Result<conduit_std_host::body_execution::ImageBodyRunReport, String>,
    pub output: Output,
    pub timer: Timer,
    pub started: bool,
}
#[allow(clippy::too_many_arguments)]
pub fn run(
    host: &mut StdHost,
    session: &BodyPlanningSession,
    root: &Path,
    selection: Option<&conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence>,
    inputs: &[ExternalForeInput],
    capacity: u16,
    stop_after: usize,
    precancel: bool,
) -> RunResult {
    run_guarded(
        host, session, root, selection, inputs, capacity, stop_after, precancel, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_guarded(
    host: &mut StdHost,
    session: &BodyPlanningSession,
    root: &Path,
    selection: Option<&conduit_std_host::json_snapshot_file::SelectedJsonSnapshotResidence>,
    inputs: &[ExternalForeInput],
    capacity: u16,
    stop_after: usize,
    precancel: bool,
    state_precondition: Option<conduit_std_host::body_execution::StatePrecondition<'_>>,
) -> RunResult {
    let control = RunControl::default();
    if precancel {
        control
            .request_stop(RunControlRequestId::new("fixture/before-play").unwrap())
            .unwrap();
    }
    let mut output = Output {
        values: Vec::with_capacity(capacity as usize + 1),
        control: control.clone(),
        stop_after,
        stop: Some(RunControlRequestId::new("fixture/current-observed").unwrap()),
    };
    let mut timer = Timer::new(host);
    let mut started = false;
    let mut text = Vec::with_capacity(64 * 1024);
    let report = host.run_selected_image_body_plan_with_residence_to_with_start(
        BodyRunRequest {
            wake: session.wake(),
            plan: session.current_plan(),
            control: &control,
            keyboard: None,
        },
        BodyExecutionResidence {
            state_precondition,
            state_root: root,
            json_snapshot: selection,
            recording_recovery_digest: None,
            current_output_capacity: capacity,
        },
        inputs,
        &mut output,
        &mut text,
        &mut timer,
        |_, _| {
            started = true;
            Ok(())
        },
    );
    RunResult {
        report,
        output,
        timer,
        started,
    }
}

pub fn expected(compiled: &Compiled, reference: Option<&BoundedResourceRef>) -> Vec<u8> {
    reference
        .map(|reference| {
            StructuredInfoValue::variant(
                compiled.value_type.clone(),
                "some",
                StructuredInfoValue::leaf(
                    StructuredInfoType::leaf(kind_id(RESOURCE_REFERENCE_INFO_ID)).unwrap(),
                    reference.encode().unwrap(),
                )
                .unwrap(),
            )
            .unwrap()
        })
        .unwrap_or_else(|| compiled.initial.clone())
        .canonical_bytes()
        .unwrap()
}

pub fn input(bytes: &[u8]) -> ExternalForeInput {
    ExternalForeInput {
        front_port_id: "json".into(),
        track: ConnectionTrack::Payload,
        bytes: bytes.into(),
    }
}
