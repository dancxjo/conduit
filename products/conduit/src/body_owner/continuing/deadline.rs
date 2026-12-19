//! Finite timer for the active service Run.
use super::*;

pub(super) const SERVICE_DEADLINE_REQUEST: &str = "owner/service-deadline";

pub(super) fn service_deadline_timer(until: Instant, control: RunControl) -> DeadlineTimer {
    DeadlineTimer {
        until,
        stop_request: SERVICE_DEADLINE_REQUEST,
        control,
    }
}
