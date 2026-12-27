//! Synchronous local owner for a bounded run of a closed checked Value graph.
//! The same controller still owns every crossing, delivery and acknowledgement.
use super::service::*;
use crate::StdHost;
use crate::{RunControl, RunControlRequestId};
use conduit_composite::KernelOperationRegistry;
use conduit_core::Plan;
use conduit_plot::CheckedPlot;
use std::time::{Duration, Instant};

#[derive(Debug, Copy, Clone)]
pub struct RegionRunBudget {
    pub service: RegionServiceConfig,
    pub scratch_bytes_per_lane: u32,
    pub cord_bytes: u32,
    pub maximum_rounds: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegionRunOutcome {
    /// Structural drain only. A live Plot has no inferred semantic completion.
    Drained,
    Cancelled(RunControlRequestId),
    RoundLimit,
    WorkerFailure(RegionWorkerError),
    RetirementFailure,
}

#[derive(Debug)]
pub struct RegionRunTiming {
    pub initialize: Duration,
    pub plan: Duration,
    pub prepare: Duration,
    pub activate: Duration,
    pub drive: Duration,
    pub retire: Duration,
}

pub struct RegionRunReport {
    pub outcome: RegionRunOutcome,
    pub rounds: u32,
    pub pressured_transfers: u64,
    pub control_bytes: usize,
    pub controller_bytes: usize,
    /// Actual worker pool availability following reservation, before Play.
    pub held: Vec<conduit_core::ResourceObservation>,
    pub timing: RegionRunTiming,
    pub retirement: RegionServiceRetirement,
}

/// A reviewed local Host adapter, never supplied by Source, authoring
/// configuration, a worker or a serialized grant.
pub(crate) trait RegionPresentation {
    fn prepare(&mut self, plan: &Plan, mailbox: usize) -> Result<usize, String>;
    fn service(&mut self, receiver: &mut dyn PresentationClient) -> Result<(), RegionWorkerError>;
}
pub(crate) trait PresentationClient {
    fn take(
        &mut self,
        out: &mut [u8],
    ) -> Result<Option<conduit_kernel::scheduler::HostCallRequest>, RegionWorkerError>;
    fn complete(
        &mut self,
        request: conduit_kernel::scheduler::HostCallRequest,
    ) -> Result<(), RegionWorkerError>;
}
impl PresentationClient for super::worker::InitializedRegionWorker {
    fn take(
        &mut self,
        out: &mut [u8],
    ) -> Result<Option<conduit_kernel::scheduler::HostCallRequest>, RegionWorkerError> {
        self.take_presentation(out)
    }
    fn complete(
        &mut self,
        request: conduit_kernel::scheduler::HostCallRequest,
    ) -> Result<(), RegionWorkerError> {
        self.complete_presentation(request)
    }
}

impl StdHost {
    /// Plan and drive a finite observation of a closed, movable Value graph on
    /// this Host. Use a one-lane service for the serial reference. No downgrade,
    /// effect migration, replay, or implicit semantic completion on retirement.
    ///
    /// The trusted Host composition supplies its operation owners once against
    /// the final Plan, before Play. Never accept factories from authored Source
    /// or a remote request. Only the initialized service can reserve the Plan.
    /// Use a fresh stop control. Cancellation is cooperative between bounded
    /// commands and retirement joins every worker, including after a failure.
    pub fn run_checked_value_regions(
        &mut self,
        plot: &CheckedPlot,
        budget: RegionRunBudget,
        control: &RunControl,
        owners: impl FnOnce(&Plan) -> Result<KernelOperationRegistry, String>,
    ) -> Result<RegionRunReport, String> {
        if !plot.exports.is_empty() || !plot.nested_plots.is_empty() {
            return Err("region run requires a closed flat Plot".into());
        }
        self.run_local_value_regions(
            (plot.gears.len(), plot.connections.len()),
            budget,
            control,
            (false, None),
            |hosts| {
                let placements =
                    conduit_planner::default_placements(plot, hosts).map_err(|e| e.to_string())?;
                conduit_planner::plan_with_connection_limits(
                    plot,
                    hosts,
                    &placements,
                    &["conduit.base/local@1".into()],
                    1,
                    budget.cord_bytes,
                )
                .map_err(|e| e.to_string())
            },
            owners,
        )
    }

    pub(crate) fn run_local_value_regions(
        &mut self,
        (nodes, cords): (usize, usize),
        budget: RegionRunBudget,
        control: &RunControl,
        (hold_live, mut presenter): (bool, Option<&mut dyn RegionPresentation>),
        plan: impl FnOnce(&[conduit_core::HostAdvertisement]) -> Result<Plan, String>,
        owners: impl FnOnce(&Plan) -> Result<KernelOperationRegistry, String>,
    ) -> Result<RegionRunReport, String> {
        if budget.maximum_rounds == 0 || budget.cord_bytes == 0 {
            return Err("region run requires positive round and Cord capacity".into());
        }
        if control.accepted_stop_request().is_some()
            || control.debug_body.is_some()
            || control.routed_budget.is_some()
            || control.projections.is_some()
        {
            return Err("region run requires an unused stop-only control".into());
        }
        let begin = Instant::now();
        let mut service = InitializedRegionService::initialize(self, budget.service)?;
        let initialized = Instant::now();
        let limits = service.region_limits();
        if nodes > limits.maximum_nodes || cords > limits.maximum_cords {
            return Err("region graph exceeds initialized worker tables".into());
        }
        let hosts = std::slice::from_ref(service.advertisement()?);
        let draft = plan(hosts)?;
        let [part] = draft.fragments.as_slice() else {
            return Err("region run requires one local fragment".into());
        };
        super::validate_exact_profile(&hosts[0], part)?;
        let present = presenter.is_some();
        if part.placements.iter().any(|p| {
            (!p.host_calls.is_empty() && !(present && p.is_local_presentation_sink()))
                || !p.authority.is_empty()
                || p.base.is_some()
        }) {
            return Err(
                "region run excludes Base, Host Call and authority-bearing placements".into(),
            );
        }
        let selected =
            service.select_local_regions(draft, budget.scratch_bytes_per_lane, present)?;
        let planned = Instant::now();
        let registry = owners(&selected)?;
        let capture_bytes = match presenter.as_deref_mut() {
            Some(owner) => owner.prepare(&selected, budget.service.transfer_bytes as usize)?,
            None => 0,
        };
        let control_bytes = service
            .control_backing_bytes()
            .checked_add(capture_bytes)
            .ok_or("presentation backing overflow")?;
        service.prepare_local(selected, &registry, present)?;
        drop(registry);
        let held = service.current_resource_observations()?;
        let prepared = Instant::now();
        let mut run = service.into_synchronous_execution()?;
        let controller_bytes = run.controller_backing_bytes();
        let activated = Instant::now();
        let mut rounds = 0;
        let mut pressured_transfers = 0;
        let mut outcome = 'drive: loop {
            if let Some(id) = control.requested_stop() {
                break RegionRunOutcome::Cancelled(id);
            }
            match run.advance() {
                Ok(RegionAdvance::Progress) => {}
                // No other submitter exists. Pending here would be a violated
                // mailbox invariant, never a reason to spin or resubmit.
                Ok(RegionAdvance::Pending) => {
                    break RegionRunOutcome::WorkerFailure(RegionWorkerError::Busy)
                }
                Err(e) => break RegionRunOutcome::WorkerFailure(e),
                Ok(RegionAdvance::RoundComplete) => {
                    rounds += 1;
                    let Some(state) = run.round_state() else {
                        break RegionRunOutcome::WorkerFailure(RegionWorkerError::UnexpectedReply);
                    };
                    pressured_transfers += state.pressured_transfers as u64;
                    if let Some(owner) = presenter.as_deref_mut() {
                        if let Some(id) = control.requested_stop() {
                            break RegionRunOutcome::Cancelled(id);
                        }
                        if let Err(error) = owner.service(run.receiver()) {
                            break RegionRunOutcome::WorkerFailure(error);
                        }
                    }
                    if state.is_drained() {
                        if hold_live {
                            // Only a live, attached owner can park here. No more
                            // inputs exist in the closed Value profile.
                            control.mark_quiescent();
                            loop {
                                let generation = control.activity_generation();
                                if let Some(id) = control.requested_stop() {
                                    break 'drive RegionRunOutcome::Cancelled(id);
                                }
                                control.wait_for_activity_or_stop(generation);
                            }
                        }
                        break RegionRunOutcome::Drained;
                    }
                    if rounds == budget.maximum_rounds {
                        break RegionRunOutcome::RoundLimit;
                    }
                }
            }
        };
        let stopped = Instant::now();
        let retirement = run.shutdown();
        let retired = Instant::now();
        if !matches!(outcome, RegionRunOutcome::WorkerFailure(_))
            && (retirement.host_error.is_some()
                || retirement.controller_error.is_some()
                || retirement
                    .workers
                    .iter()
                    .any(|w| w.failure.is_some() || w.cancellation != Some(Ok(()))))
        {
            outcome = RegionRunOutcome::RetirementFailure;
        }
        Ok(RegionRunReport {
            outcome,
            rounds,
            held,
            pressured_transfers,
            control_bytes,
            controller_bytes,
            retirement,
            timing: RegionRunTiming {
                initialize: initialized - begin,
                plan: planned - initialized,
                prepare: prepared - planned,
                activate: activated - prepared,
                drive: stopped - activated,
                retire: retired - stopped,
            },
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn actual_timer_stays_with_installed_host_call_owner() {
    let mut host = StdHost::new();
    let plot=conduit_plot::parse(
        "plot ticks {\n clock: time/tick(count = 3, period-ms = 1)\n observe: conduit-test/tick-observer\n clock.tick >> observe.in\n}\n",
        &crate::installed_std::test_catalog()).unwrap();
    let budget = RegionRunBudget {
        service: RegionServiceConfig::new(2),
        scratch_bytes_per_lane: 4096,
        cord_bytes: 8,
        maximum_rounds: 64,
    };
    let reason = host
        .run_checked_value_regions(&plot, budget, &RunControl::default(), |_| {
            panic!("must refuse before operation installation")
        })
        .err()
        .unwrap();
    assert!(reason.contains("Host Call"), "{reason}");
    let hosts = std::slice::from_ref(host.advertisement());
    let choices = conduit_planner::default_placements(&plot, hosts).unwrap();
    let plan = conduit_planner::plan_with_connection_limits(
        &plot,
        hosts,
        &choices,
        &["conduit.base/local@1".into()],
        1,
        8,
    )
    .unwrap();
    let mut bytes = Vec::new();
    let report = host
        .run_fragment_to(
            plan.fragments[0].clone(),
            &mut bytes,
            &mut crate::ThreadTimer,
        )
        .unwrap();
    assert_eq!(report.kernel.unwrap().active_play.play_sequence, 0);
    let output = String::from_utf8(bytes).unwrap();
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("receipt tick sequence="))
            .collect::<Vec<_>>(),
        [
            "receipt tick sequence=0",
            "receipt tick sequence=1",
            "receipt tick sequence=2"
        ]
    );
}
