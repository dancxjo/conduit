//! Bridge authenticated wire transitions to the original remote kernel.
use super::*;
use crate::remote_cord_sessions::{MemberCordEvent, RemoteCordSession};

pub(crate) struct BorrowedCordOffer<'a> {
    pub(crate) session: &'a mut RemoteCordSession,
    pub(crate) sequence: u64,
    pub(crate) payload: &'a [u8],
}

impl InstalledRemoteFragment {
    pub(crate) fn borrow_egress_frame(
        &mut self,
        endpoint: RemoteEndpointId,
    ) -> Result<Option<BorrowedCordOffer<'_>>, String> {
        let Some((_, offer)) = self.egress_offer(endpoint)? else {
            return Ok(None);
        };
        let payload = self
            .scheduler
            .host_value(offer.value)
            .map_err(|e| format!("read protected kernel offer: {e:?}"))?;
        let session = self
            .sessions
            .get_mut(endpoint)
            .ok_or("protected kernel session is absent")?;
        Ok(Some(BorrowedCordOffer {
            session,
            sequence: offer.sequence,
            payload,
        }))
    }

    pub fn egress_terminal(&mut self, endpoint: RemoteEndpointId) -> Result<bool, String> {
        Ok(self.egress_terminal_disposition(endpoint)?.is_some())
    }
    pub fn egress_terminal_disposition(
        &mut self,
        endpoint: RemoteEndpointId,
    ) -> Result<Option<conduit_kernel::RemoteTerminalDisposition>, String> {
        use conduit_kernel::{KernelEventKind, SignQuery};
        if self
            .kernel_signs()
            .contains_kind(KernelEventKind::RunCancelled)
        {
            return Err("cancelled member fragment has no normal input terminal".into());
        }
        let cord = self.endpoint_cord(endpoint, RemoteCordDirection::Egress)?;
        self.scheduler
            .remote_egress_terminal_disposition(endpoint, cord)
            .map_err(|error| format!("complete remote std output: {error:?}"))
    }
    pub fn egress_abnormal_terminal(
        &self,
        endpoint: RemoteEndpointId,
    ) -> Result<Option<Vec<u8>>, String> {
        self.egress_abnormal_value(endpoint)
            .map(|terminal| terminal.map(|value| value.as_slice().to_vec()))
    }

    pub(crate) fn egress_abnormal_value(
        &self,
        endpoint: RemoteEndpointId,
    ) -> Result<Option<conduit_kernel::CanonicalValue>, String> {
        let cord = self.endpoint_cord(endpoint, RemoteCordDirection::Egress)?;
        self.scheduler
            .remote_egress_abnormal_terminal(endpoint, cord)
            .map_err(|error| format!("read remote std abnormal terminal: {error:?}"))
    }

    pub(crate) fn apply_member_cord_frame(
        &mut self,
        endpoint: RemoteEndpointId,
        message: SessionMessage<'_>,
    ) -> Result<MemberCordEvent, String> {
        use MemberCordEvent as Event;
        Ok(match message {
            SessionMessage::Hello(_) => Event::Hello,
            SessionMessage::Ready => Event::Ready,
            SessionMessage::Offered { sequence, payload } => {
                Event::Ingress(self.admit_ingress(endpoint, sequence, payload)?)
            }
            SessionMessage::Pressure { sequence } => Event::Pressure { sequence },
            SessionMessage::Accepted { sequence } => {
                let cord = self.endpoint_cord(endpoint, RemoteCordDirection::Egress)?;
                self.accept_egress_identity(&RemoteValueIdentity {
                    endpoint,
                    cord,
                    sequence,
                })?;
                Event::Accepted { sequence }
            }
            SessionMessage::Delivered { sequence } => {
                let cord = self.endpoint_cord(endpoint, RemoteCordDirection::Egress)?;
                self.deliver_egress_identity(&RemoteValueIdentity {
                    endpoint,
                    cord,
                    sequence,
                })?;
                Event::Delivered { sequence }
            }
            SessionMessage::InputClosed { final_sequence } => {
                self.close_ingress(endpoint)?;
                Event::InputClosed { final_sequence }
            }
            SessionMessage::InputAbnormal {
                final_sequence,
                terminal,
            } => {
                self.close_ingress_abnormal(endpoint, terminal)?;
                Event::InputAbnormal { final_sequence }
            }
            SessionMessage::Cancelled { code } => {
                self.cancel()?;
                Event::Cancelled { code }
            }
            SessionMessage::Failed { code } => {
                self.cancel()?;
                Event::Failed { code }
            }
            SessionMessage::Terminal {
                disposition,
                final_sequence,
            } => Event::Terminal {
                disposition,
                final_sequence,
            },
        })
    }
}

impl InstalledRemoteFragment {
    pub fn cancel(&mut self) -> Result<(), String> {
        if let Some(work) = &mut self.inference {
            work.stop();
        }
        self.pending_body_context = None;
        self.pending_whisper_clip = None;
        for host in self.speech_window_hosts.iter_mut().flatten() {
            host.cancel();
        }
        for host in self.speech_result_stream_hosts.iter_mut().flatten() {
            host.cancel();
        }
        for host in self.generated_speech_commit_hosts.iter_mut().flatten() {
            host.cancel();
        }
        self.model_output_buffer.clear();
        self.text_output_buffer.clear();
        self.scheduler
            .cancel()
            .map_err(|error| format!("cancel remote std fragment: {error:?}"))?;
        self.deadlines.clear();
        Ok(())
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
