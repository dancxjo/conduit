//! Real Body/Wake/BodyPlan admission and the public non-IMAGE BodyKernel entrance.
use super::{body, law::Law};
use conduit_body::{Body, BodyPlanningSession};
use conduit_core::*;
use conduit_std_host::{
    body_execution::{BodyForeOutputAdapter, BodyRunRequest},
    ExternalForeDelivery, ExternalForeInput, RunControl, StdHost, StdHostConfig, ThreadTimer,
};
use std::collections::BTreeMap;
struct Output(Vec<ExternalForeDelivery>);
impl BodyForeOutputAdapter for Output {
    fn deliver(&mut self, value: &ExternalForeDelivery) -> Result<(), String> {
        assert_eq!(value.front_port_id.as_str(), "matched");
        assert_eq!(value.track, ConnectionTrack::Payload);
        assert!(self.0.len() < self.0.capacity());
        self.0.push(value.clone());
        Ok(())
    }
}
fn prepare(law: &Law, previous: Body, sequence: u64) -> (StdHost, BodyPlanningSession, Body) {
    let initial = StdHost::new_with_config(StdHostConfig {
        host_id: "host/catalogue-match-fixture".into(),
        boot_id: format!("boot/catalogue-match-fixture/{sequence}").into(),
        offer_generation: OfferGeneration(1),
    });
    let mut advertisement = initial.advertisement().clone();
    let offer = conduit_std_offers::pure_expression_local_offer(&law.program).unwrap();
    assert!(law.plot.expanded.gears[0].accepts_realization(&offer));
    assert!(offer.host_calls.is_empty());
    advertisement.capabilities = vec![offer];
    let mut host = StdHost::from_advertisement(advertisement).unwrap();
    // The Root reserves sequence one on this fresh fixture Boot to match the
    // coordinator's first claim. The claim itself allocates no Host sequence.
    host.set_initial_kernel_play_sequence(1).unwrap();
    assert!(
        host.image_identity().is_none(),
        "second Play is explicitly non-IMAGE"
    );
    let hosts = std::slice::from_ref(host.advertisement());
    let placements =
        conduit_planner::default_expanded_placements(&law.plot.expanded, hosts).unwrap();
    let output_bytes = law.program.maximum_prepared_output_bytes().unwrap();
    let boundaries = [
        (PortDirection::Input, "candidate", 8192),
        (PortDirection::Output, "matched", output_bytes),
    ]
    .into_iter()
    .map(|(direction, name, bytes)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: name.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes,
            },
        )
    })
    .collect();
    let empty = BTreeMap::new();
    let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
        &law.plot,
        hosts,
        &placements,
        &["conduit.base/local@1".into()],
        conduit_planner::PlanningOptions {
            connection_bases: &empty,
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 8192,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &BTreeMap::new(),
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert!(plan.fragments[0].states.is_empty());
    let staged = body::staged_body(&plan, Some(previous.clone()), sequence, "catalogue-match");
    let session = body::session(plan, Some(previous), sequence, "catalogue-match");
    assert!(session.body().events.starts_with(&staged.events));
    (host, session, staged)
}
pub(crate) fn run(law: &Law, previous: Body, sequence: u64, candidate: Vec<u8>) -> (Body, Vec<u8>) {
    let (body, output, _, _) = run_recorded(law, previous, sequence, candidate);
    (body, output)
}
pub(crate) fn run_recorded(
    law: &Law,
    previous: Body,
    sequence: u64,
    candidate: Vec<u8>,
) -> (Body, Vec<u8>, Body, conduit_body::Wake) {
    let expected_body = previous.body_id.clone();
    let (mut host, mut session, staged) = prepare(law, previous, sequence);
    assert_eq!(session.body().body_id, expected_body);
    let wake = session.wake().clone();
    let plan = session.current_plan().clone();
    let claim = session
        .claim_execution(
            &plan.plan_id,
            &host.advertisement().host_id,
            &host.advertisement().boot_id,
        )
        .unwrap();
    let control = RunControl::default();
    let mut output = Output(Vec::with_capacity(1));
    let mut diagnostic = Vec::with_capacity(64 * 1024);
    let report = host
        .run_body_plan_with_fore_to_with_start(
            BodyRunRequest {
                wake: &wake,
                plan: &plan,
                control: &control,
                keyboard: None,
            },
            &[ExternalForeInput {
                front_port_id: "candidate".into(),
                track: ConnectionTrack::Payload,
                bytes: candidate,
            }],
            false,
            &mut output,
            &mut diagnostic,
            &mut ThreadTimer,
            |play, wake| {
                assert_eq!(play, &claim.play);
                session
                    .report_execution_started(play, wake)
                    .map_err(|e| format!("{e:?}"))
            },
        )
        .unwrap();
    assert!(
        matches!(report.terminal, TerminalDisposition::Completed),
        "{:?}",
        report
    );
    assert!(
        report.cleanup_failure.is_none(),
        "{:?}",
        report.cleanup_failure
    );
    session
        .report_execution_terminal(&report.play, "completed", &report.terminal_sign.sign_id)
        .unwrap();
    session
        .lull(
            format!("sign/catalogue-match/{sequence}/lull").into(),
            format!("sign/catalogue-match/{sequence}/retained").into(),
        )
        .unwrap();
    let retained = session.body().clone();
    assert_eq!(retained.body_id, expected_body);
    assert_eq!(output.0.len(), 1);
    (
        retained,
        output.0[0].bytes.as_ref().to_vec(),
        staged,
        session.wake().clone(),
    )
}
