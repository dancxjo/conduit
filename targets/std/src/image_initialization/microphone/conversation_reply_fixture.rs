//! Observe two replies without opening a second capture or Plan.
#[derive(Default)]
pub(super) struct Replies {
    pub(super) frames: u64,
    pcm: Vec<u8>,
    #[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
    observed: TurnObservations,
}

#[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
#[derive(Default)]
struct TurnObservations {
    recognized: usize,
    reply: Option<String>,
    voiced: bool,
    completed: usize,
    starting_frame: u64,
}

impl Replies {
    #[cfg(all(feature = "native-model-backing", target_env = "gnu"))]
    pub(super) fn poll(
        &mut self,
        play: &mut crate::AdmittedRemoteFragment,
        root: &std::path::Path,
        first_question: &str,
    ) -> bool {
        use conduit_core::ConnectionTrack;
        use conduit_plot::rust_binding::NativeRustBinding;
        let track = ConnectionTrack::Payload;
        let runtime = play.runtime_mut();
        if let Some(result) = runtime.take_external_fore("turns", track).unwrap() {
            let turn = conduit_tongues::CommittedClipTurn::decode(&result.bytes).unwrap();
            let expected = [first_question, "Pete, what did I just ask you?"];
            assert_eq!(turn.message().text, expected[self.observed.recognized]);
            println!("Whisper committed {:?}", turn.message().text);
            self.observed.recognized += 1;
        }
        if let Some(result) = runtime.take_external_fore("reply", track).unwrap() {
            assert!(self.observed.reply.is_none());
            let reply = core::str::from_utf8(&result.bytes).unwrap().to_owned();
            assert!(!reply.trim().is_empty());
            self.observed.reply = Some(reply);
        }
        if let Some(result) = runtime.take_external_fore("audio", track).unwrap() {
            let (header, bytes) =
                conduit_audio::PcmFrameHeader::decode_frame(&result.bytes).unwrap();
            assert_eq!(header.start_frame(), self.frames);
            assert_eq!(header.sample_rate_hz(), 22050);
            assert!(!header.discontinuity());
            self.frames += u64::from(header.frame_count());
            self.observed.voiced |= bytes.iter().any(|&byte| byte != 0);
            self.pcm.extend_from_slice(bytes);
        }
        let expected_speaker_frames = (self.frames * 48000).div_ceil(22050);
        let actual_speaker_frames = runtime
            .playback_reports()
            .next()
            .unwrap()
            .1
            .metrics
            .frames_committed;
        assert!(actual_speaker_frames <= expected_speaker_frames);
        if self.observed.voiced
            && !runtime.has_pending_ryan_pcm()
            && actual_speaker_frames == expected_speaker_frames
        {
            let reply = self
                .observed
                .reply
                .take()
                .expect("audio follows generated reply");
            self.observed.completed += 1;
            assert_eq!(self.observed.recognized, self.observed.completed);
            println!(
                "same Play reply {} {reply:?} emitted {} Ryan frames; speaker committed {actual_speaker_frames} cumulative frames",
                self.observed.completed,
                self.frames - self.observed.starting_frame,
            );
            if self.observed.completed == 2 {
                return true;
            }
            self.observed.starting_frame = self.frames;
            self.observed.voiced = false;
            std::fs::write(root.join("second-turn"), []).unwrap();
        }
        false
    }

    pub(super) fn save_pcm(&self) {
        if let Some(path) = std::env::var_os("PETE_REPLAY_REPLY_PCM") {
            std::fs::write(path, &self.pcm).unwrap();
        }
    }
}
