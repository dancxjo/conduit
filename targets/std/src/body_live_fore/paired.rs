//! Two exact live input Fores sharing one Body Play and stop control.
use super::*;

impl BodyLiveForeQueue {
    /// Returns the Body ingress handle (which submits committed speech) and
    /// its separately addressable PCM producer handle. Close each on its own.
    pub fn for_conversation_audio_plan(
        plan: &Plan,
        control: RunControl,
        speech_slots: usize,
        maximum_turns: u16,
        pcm_slots: usize,
    ) -> Result<(Self, Self), String> {
        let mut speech = Self::prepare_committed_speech_flow(
            plan,
            control.clone(),
            speech_slots,
            maximum_turns,
            2,
        )?;
        let pcm = Self::prepare_pcm_flow(plan, control, pcm_slots, 2)?;
        speech.peer = Some(Box::new(pcm.clone()));
        Ok((speech, pcm))
    }

    /// Admit a bounded capture window and a separately addressed reply PCM flow.
    pub fn for_capture_and_reply_plan(
        plan: &Plan,
        control: RunControl,
        capture_slots: usize,
        maximum_capture_blocks: u16,
        reply_slots: usize,
    ) -> Result<(Self, Self), String> {
        let mut capture = Self::prepare_speech_window_flow(
            plan,
            control.clone(),
            capture_slots,
            maximum_capture_blocks,
            2,
        )?;
        let reply = Self::prepare_pcm_flow(plan, control, reply_slots, 2)?;
        capture.peer = Some(Box::new(reply.clone()));
        Ok((capture, reply))
    }

    /// Admit successive delimited speech windows and a separate reply PCM Flow.
    pub fn for_recognition_windows_and_reply_plan(
        plan: &Plan,
        control: RunControl,
        window_slots: usize,
        maximum_windows: u16,
        reply_slots: usize,
    ) -> Result<(Self, Self), String> {
        let mut windows = Self::prepare_recognition_windows_flow(
            plan,
            control.clone(),
            window_slots,
            maximum_windows,
            2,
        )?;
        let reply = Self::prepare_pcm_flow(plan, control, reply_slots, 2)?;
        windows.peer = Some(Box::new(reply.clone()));
        Ok((windows, reply))
    }

    /// Pair explicit converted microphone requests with independently bounded reply PCM.
    pub fn for_microphone_requests_and_reply_plan(
        plan: &Plan,
        control: RunControl,
        request_slots: usize,
        maximum_requests: u16,
        reply_slots: usize,
    ) -> Result<(Self, Self), String> {
        let mut capture = Self::prepare_microphone_clip_sequence_flow(
            plan,
            control.clone(),
            request_slots,
            maximum_requests,
            2,
        )?;
        let reply = Self::prepare_pcm_flow(plan, control, reply_slots, 2)?;
        capture.peer = Some(Box::new(reply.clone()));
        Ok((capture, reply))
    }

    pub(crate) fn peer(&self) -> Option<&Self> {
        self.peer.as_deref()
    }

    pub(crate) fn mark_play_terminal(&self) {
        let mut state = self.state.lock().expect("live Fore queue lock poisoned");
        state.play_terminal = true;
        drop(state);
        self.control.signal_activity();
        if let Some(peer) = &self.peer {
            peer.mark_play_terminal();
        }
    }

    pub(crate) fn mark_play_started(&self) {
        let mut state = self.state.lock().expect("live Fore queue lock poisoned");
        state.play_started = true;
        state.started_at = Some(Instant::now());
        drop(state);
        self.control.signal_activity();
        if let Some(peer) = &self.peer {
            peer.mark_play_started();
        }
    }

    pub(crate) fn matches_plan(&self, plan: &Plan, control: &RunControl) -> bool {
        self.peer
            .as_deref()
            .is_none_or(|peer| peer.matches_plan(plan, control))
            && self.plan_id == plan.plan_id
            && self.control.same_source(control)
            && plan.fragments.len() == 1
            && plan.fragments[0]
                .fore_ports
                .iter()
                .any(|port| port == &self.port)
    }
}
