//! Explicit residence workset execution through the retained ordinary Owner.
//! A returned reference records storage output, never producer acceptance.
use super::{debug, state, BoundedOutput, DeadlineTimer, Owner};
use conduit_core::{ConnectionTrack, TerminalDisposition};
use conduit_std_host::body_execution::{BodyForeOutputAdapter, BodyRunRequest, ImageBodyRunReport};
use conduit_std_host::{ExternalForeDelivery, ExternalForeInput, RunControl};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(crate) enum ResidenceCompletion {
    Published(conduit_core::BoundedResourceRef),
    Recovered(Option<conduit_core::BoundedResourceRef>),
    MissingCommit,
}
pub(crate) struct ResidenceOutcome {
    pub(crate) completion: ResidenceCompletion,
    /// Exact canonical Current bytes, including the original none if emitted.
    pub(crate) initial_current: Option<Vec<u8>>,
    pub(crate) committed_current: Option<Vec<u8>>,
    /// Retains the selected IMAGE result memory until the caller retires it.
    pub(crate) report: ImageBodyRunReport,
    pub(crate) accepted_stop_request: Option<String>,
}
struct Currents {
    port: conduit_core::PortId,
    values: [Vec<u8>; 2],
    count: usize,
    capacity: usize,
    control: RunControl,
    stop_after_current: Option<conduit_std_host::RunControlRequestId>,
}
impl BodyForeOutputAdapter for Currents {
    fn deliver(&mut self, value: &ExternalForeDelivery) -> Result<(), String> {
        if value.front_port_id != self.port
            || value.track != ConnectionTrack::Payload
            || self.count >= self.capacity
            || value.bytes.len() > 1024
        {
            return Err("residence Current differs from its admitted port/history/extent".into());
        }
        self.values[self.count].extend_from_slice(&value.bytes);
        self.count += 1;
        if self.count == self.capacity {
            if let Some(request) = self.stop_after_current.take() {
                // An already accepted deadline remains authoritative; observing
                // output cannot replace it or turn that cancellation into success.
                let _ = self.control.request_stop(request);
            }
        }
        Ok(())
    }
}
fn current(bytes: &[u8]) -> Result<Option<conduit_core::BoundedResourceRef>, String> {
    use conduit_core::{StructuredInfoType, StructuredInfoValue, StructuredInfoValueShape};
    let value = StructuredInfoValue::from_canonical_bytes(bytes).map_err(debug)?;
    let expected = conduit_core::optional_info_type(
        StructuredInfoType::leaf(conduit_core::kind_id(
            conduit_core::RESOURCE_REFERENCE_INFO_ID,
        ))
        .map_err(debug)?,
    )
    .map_err(debug)?;
    if value.value_type() != &expected {
        return Err("residence Current has a different exact Type".into());
    }
    match value.shape() {
        StructuredInfoValueShape::Variant {
            tag: "none",
            payload: _,
        } => Ok(None),
        StructuredInfoValueShape::Variant {
            tag: "some",
            payload,
        } => {
            let StructuredInfoValueShape::Leaf(bytes) = payload.shape() else {
                return Err("residence some has no opaque reference leaf".into());
            };
            conduit_core::BoundedResourceRef::decode(bytes)
                .map(Some)
                .map_err(debug)
        }
        _ => Err("residence Current is not a canonical optional reference".into()),
    }
}
impl Owner {
    /// Plan only the exact Source retained by explicit residence initialization.
    pub(crate) fn plan_selected_residence(
        &mut self,
        plot: &conduit_plot::ExpandedAuthoringPlot,
    ) -> Result<(), String> {
        use conduit_body::{BodyPlotPlan, ResidentPlot};
        use conduit_core::{BaseImplementationId, PortDirection};
        use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
        use std::collections::BTreeMap;
        self.require_workset_recovered()?;
        let selection = self
            .residence
            .as_ref()
            .ok_or("explicit residence mode absent")?;
        if !selection.matches_source(plot)
            || !selection.matches_host(self.host.advertisement())
            || self.session.realization().is_some()
        {
            return Err(
                "residence proposal differs from its initialized idle Source/Host Boot".into(),
            );
        }
        let resident = ResidentPlot::new(
            plot.expanded.source_document_id.clone(),
            plot.expanded.checked_plot_id.clone(),
        );
        if self.resident.as_ref() != Some(&resident) {
            return Err("residence Source differs from the retained Body workset".into());
        }
        let hosts = [self.host.advertisement().clone()];
        let placements =
            conduit_planner::default_expanded_placements(&plot.expanded, &hosts).map_err(debug)?;
        let mut boundaries = BTreeMap::new();
        for (direction, port, bytes) in selection
            .input_port()
            .map(|p| (PortDirection::Input, p, 4096))
            .into_iter()
            .chain(std::iter::once((
                PortDirection::Output,
                selection.output_port(),
                1024,
            )))
        {
            boundaries.insert(
                ForeBoundaryKey {
                    direction,
                    front_port_id: port.clone(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bytes,
                },
            );
        }
        let mut cords = BTreeMap::new();
        for connection in &plot.expanded.connections {
            let source = plot
                .expanded
                .gears
                .iter()
                .find(|g| g.gear_id == connection.source_gear_id)
                .and_then(|g| {
                    g.outputs
                        .iter()
                        .find(|p| p.port_id == connection.source_port_id)
                })
                .ok_or("residence connection source absent")?;
            let bytes = if source.value_kind.as_str() == conduit_core::RESOURCE_REFERENCE_INFO_ID {
                512
            } else {
                1024
            };
            cords.insert(
                (
                    connection.source_gear_id.clone(),
                    connection.source_port_id.clone(),
                    connection.sink_gear_id.clone(),
                    connection.sink_port_id.clone(),
                ),
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: bytes,
                },
            );
        }
        let grants: Vec<_> = selection.authority().cloned().into_iter().collect();
        let plan = conduit_planner::plan_expanded_authoring_with_connection_limits(
            plot,
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 1024,
                authority_grants: &grants,
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &cords,
            &boundaries,
        )
        .map_err(debug)?;
        self.session
            .propose(
                vec![BodyPlotPlan {
                    plot: resident,
                    plan,
                }],
                &hosts[0].host_id,
                &hosts[0].boot_id,
            )
            .map_err(debug)?;
        Ok(())
    }
    /// The proposal must already have been selected for the retained explicit
    /// residence Source. Std independently checks its initialized Source pin.
    pub(crate) fn run_selected_residence(
        &mut self,
        root: &Path,
        payload: Option<Vec<u8>>,
        maximum_millis: u64,
        condition: Option<conduit_std_host::body_execution::StatePrecondition<'_>>,
    ) -> Result<ResidenceOutcome, String> {
        self.run_selected_residence_with_receipt(root, payload, maximum_millis, condition, None, |_, _| {
            Ok(None)
        })
    }

    pub(super) fn run_selected_residence_with_receipt(
        &mut self,
        root: &Path,
        payload: Option<Vec<u8>>,
        maximum_millis: u64,
        condition: Option<conduit_std_host::body_execution::StatePrecondition<'_>>,
        recording_recovery_digest: Option<[u8; 32]>,
        acceptance: impl FnOnce(&Self, &ResidenceOutcome) -> Result<Option<serde_json::Value>, String>,
    ) -> Result<ResidenceOutcome, String> {
        self.ensure_execution_retained(root)?;
        self.require_workset_recovered()?;
        if !(1..=60_000).contains(&maximum_millis) {
            return Err("residence run duration must be 1..60000 milliseconds".into());
        }
        let selection = self
            .residence
            .clone()
            .ok_or("explicit residence mode absent")?;
        if !selection.matches_host(self.host.advertisement()) {
            return Err("residence belongs to another initialized Host Boot".into());
        }
        let inputs = match (selection.input_port(), payload) {
            (Some(port), Some(bytes)) if bytes.len() <= 4096 => {
                conduit_web::validate_json_text(&bytes).map_err(debug)?;
                vec![ExternalForeInput {
                    front_port_id: port.clone(),
                    track: ConnectionTrack::Payload,
                    bytes,
                }]
            }
            (None, None) => Vec::new(),
            _ => {
                return Err(
                    "residence requires its exact bounded JSON input or readonly no-input mode"
                        .into(),
                )
            }
        };
        let proposed = self
            .session
            .realization()
            .ok_or("residence Plan required")?
            .clone();
        if proposed.play.is_some()
            || proposed.plan.plots.len() != 1
            || Some(&proposed.plan.plots[0].plot) != self.resident.as_ref()
            || proposed.plan.plots[0].plan.fragments.len() != 1
        {
            return Err("residence requires one idle exact local Body proposal".into());
        }
        self.persist(root)?;
        state::require_execution_capacity(root)?;
        let authority = self.host.advertisement().clone();
        let start_authority = authority.clone();
        let control = RunControl::default();
        let outcome_control = control.clone();
        let session = &mut self.session;
        let admissions = self.admissions.as_ref();
        let host = &mut self.host;
        let worker_proposed = proposed.clone();
        let worker_selection = selection.clone();
        let (result, mut currents) = std::thread::scope(|scope| {
            let (finished, receiver) = std::sync::mpsc::sync_channel::<()>(1);
            let stop = control.clone();
            let stop_id = conduit_std_host::RunControlRequestId::new("owner/residence-deadline")
                .expect("bounded request");
            scope.spawn(move || {
                if receiver
                    .recv_timeout(Duration::from_millis(maximum_millis))
                    .is_err()
                {
                    let _ = stop.request_stop(stop_id);
                }
            });
            let worker = std::thread::Builder::new()
                .name("conduit-body-residence-play".into())
                .stack_size(4 * 1024 * 1024)
                .spawn_scoped(scope, move || {
                    let mut currents = Currents {
                        port: worker_selection.output_port().clone(),
                        values: [Vec::with_capacity(1024), Vec::with_capacity(1024)],
                        count: 0,
                        capacity: usize::from(worker_selection.output_capacity()),
                        control: control.clone(),
                        stop_after_current: Some(
                            conduit_std_host::RunControlRequestId::new(
                                "owner/residence-current-observed",
                            )
                            .expect("bounded request"),
                        ),
                    };
                    let mut output = BoundedOutput(Vec::with_capacity(32 * 1024));
                    let mut timer = DeadlineTimer {
                        until: Instant::now() + Duration::from_millis(maximum_millis),
                        stop_request: "owner/residence-deadline",
                        control: control.clone(),
                    };
                    let result = host.run_selected_image_body_plan_with_residence_to_with_start(
                        BodyRunRequest {
                            wake: &worker_proposed.wake,
                            plan: &worker_proposed.plan,
                            control: &control,
                            keyboard: None,
                        },
                        conduit_std_host::BodyExecutionResidence {
                            state_precondition: condition,
                            ..worker_selection.execution(recording_recovery_digest)
                        },
                        &inputs,
                        &mut currents,
                        &mut output,
                        &mut timer,
                        |play, wake| {
                            let mut next = session.clone();
                            next.started(
                                &start_authority.host_id,
                                &start_authority.boot_id,
                                play.clone(),
                                wake.clone(),
                            )
                            .map_err(debug)?;
                            state::retain_session(root, &mut next, None, admissions, None, None)?;
                            *session = next;
                            Ok(())
                        },
                    );
                    (result, currents)
                })
                .map_err(|e| format!("start residence Body worker: {e}"))?;
            let result = worker
                .join()
                .map_err(|_| "residence Body worker panicked".to_string());
            let _ = finished.send(());
            result
        })?;
        let image_report = result?;
        let report = image_report.report();
        let mut next = self.session.clone();
        if next.realization().and_then(|r| r.play.as_ref()) != Some(&report.play) {
            return Err("residence report differs from retained started Play".into());
        }
        next.lull(&authority.host_id, &authority.boot_id, Some(&report.play))
            .map_err(debug)?;
        let mut receipt = serde_json::json!({"host_id":authority.host_id,"boot_id":authority.boot_id,
            "body_id":proposed.wake.body_id,"plan_id":proposed.plan.plan_id,"play":report.play,
            "terminal":report.terminal,"failure":report.failure,"cleanup_failure":report.cleanup_failure,
            "terminal_sign":report.terminal_sign,"committed_fore_count":report.fore_deliveries.len()});
        let accepted_stop_request = outcome_control
            .accepted_stop_request()
            .map(|request| request.as_str().to_owned());
        let observed_turn = currents.count == usize::from(selection.output_capacity())
            && accepted_stop_request.as_deref() == Some("owner/residence-current-observed")
            && report.terminal
                == TerminalDisposition::Cancelled {
                    reason: conduit_core::CancellationReason::OperatorRequested,
                };
        let successful = (report.terminal == TerminalDisposition::Completed || observed_turn)
            && report.failure.is_none()
            && report.kernel_failure.is_none()
            && report.cleanup_failure.is_none()
            && report.fore_pending_output.is_none();
        let outcome = (|| -> Result<ResidenceOutcome, String> {
            let initial = (currents.count > 0).then(|| std::mem::take(&mut currents.values[0]));
            let mut committed = None;
            let completion = if !successful {
                ResidenceCompletion::MissingCommit
            } else if selection.input_port().is_some() {
                if currents.count != 2 {
                    ResidenceCompletion::MissingCommit
                } else {
                    let bytes = std::mem::take(&mut currents.values[1]);
                    let reference = current(&bytes)?.ok_or("publication returned none")?;
                    if Some(&reference) != selection.json().map(|json| json.reference()) {
                        return Err(
                            "publication Current differs from the actual selected reference".into(),
                        );
                    }
                    committed = Some(bytes);
                    ResidenceCompletion::Published(reference)
                }
            } else {
                if currents.count != 1 {
                    return Err("readonly recovery did not emit one Current".into());
                }
                ResidenceCompletion::Recovered(current(
                    initial.as_deref().ok_or("recovery Current absent")?,
                )?)
            };
            Ok(ResidenceOutcome {
                completion,
                initial_current: initial,
                committed_current: committed,
                report: image_report,
                accepted_stop_request,
            })
        })();
        // Journal a signed acceptance with its terminal execution, while
        // retaining the terminal facts even if acceptance is refused.
        let accepted = match &outcome {
            Ok(outcome) => acceptance(self, outcome),
            Err(_) => Ok(None),
        };
        if let Ok(Some(value)) = &accepted {
            receipt["recording_acceptance"] = value.clone();
        }
        self.retain_execution(root, next, receipt)?;
        accepted?;
        outcome
    }
}
