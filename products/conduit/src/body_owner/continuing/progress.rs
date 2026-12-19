//! Advance Started, live Face custody, and terminal ownership in order.
use super::*;

impl LocalWorker {
    pub(crate) fn progress(&mut self, owner: &mut Owner, root: &Path) -> Result<bool, String> {
        match self.started.try_recv() {
            Ok((play, wake)) => {
                let result = startup::retain_acknowledgment(owner, root, play, wake);
                if let Some(acknowledge) = self.acknowledge.take() {
                    let status = result.as_ref().map(|_| ()).map_err(Clone::clone);
                    let _ = acknowledge.send(result);
                    status?;
                    owner.runtime_patchbay = self.patchbay.clone();
                } else {
                    return Err("Body owner received duplicate Started acknowledgment".into());
                }
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
        }
        if !self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            self.faces.progress(owner)?;
            if let Some(chat) = &self.chat {
                chat.progress(owner)?;
            }
            return Ok(false);
        }
        owner.runtime_patchbay = None;
        owner.patchbay_inspection = false;
        owner.runtime_face_inspection = false;
        owner.runtime_face_library = false;
        let retired_face = owner.runtime_face.take().is_some();
        let retired_clock = owner.runtime_clock_face.take().is_some();
        let retired_chat = owner.runtime_chat.take().is_some();
        if retired_face || retired_clock || retired_chat {
            owner.advance_runtime_face_revision()?;
        }
        let (host, result, output) = self
            .thread
            .take()
            .expect("finished worker has a join handle")
            .join()
            .map_err(|_| "Body Play worker panicked; owner service must restart".to_string())?;
        owner.host.restore_after_play(host)?;
        let accepted_stop = self.control.accepted_stop_request();
        let clean_deadline = accepted_stop.as_ref().map(RunControlRequestId::as_str)
            == Some(SERVICE_DEADLINE_REQUEST)
            && result.as_ref().is_ok_and(|report| {
                let report = report.report();
                matches!(
                    report.terminal,
                    conduit_core::TerminalDisposition::Cancelled { .. }
                ) && report.failure.is_none()
                    && report.kernel_failure.is_none()
                    && report.cleanup_failure.is_none()
            });
        owner.retain_finished(root, result, output, accepted_stop.as_ref())?;
        self.retained_deadline = clean_deadline;
        Ok(true)
    }

    pub(crate) fn request_lull(&self) -> Result<(), String> {
        self.control
            .request_stop(RunControlRequestId::new("owner/service-lull")?)
            .map_err(|_| "Body Play already has a stop request".into())
    }
}
