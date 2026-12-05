use super::{InstalledRemoteFragment, LoweredPlanFragment};
use conduit_core::{ActivePlayId, BootId};
use conduit_kernel::scheduler::HostCallRequest;
use conduit_kernel::{BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallOutcome};
use core::fmt::Write;

fn is_vision_call(contract: &str) -> bool {
    matches!(
        contract,
        conduit_std_offers::LOCAL_VISION_MOTION_OPERATION
            | conduit_std_offers::LOCAL_VISION_OBJECTS_OPERATION
            | conduit_std_offers::LOCAL_VISION_OCR_OPERATION
            | conduit_std_offers::LOCAL_VISION_DESCRIBE_OPERATION
            | conduit_std_offers::LOCAL_VISION_EXPERIENCE_OPERATION
            | conduit_std_offers::LOCAL_VISION_TRACK_OPERATION
    )
}

pub(super) struct VisionCallIdentity {
    sequence: u64,
    run_id: String,
    clock_basis: String,
}

impl VisionCallIdentity {
    pub(super) fn prepare(
        lowered: &LoweredPlanFragment,
        play: &ActivePlayId,
        boot: &BootId,
    ) -> Option<Self> {
        lowered
            .host_calls
            .iter()
            .any(|call| is_vision_call(call.contract_id.as_str()))
            .then(|| {
                let suffix = "/monotonic";
                let mut clock_basis = String::with_capacity(boot.as_str().len() + suffix.len());
                clock_basis.push_str(boot.as_str());
                clock_basis.push_str(suffix);
                Self {
                    sequence: 0,
                    run_id: String::with_capacity(play.as_str().len() + 64),
                    clock_basis,
                }
            })
    }

    fn advance(&mut self, play: &ActivePlayId, node: conduit_kernel::NodeId) -> Result<(), String> {
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| "remote Vision request sequence exhausted".to_string())?;
        self.run_id.clear();
        write!(
            self.run_id,
            "{}/node-{}/request-{}",
            play.as_str(),
            node.0,
            self.sequence
        )
        .map_err(|_| "remote Vision run identity exceeded admitted storage".to_string())
    }
}

impl InstalledRemoteFragment {
    pub fn complete_vision_host_call(
        &mut self,
        request: HostCallRequest,
        vision: Option<&mut crate::hosted_vision::FiniteHostedVisionBase>,
        observed_at_micros: u64,
    ) -> Result<bool, String> {
        let operation = self
            .lowered
            .host_calls
            .iter()
            .find(|operation| operation.node == request.node && operation.call == request.call)
            .ok_or_else(|| "remote host request has no lowered contract identity".to_string())?;
        let contract = operation.contract_id.as_str();
        if !is_vision_call(contract) {
            return Ok(false);
        }
        let identity = self
            .vision_call_identity
            .as_mut()
            .ok_or("remote Vision request has no prepared call identity")?;
        let play = self
            .provider_play_id
            .as_ref()
            .ok_or("remote Vision request has no prepared Play identity")?;
        identity.advance(play, request.node)?;
        let input = self
            .scheduler
            .host_value(request.input.value)
            .map_err(|error| format!("read remote Vision host input: {error:?}"))?;
        let encoded = if contract == conduit_std_offers::LOCAL_VISION_TRACK_OPERATION {
            self.vision_tracker
                .as_mut()
                .ok_or_else(|| "remote Vision tracker was not prepared".to_string())?
                .process(
                    input,
                    observed_at_micros,
                    &identity.clock_basis,
                    &identity.run_id,
                )
                .map(Some)
                .map_err(|_| crate::hosted_vision::HostedVisionRefusal::InvalidOutput)
        } else {
            let vision =
                vision.ok_or_else(|| "remote Vision request has no admitted Base".to_string())?;
            if contract == conduit_std_offers::LOCAL_VISION_MOTION_OPERATION {
                vision
                    .execute_motion(
                        input,
                        &identity.run_id,
                        observed_at_micros,
                        &identity.clock_basis,
                    )
                    .map(Some)
            } else if contract == conduit_std_offers::LOCAL_VISION_OCR_OPERATION {
                vision
                    .execute_ocr(
                        input,
                        &identity.run_id,
                        observed_at_micros,
                        &identity.clock_basis,
                    )
                    .map(Some)
            } else if contract == conduit_std_offers::LOCAL_VISION_DESCRIBE_OPERATION {
                vision.execute_describe(
                    input,
                    &identity.run_id,
                    observed_at_micros,
                    &identity.clock_basis,
                )
            } else if contract == conduit_std_offers::LOCAL_VISION_EXPERIENCE_OPERATION {
                vision.execute_experience(input)
            } else {
                vision
                    .execute_objects(
                        input,
                        &identity.run_id,
                        observed_at_micros,
                        &identity.clock_basis,
                    )
                    .map(Some)
            }
        };
        let maximum_output_bytes = operation.binding.maximum_output_bytes;
        let outcome = match encoded {
            Ok(Some(encoded)) => {
                let value = self
                    .scheduler
                    .store_host_value(encoded)
                    .map_err(|error| format!("store remote Vision result: {error:?}"))?;
                HostCallOutcome {
                    disposition: HostCallDisposition::Completed,
                    output: Some(
                        BoundedValueRef::new(value, maximum_output_bytes)
                            .map_err(|error| format!("bound remote Vision result: {error:?}"))?,
                    ),
                    failure: None,
                }
            }
            Ok(None) => HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
            Err(_) => HostCallOutcome {
                disposition: HostCallDisposition::Failed,
                output: None,
                failure: Some(Failure {
                    code: FailureCode::HostCallFailed,
                    detail: 1,
                }),
            },
        };
        self.complete_host_call(request, outcome)?;
        Ok(true)
    }
}
