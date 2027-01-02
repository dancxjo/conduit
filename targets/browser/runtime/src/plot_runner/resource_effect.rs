//! Storage effects beneath the existing browser scheduler. No scheduling policy.
use super::*;
use crate::resource_snapshot::{
    PreparedSnapshotRecord, SnapshotRefusal, SnapshotValueRefusal, TypedSnapshotOperation,
    PUBLISH_OPERATION, READ_OPERATION,
};
use conduit_core::{AuthorityBinding, PlannedGear};
use conduit_kernel::{Failure, FailureCode};

pub(super) struct SnapshotState {
    record: PreparedSnapshotRecord,
    operation: TypedSnapshotOperation,
    authority: AuthorityBinding,
    pending: Option<HostCallRequest>,
}
impl SnapshotState {
    pub(super) fn prepare(placement: &PlannedGear) -> Result<Self, String> {
        let (operation, reference) =
            TypedSnapshotOperation::prepare(placement, conduit_web::JSON_TEXT_INFO_ID)
                .map_err(debug_error)?;
        let record = PreparedSnapshotRecord::prepare(placement, &reference).map_err(debug_error)?;
        Ok(Self {
            record,
            operation,
            authority: placement.authority[0].clone(),
            pending: None,
        })
    }
}
pub(super) fn matches(contract: &str) -> bool {
    matches!(contract, PUBLISH_OPERATION | READ_OPERATION)
}

pub(super) fn begin(
    scheduler: &mut TourScheduler,
    placement: &PlannedGear,
    request: HostCallRequest,
) -> Result<Option<PendingHostEffect>, String> {
    if !scheduler.host_call_is_pending(request) {
        return Err("snapshot request is no longer pending in the kernel".into());
    }
    let input = scheduler
        .kernel
        .host_value(request.input.value)
        .map_err(debug_error)?;
    let state = scheduler
        .snapshots
        .get_mut(usize::from(request.node.0))
        .and_then(Option::as_mut)
        .ok_or("snapshot was not prepared")?;
    if state.pending.is_some() {
        return Err("snapshot already retains an outstanding request".into());
    }
    let publish = state.operation.is_publish();
    let contract = if publish {
        PUBLISH_OPERATION
    } else {
        READ_OPERATION
    };
    if !matches!(placement.host_calls.as_slice(), [call] if call.contract_id.as_str() == contract) {
        return Err("snapshot operation differs from its prepared placement".into());
    }
    let failure = state
        .operation
        .validate_input(input, conduit_web::validate_json_text)
        .map_err(typed_failure)
        .and_then(|()| {
            if publish {
                state
                    .record
                    .publication(&state.authority, input)
                    .map(|_| ())
            } else {
                state.record.check_read_binding(&state.authority)
            }
            .map_err(snapshot_failure)
        })
        .err();
    if let Some(failure) = failure {
        scheduler
            .complete_host_call(
                request.node,
                request.request,
                HostCallOutcome {
                    disposition: HostCallDisposition::Failed,
                    output: None,
                    failure: Some(failure),
                },
            )
            .map_err(debug_error)?;
        return Ok(None);
    }
    state.pending = Some(request);
    Ok(Some(PendingHostEffect {
        request,
        effect: BrowserHostEffect::Snapshot { publish },
    }))
}

#[derive(serde::Serialize)]
pub(in crate::plot_runner) struct StorageRequest<'a> {
    pub effect_kind: &'static str,
    pub key: &'a str,
    pub record: Option<&'a [u8]>,
}

pub(in crate::plot_runner) fn describe<'a>(
    scheduler: &'a TourScheduler,
    pending: &PendingHostEffect,
) -> Result<StorageRequest<'a>, String> {
    let BrowserHostEffect::Snapshot { publish } = pending.effect else {
        return Err("not a snapshot request".into());
    };
    let state = scheduler
        .snapshots
        .get(usize::from(pending.request.node.0))
        .and_then(Option::as_ref)
        .ok_or("snapshot was not prepared")?;
    if state.pending != Some(pending.request) || publish != state.operation.is_publish() {
        return Err("snapshot request is stale or mismatched".into());
    }
    if !scheduler.host_call_is_pending(pending.request) {
        return Err("snapshot request is no longer pending in the kernel".into());
    }
    Ok(StorageRequest {
        effect_kind: if publish {
            "resource-publish"
        } else {
            "resource-read"
        },
        key: state.record.storage_key(),
        record: if publish {
            state.record.candidate_record()
        } else {
            None
        },
    })
}

/// Acknowledgement completes the original kernel request. Failed storage cannot
/// emit a successful ResourceRef; read bytes must validate before entering a Cord.
pub(in crate::plot_runner) fn complete(
    scheduler: &mut TourScheduler,
    pending: &PendingHostEffect,
    result: Result<Option<&[u8]>, Failure>,
) -> Result<HostCallOutcome, String> {
    let BrowserHostEffect::Snapshot { publish } = pending.effect else {
        return Err("not a snapshot request".into());
    };
    let state = scheduler
        .snapshots
        .get(usize::from(pending.request.node.0))
        .and_then(Option::as_ref)
        .ok_or("snapshot was not prepared")?;
    if state.pending != Some(pending.request) || publish != state.operation.is_publish() {
        return Err("snapshot request is stale or mismatched".into());
    }
    if !scheduler.host_call_is_pending(pending.request) {
        return Err("snapshot request is no longer pending in the kernel".into());
    }
    let result = result.and_then(|record| {
        let content = match (publish, record) {
            (false, Some(record)) => Some(
                state
                    .record
                    .restore(&state.authority, record)
                    .map_err(snapshot_failure)?,
            ),
            (_, record) => record,
        };
        state
            .operation
            .complete(content, conduit_web::validate_json_text)
            .map_err(typed_failure)
    });
    let maximum_output_bytes = state.operation.maximum_output_bytes();
    let outcome = match result {
        Ok(bytes) => HostCallOutcome {
            disposition: HostCallDisposition::Completed,
            output: Some(
                BoundedValueRef::new(
                    scheduler
                        .kernel
                        .store_host_value(bytes)
                        .map_err(debug_error)?,
                    maximum_output_bytes,
                )
                .map_err(debug_error)?,
            ),
            failure: None,
        },
        Err(failure) => HostCallOutcome {
            disposition: HostCallDisposition::Failed,
            output: None,
            failure: Some(failure),
        },
    };
    let output = outcome.output.map(|value| value.value);
    let completion =
        scheduler.complete_host_call(pending.request.node, pending.request.request, outcome);
    if completion.is_ok() {
        retire(scheduler, pending);
    } else if let Some(output) = output {
        scheduler.discard_host_value(output).map_err(debug_error)?;
    }
    completion.map_err(debug_error)?;
    Ok(outcome)
}

/// Release only the exact snapshot request after the caller settles it in the kernel.
pub(in crate::plot_runner) fn retire(scheduler: &mut TourScheduler, pending: &PendingHostEffect) {
    let BrowserHostEffect::Snapshot { publish } = pending.effect else {
        return;
    };
    if let Some(state) = scheduler
        .snapshots
        .get_mut(usize::from(pending.request.node.0))
        .and_then(Option::as_mut)
        .filter(|state| {
            state.pending == Some(pending.request) && state.operation.is_publish() == publish
        })
    {
        state.pending = None;
    }
}

fn typed_failure(error: SnapshotValueRefusal<conduit_web::JsonRefusal>) -> Failure {
    match error {
        SnapshotValueRefusal::WrongReference => Failure {
            code: FailureCode::InvalidInput,
            detail: 208,
        },
        SnapshotValueRefusal::InvalidContent(error) => Failure {
            code: FailureCode::InvalidInput,
            detail: error as u16,
        },
        SnapshotValueRefusal::WrongCompletion => Failure {
            code: FailureCode::HostCallFailed,
            detail: 209,
        },
    }
}

fn snapshot_failure(error: SnapshotRefusal) -> Failure {
    let detail = match error {
        SnapshotRefusal::InvalidBinding => 200,
        SnapshotRefusal::ForeignHost => 201,
        SnapshotRefusal::StaleBoot => 202,
        SnapshotRefusal::UnsupportedLifetime => 203,
        SnapshotRefusal::AuthorityDenied => 204,
        SnapshotRefusal::Reference(_) => 205,
        SnapshotRefusal::WrongAccess => 206,
        SnapshotRefusal::ContentExtent => 207,
        SnapshotRefusal::CorruptRecord => 208,
        SnapshotRefusal::UnsupportedExpiry => 210,
        SnapshotRefusal::LocalReference(_) => 211,
    };
    Failure {
        code: FailureCode::HostCallFailed,
        detail,
    }
}
