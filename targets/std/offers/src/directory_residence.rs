//! Explicit local directory custody selectors, not protection or disk admission.

/// Local filesystem directory used for Body-lived State by the selected caller.
pub const BODY_STATE_DIRECTORY_BASE: &str = "storage/body-state-directory";
/// Linux directory custody driver; does not promise encryption or power-loss safety.
pub const BODY_STATE_DIRECTORY_DRIVER: &str = "hosted/body-state-directory@1";
/// Linux JSON directory custody driver for the existing exact snapshot Base.
pub const JSON_SNAPSHOT_DIRECTORY_DRIVER: &str = "hosted/json-snapshot-directory@1";
