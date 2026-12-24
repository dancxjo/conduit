//! Ordinary numerical Fore ownership over one sealed Body Play.
//! The queue is a producer boundary; scheduling and numeric work stay in the kernel.
pub use crate::numerical_host::near_encoding::qualified::{
    PreparedQualifiedRecord, QualifiedRecordRefusal,
};
pub use crate::numerical_host::near_step::enclosed::{
    EnclosedConsumer, EnclosedProducer, EnclosedRefusal,
};
use crate::numerical_host::near_step::NEAR_NUMERICAL_WORK;
pub use crate::numerical_host::near_step::{
    NearRefusal, NumericalProjectionReplay, NumericalReplayWork, ProjectionFrames,
};
pub use crate::numerical_host::qualified::PreparedQualifiedReplay;
use crate::{
    body_execution::{BodyForeOutputAdapter, BodyRunReport, BodyRunRequest},
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, RunControl,
    RunControlRequestId, StdHost, ThreadTimer,
};
use conduit_body::{Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, ResidentPlot};
use conduit_core::*;
use conduit_semantic_catalog::NearQuantityAlgorithm;
use std::{
    sync::{mpsc, Arc, Mutex},
    thread::JoinHandle,
    time::Duration,
};

pub struct NumericalFore {
    queue: BodyLiveForeQueue,
    control: RunControl,
    outputs: mpsc::Receiver<AcceptedValue>,
    expected: Arc<Mutex<Option<[u8; 32]>>>,
    worker: Option<JoinHandle<Result<BodyRunReport, String>>>,
    play: BodyPlayIdentity,
    body_plan: Arc<BodyPlan>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// The direct receipt must remain inline. Heap indirection would allocate
// during each verified pair, including allocation-observed offline replay.
#[allow(clippy::large_enum_variant)]
pub enum NumericalAnswer {
    Direct(VerifiedNearQuantity),
    Enclosed {
        target: IeeeF32,
        maximum_error: ExactRational,
    },
}
impl NumericalAnswer {
    pub fn maximum_error(&self) -> ExactRational {
        match self {
            Self::Direct(value) => value.maximum_error(),
            Self::Enclosed { maximum_error, .. } => *maximum_error,
        }
    }
    pub fn representation(&self) -> VerifiedNearRepresentation {
        match self {
            Self::Direct(value) => value.representation(),
            Self::Enclosed { target, .. } => VerifiedNearRepresentation::Binary32 {
                target: *target,
                rounding: Binary32Rounding::NearestTiesEven,
            },
        }
    }
}
pub struct NumericalValue<T = VerifiedNearQuantity> {
    pub value: T,
    pub canonical: Vec<u8>,
    pub play: BodyPlayIdentity,
}
struct AcceptedValue {
    value: NumericalAnswer,
    canonical: Vec<u8>,
}
struct Capture {
    output: mpsc::SyncSender<AcceptedValue>,
    expected: Arc<Mutex<Option<[u8; 32]>>>,
    verifier: NumericalVerifier,
}
impl BodyForeOutputAdapter for Capture {
    fn deliver(&mut self, output: &ExternalForeDelivery) -> Result<(), String> {
        let source = self
            .expected
            .lock()
            .map_err(|_| "numerical Fore obligation poisoned")?
            .take()
            .ok_or("numerical output has no issued input")?;
        let value = self
            .verifier
            .verify_digest(source, &output.bytes, self.verifier.limit)
            .map_err(|why| why.to_string())?;
        // Verification precedes the Fore's acceptance. The bounded producer
        // obligation is consumed before waking the caller for its next input.
        self.output
            .send(AcceptedValue {
                value,
                canonical: output.bytes.to_vec(),
            })
            .map_err(|_| "numerical Fore consumer stopped".into())
    }
}
fn error(why: impl core::fmt::Debug) -> String {
    format!("{why:?}")
}
/// Typed replay refusals stay allocation-free until a presentation boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericalPairRefusal {
    Work,
    Input(QuantityRefusal),
    Noncanonical,
    Conversion(RationalQuantityRefusal),
    Evidence(NearQuantityEvidenceRefusal),
    SourceMismatch,
    ProducerPolicy,
}

impl std::fmt::Display for NumericalPairRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Work => f.write_str(NearRefusal::Work.name()),
            Self::Input(why) => write!(f, "{why:?}"),
            Self::Noncanonical => f.write_str("noncanonical numerical input"),
            Self::Conversion(why) => write!(f, "{why:?}"),
            Self::Evidence(why) => write!(f, "{why:?}"),
            Self::SourceMismatch => f.write_str("numerical output source differs from input"),
            Self::ProducerPolicy => {
                f.write_str("numerical receipt differs from sealed producer policy")
            }
        }
    }
}

/// Reuse the installed Fore's exact admission and numerical checks offline.
pub struct NumericalVerifier {
    verifier: PreparedNearQuantityVerifier,
    enclosed: Option<Box<PreparedMathematicalNearQuantityVerifier>>,
    requested: Quantity,
    algorithm: NearQuantityAlgorithm,
    limit: RationalQuantity,
}
impl NumericalVerifier {
    pub fn prepare(plan: &Plan) -> Result<Self, String> {
        let [PlannedActivationEntry::Unary(each)] = plan.activations.as_slice() else {
            return Err("numerical Fore has no Each activation".into());
        };
        crate::flow_activation::validate_near_each(plan, each)?;
        let child = &each.selected_plan.fragments[0].placements[0];
        let [ConfigurationEntry {
            value: ConfigurationValue::Quantity(limit),
            ..
        }] = child.configuration.as_slice()
        else {
            return Err("numerical Fore has no sealed physical limit".into());
        };
        Self::from_policy(limit.value(), crate::installed_std::near_algorithm(child)?)
    }

    pub(crate) fn from_policy(
        requested: Quantity,
        algorithm: NearQuantityAlgorithm,
    ) -> Result<Self, String> {
        let limit = RationalQuantity::from_quantity(
            requested,
            &mut ExactNumericWork::new(NEAR_NUMERICAL_WORK),
        )
        .map_err(error)?;
        let verifier =
            PreparedNearQuantityVerifier::new(&conduit_semantic_catalog::near_quantity_type())
                .map_err(error)?;
        let enclosed = if algorithm == NearQuantityAlgorithm::EnclosedBinary32 {
            Some(Box::new(
                PreparedMathematicalNearQuantityVerifier::new(
                    &conduit_semantic_catalog::enclosed_near_quantity_type(),
                    crate::numerical_host::near_step::enclosed::requirements(),
                    Binary32Rounding::NearestTiesEven,
                    limit,
                    EnclosedConsumer::WORK,
                )
                .map_err(error)?,
            ))
        } else {
            None
        };
        Ok(Self {
            enclosed,
            verifier,
            limit,
            requested,
            algorithm,
        })
    }

    pub fn verify_pair(
        &mut self,
        input: &[u8],
        output: &[u8],
        consumer_limit: Option<Quantity>,
        work: &mut NumericalReplayWork,
    ) -> Result<NumericalAnswer, NumericalPairRefusal> {
        work.charge(NumericalReplayWork::PAIR)
            .map_err(|_| NumericalPairRefusal::Work)?;
        if self.enclosed.is_some() {
            if input.len() > MATHEMATICAL_QUANTITY_MAX_ENCODED_BYTES || input.first() != Some(&3) {
                return Err(NumericalPairRefusal::Noncanonical);
            }
            let mut conversion = ExactNumericWork::new(NEAR_NUMERICAL_WORK);
            let limit = match consumer_limit {
                Some(limit) => RationalQuantity::from_quantity(limit, &mut conversion)
                    .map_err(NumericalPairRefusal::Conversion)?,
                None => self.limit,
            };
            return self.verify_digest(semantic_digest(QUANTITY_INFO_ID, input), output, limit);
        }
        let quantity = Quantity::decode(input).map_err(NumericalPairRefusal::Input)?;
        if quantity.encode() != input {
            return Err(NumericalPairRefusal::Noncanonical);
        }
        let mut conversion = ExactNumericWork::new(NEAR_NUMERICAL_WORK);
        let limit = match consumer_limit {
            Some(limit) => RationalQuantity::from_quantity(limit, &mut conversion)
                .map_err(NumericalPairRefusal::Conversion)?,
            None => self.limit,
        };
        let verified =
            self.verify_digest(semantic_digest(QUANTITY_INFO_ID, input), output, limit)?;
        let NumericalAnswer::Direct(direct) = verified else {
            return Err(NumericalPairRefusal::ProducerPolicy);
        };
        if RationalQuantity::from_quantity(quantity, &mut conversion)
            .map_err(NumericalPairRefusal::Conversion)?
            != direct.source()
        {
            return Err(NumericalPairRefusal::SourceMismatch);
        }
        Ok(verified)
    }

    fn verify_digest(
        &mut self,
        source: [u8; 32],
        output: &[u8],
        limit: RationalQuantity,
    ) -> Result<NumericalAnswer, NumericalPairRefusal> {
        if let Some(reader) = &mut self.enclosed {
            let mut work = ExactNumericWork::new(EnclosedConsumer::WORK);
            let checked = reader
                .verify(output, QUANTITY_INFO_ID, Some(source), &mut work)
                .map_err(NumericalPairRefusal::Evidence)?;
            if checked.requested_limit().encode() != self.requested.encode()
                || checked.claim() != checked.projection_receipt().error()
            {
                return Err(NumericalPairRefusal::ProducerPolicy);
            }
            if limit.role() != self.limit.role() || limit.coordinate().is_negative() {
                return Err(NumericalPairRefusal::Evidence(
                    NearQuantityEvidenceRefusal::Physical,
                ));
            }
            let limit = limit
                .convert_to_unit(self.limit.unit(), &mut work)
                .map_err(NumericalPairRefusal::Conversion)?;
            if checked
                .maximum_error()
                .checked_compare(limit.coordinate(), &mut work)
                .map_err(|_| NumericalPairRefusal::Work)?
                .is_gt()
            {
                return Err(NumericalPairRefusal::Evidence(
                    NearQuantityEvidenceRefusal::InsufficientTolerance,
                ));
            }
            return Ok(NumericalAnswer::Enclosed {
                target: checked.target(),
                maximum_error: checked.maximum_error(),
            });
        }
        let verified = self
            .verifier
            .verify(
                output,
                QUANTITY_INFO_ID,
                limit,
                Some(source),
                &mut ExactNumericWork::new(NEAR_NUMERICAL_WORK),
            )
            .map_err(NumericalPairRefusal::Evidence)?;
        // A reader may tighten its own tolerance, but cannot replace the
        // original request or the selected Back even on a zero-loss result.
        if verified.requested_limit().encode() != self.requested.encode()
            || !matches!(
                (self.algorithm, verified.representation()),
                (
                    NearQuantityAlgorithm::ExactRational,
                    VerifiedNearRepresentation::ExactRational
                ) | (
                    NearQuantityAlgorithm::Binary32,
                    VerifiedNearRepresentation::Binary32 {
                        rounding: Binary32Rounding::NearestTiesEven,
                        ..
                    }
                )
            )
        {
            return Err(NumericalPairRefusal::ProducerPolicy);
        }
        Ok(NumericalAnswer::Direct(verified))
    }
}
impl NumericalFore {
    /// Consume the real installed Host and its already checked/planned Source.
    pub fn from_plan(host: StdHost, plan: Plan) -> Result<Self, String> {
        Self::start(host, plan, None)
    }
    /// Reserve one bounded CPE slot per admitted invocation before Play.
    pub fn with_projection_frames(
        host: StdHost,
        plan: Plan,
    ) -> Result<(Self, ProjectionFrames), String> {
        let frames = ProjectionFrames::prepare(&plan)?;
        let execution = Self::start(host, plan, Some(frames.clone()))?;
        Ok((execution, frames))
    }
    fn start(
        mut host: StdHost,
        plan: Plan,
        projections: Option<ProjectionFrames>,
    ) -> Result<Self, String> {
        let verifier = NumericalVerifier::prepare(&plan)?;
        let body = Body::born(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
            1,
            "sign/numerical-fore-born".into(),
        )
        .map_err(error)?;
        let wake = body
            .wake(1, "sign/numerical-fore-wake".into())
            .map_err(error)?
            .1;
        let body_plan = BodyPlan::seal(
            &wake,
            vec![BodyPlotPlan {
                plot: ResidentPlot::new(
                    plan.source_document_id.clone(),
                    plan.checked_plot_id.clone(),
                ),
                plan,
            }],
        )
        .map_err(error)?;
        let control = RunControl::default().with_projection_frames(projections);
        let queue =
            BodyLiveForeQueue::for_near_each_plan(&body_plan.plots[0].plan, control.clone(), 1)?;
        let body_plan = Arc::new(body_plan);
        let retained = Arc::clone(&body_plan);
        let producer = queue.clone();
        let run_control = control.clone();
        let (started_tx, started_rx) = mpsc::sync_channel(1);
        let (output_tx, outputs) = mpsc::sync_channel(1);
        let expected = Arc::new(Mutex::new(None));
        let capture = Capture {
            output: output_tx,
            expected: Arc::clone(&expected),
            verifier,
        };
        let worker = std::thread::Builder::new()
            .name("numerical-body-play".into())
            .stack_size(4 * 1024 * 1024)
            .spawn(move || {
                host.run_body_plan_with_live_fore_to_with_start(
                    BodyRunRequest {
                        wake: &wake,
                        plan: &body_plan,
                        control: &run_control,
                        keyboard: None,
                    },
                    &producer,
                    &mut { capture },
                    &mut Vec::new(),
                    &mut ThreadTimer,
                    |play, _| started_tx.send(play.clone()).map_err(error),
                )
            })
            .map_err(error)?;
        // Preparation is finite admitted work, before Play. Wait for its exact
        // result rather than treating a slow cold CPU as an execution timeout.
        // Every failure/panic drops the sender, so it cannot hide startup refusal.
        let play = match started_rx.recv() {
            Ok(play) => play,
            Err(why) => {
                let _ = control.request_stop(RunControlRequestId::new("numerical-start-refused")?);
                let result = worker.join().map_err(error)?;
                return Err(format!("numerical Body did not start: {why}; {result:?}"));
            }
        };
        Ok(Self {
            queue,
            control,
            outputs,
            expected,
            worker: Some(worker),
            play,
            body_plan: retained,
        })
    }
    pub fn body_plan(&self) -> &BodyPlan {
        &self.body_plan
    }
    pub fn play(&self) -> &BodyPlayIdentity {
        &self.play
    }
    pub fn execute(&mut self, value: Quantity) -> Result<NumericalValue, String> {
        self.execute_encoded(&value.encode())
    }
    pub fn execute_encoded(&mut self, bytes: &[u8]) -> Result<NumericalValue, String> {
        if self.queue.quantity_profile() == QuantityValueProfile::Mathematical {
            return Err("symbolic Near requires execute_frame".into());
        }
        let result = self.execute_frame(bytes)?;
        let NumericalAnswer::Direct(value) = result.value else {
            return Err("direct numerical output differs from selected profile".into());
        };
        Ok(NumericalValue {
            value,
            canonical: result.canonical,
            play: result.play,
        })
    }
    pub fn execute_frame(
        &mut self,
        bytes: &[u8],
    ) -> Result<NumericalValue<NumericalAnswer>, String> {
        let source = semantic_digest(QUANTITY_INFO_ID, bytes);
        {
            let mut expected = self
                .expected
                .lock()
                .map_err(|_| "numerical Fore obligation poisoned")?;
            if expected.is_some() {
                return Err("numerical Fore already has an issued input".into());
            }
            *expected = Some(source);
        }
        match self.queue.submit(bytes) {
            Ok(BodyLiveForeAdmission::Accepted { .. }) => {}
            outcome => {
                *self
                    .expected
                    .lock()
                    .map_err(|_| "numerical Fore obligation poisoned")? = None;
                return Err(format!("numerical Fore admission refused: {outcome:?}"));
            }
        }
        let accepted = match self.outputs.recv_timeout(Duration::from_secs(30)) {
            Ok(output) => output,
            Err(why) => {
                let _ = self
                    .control
                    .request_stop(RunControlRequestId::new("numerical-output-unavailable")?);
                // The caller can still finish/join and inspect the exact terminal
                // report and complete child evidence after an execution refusal.
                return Err(format!("numerical Body produced no accepted output: {why}"));
            }
        };
        Ok(NumericalValue {
            value: accepted.value,
            canonical: accepted.canonical,
            play: self.play.clone(),
        })
    }
    pub fn finish(mut self) -> Result<BodyRunReport, String> {
        if !self.queue.status().play_terminal && !self.control.stop_requested() {
            self.queue.close()?;
        }
        self.worker
            .take()
            .ok_or("numerical Body already joined")?
            .join()
            .map_err(error)?
    }
    pub fn stop(mut self) -> Result<BodyRunReport, String> {
        self.control
            .request_stop(RunControlRequestId::new("numerical-explicit-stop")?)
            .map_err(error)?;
        self.worker
            .take()
            .ok_or("numerical Body already joined")?
            .join()
            .map_err(error)?
    }
}
impl Drop for NumericalFore {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.control.request_stop(
                RunControlRequestId::new("numerical-fore-dropped").expect("static Stop identity"),
            );
            let _ = worker.join();
        }
    }
}
