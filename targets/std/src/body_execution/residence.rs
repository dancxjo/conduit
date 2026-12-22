//! Explicit selected file residences for one ordinary Body kernel.
use super::*;

/// Optional comparison against the sole selected durable State. A match
/// only constrains recovery. It conveys no read or write authority.
#[derive(Clone, Copy)]
pub enum StatePrecondition<'a> {
    Absent,
    Exact(&'a [u8]),
}

/// Root-retained realization custody, never authored storage or producer ACK.
/// Current history is a per-port lifetime bound, independent of Cord queues.
#[derive(Clone, Copy)]
pub struct BodyExecutionResidence<'a> {
    pub state_precondition: Option<StatePrecondition<'a>>,
    pub state_root: &'a Path,
    #[cfg(target_os = "linux")]
    pub json_snapshot: Option<&'a crate::json_snapshot_file::SelectedJsonSnapshotResidence>,
    /// Root-selected digest of the one authenticated chunk eligible for recovery.
    #[cfg(target_os = "linux")]
    pub recording_recovery_digest: Option<[u8; 32]>,
    pub current_output_capacity: u16,
}
impl BodyExecutionResidence<'_> {
    pub(crate) fn validate(&self) -> Result<(), String> {
        crate::host_execution::validate_current_output_capacity(self.current_output_capacity)?;
        let path = self
            .state_root
            .to_str()
            .ok_or("Body State path is not UTF8")?;
        if path.is_empty() || path.len() > 1024 || !self.state_root.is_absolute() {
            return Err(
                "Body State residence requires an explicit absolute path of at most 1024 bytes"
                    .into(),
            );
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub(crate) struct ResidenceContext<'a, 'b> {
    pub(crate) selection: BodyExecutionResidence<'a>,
    pub(crate) body: &'b conduit_body::BodyId,
    pub(crate) play_sequence: u64,
    #[cfg(target_os = "linux")]
    pub(crate) owner: &'b crate::image_initialization::InitialBodyResidence,
}
impl StdHost {
    /// Execute the exact selected IMAGE through BodyKernel with Root-supplied
    /// residences and finite typed inputs. Body identity comes from validated
    /// Wake/BodyPlan; no alternate Body, storage discovery or ACK is inferred.
    #[allow(clippy::too_many_arguments)]
    pub fn run_selected_image_body_plan_with_residence_to_with_start<W: Write, T: TimerAdapter, F>(
        &mut self,
        request: BodyRunRequest<'_>,
        residence: BodyExecutionResidence<'_>,
        inputs: &[ExternalForeInput],
        fore: &mut dyn BodyForeOutputAdapter,
        output: &mut W,
        timer: &mut T,
        started: F,
    ) -> Result<ImageBodyRunReport, String>
    where
        F: FnMut(&BodyPlayIdentity, &Wake) -> Result<(), String>,
    {
        residence.validate()?;
        if !self.kernel_resources.has_image_bounds() {
            return Err("selected Body residences require an IMAGE-bound Host".into());
        }
        let mut custody = None;
        let report = self.run_body_plan_to_with_start_and_clock_and_creche(
            request,
            output,
            timer,
            None,
            None,
            Some((inputs, false, fore)),
            None,
            None,
            None,
            None,
            started,
            Some(&mut custody),
            None,
            Some(residence),
        )?;
        Ok(ImageBodyRunReport {
            report,
            _memory: custody.ok_or("selected Body residence result lost its IMAGE custody")?,
        })
    }
}
