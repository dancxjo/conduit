//! Terminal cleanup for the exact remote fragment and its admitted work.
use super::*;
use conduit_wire::SessionMessage;

impl InstalledRemoteFragment {
    pub fn cancel(&mut self) -> Result<(), String> {
        let playback_stop = self.stop_playback_sessions();
        self.pending_body_context = None;
        self.microphone_pcm_capture.take();
        self.pending_whisper_window.take();
        self.whisper_window_worker.take();
        for host in self.speech_window_hosts.iter_mut().flatten() {
            host.cancel();
        }
        for host in self.speech_result_stream_hosts.iter_mut().flatten() {
            host.cancel();
        }
        for host in self.generated_speech_commit_hosts.iter_mut().flatten() {
            host.cancel();
        }
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        self.ryan.clear();
        self.model_output_buffer.clear();
        self.text_output_buffer.clear();
        self.scheduler
            .cancel()
            .map_err(|error| format!("cancel remote std fragment: {error:?}"))?;
        self.deadlines.clear();
        playback_stop
    }

    /// Records an exact admitted Line failure before cancelling kernel work.
    /// A malformed zero code leaves both the session and kernel unchanged.
    pub fn fail_remote_line(
        &mut self,
        endpoint: RemoteEndpointId,
        code: u16,
    ) -> Result<(), String> {
        let session = self
            .sessions
            .get_mut(endpoint)
            .ok_or_else(|| "remote Line failure names no admitted endpoint".to_string())?;
        let binding = session.binding().clone();
        session
            .machine_mut()
            .admit_outbound(binding.frame(SessionMessage::Failed { code }))
            .map_err(|error| format!("record remote Line failure: {error:?}"))?;
        self.cancel()
    }
}
