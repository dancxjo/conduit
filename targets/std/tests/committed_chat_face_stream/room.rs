//! Opt-in physical fixture. The observer reports drained PCM bytes only.
//! It cannot issue a Conduit playback receipt or submit Chat text.
use super::{
    recognized_input::controlled::{self, PreparedTurn},
    *,
};
use conduit_std_host as host;
use conduit_std_host::spoken_face_mask::SpokenFaceSession;
use std::{io::Write, os::unix::net::UnixStream};

#[derive(Clone, Copy)]
pub(super) enum Source {
    Regression,
    ContextTrial,
    Readdress,
    Participant,
}

pub(super) struct Capture {
    pub turn: PreparedTurn,
    pub source: Source,
}

#[path = "whisper_adapter.rs"]
mod equipment;
#[path = "room_capture.rs"]
mod room_capture;
pub(super) use room_capture::drain;
use room_capture::{Listen, RoomInput};

pub(super) struct Room {
    source: Source,
    input: RoomInput,
    pub stream: UnixStream,
    pub readings: usize,
}
impl Room {
    pub(super) fn read_initial(&mut self, text: &str) -> Result<(), String> {
        if self.readings != 0 || !(1..=1024).contains(&text.len()) {
            return Err("invalid initial readout".into());
        }
        // Turn zero is reserved for a deterministic reading, never a Chat commit.
        let mut header = [0; 12];
        header[8..].copy_from_slice(&(text.len() as u32).to_le_bytes());
        self.stream
            .write_all(&header)
            .and_then(|_| self.stream.write_all(text.as_bytes()))
            .map_err(|e| e.to_string())?;
        let bytes = drain(&mut self.stream, ChatReplyPosition { turn: 0, index: 0 })?;
        self.readings += 1;
        eprintln!("initial Mask readout drained ({bytes} PCM bytes)");
        Ok(())
    }

    pub(super) fn turns(&self) -> u16 {
        match self.source {
            Source::Regression => 2,
            Source::ContextTrial => 4,
            Source::Readdress => 3,
            Source::Participant => {
                let turns = std::env::var("CONDUIT_PROOF_ROOM_TURNS")
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!((2..=conduit_ai::MAXIMUM_GENERATED_TURNS).contains(&turns));
                turns
            }
        }
    }

    pub(super) fn connect(source: Source) -> Self {
        let stream =
            UnixStream::connect(std::env::var_os("CONDUIT_PROOF_ROOM_SOCKET").unwrap()).unwrap();
        let timeout = Some(Duration::from_secs(25));
        stream.set_read_timeout(timeout).unwrap();
        stream.set_write_timeout(timeout).unwrap();
        Self {
            source,
            stream,
            input: RoomInput::new(equipment::whisper_adapter()),
            readings: 0,
        }
    }
    pub(super) fn address(&mut self, names: &conduit_text::AddressSet) -> Capture {
        if !matches!(self.source, Source::Participant | Source::Readdress) {
            return self
                .interval(Listen::Address, false)
                .expect("missing initial address");
        }
        self.await_address(false, names)
    }

    fn await_address(&mut self, reopen: bool, names: &conduit_text::AddressSet) -> Capture {
        for attempt in 0..if reopen { 2 } else { 3 } {
            let interval = self.interval(Listen::Address, reopen || attempt > 0);
            if matches!(self.source, Source::Readdress) && reopen && attempt == 0 {
                let ambient = interval.as_ref().expect("missing ambient cue");
                super::recognized_input::verify_unaddressed_cue(&ambient.turn);
            }
            if let Some(capture) = interval {
                if super::recognized_input::has_address(&capture.turn, names) {
                    return capture;
                }
                eprintln!("No qualified address. No Chat input submitted.");
            }
        }
        panic!("address budget exhausted")
    }

    pub(super) fn follow_up(
        &mut self,
        encounter: &mut super::room_encounter::Encounter,
        play: &conduit_core::ActivePlayId,
    ) -> Capture {
        let capture = self.interval(Listen::FollowUp, false);
        if !matches!(self.source, Source::Participant | Source::Readdress) {
            return capture.expect("missing scripted follow-up");
        }
        // Recheck after recognition. A listen can straddle expiry. Never
        // refresh the encounter on silence or an unrelated utterance.
        if let Some(capture) = capture {
            if encounter.turn(play, Instant::now()).current_follow_up
                || super::recognized_input::has_address(&capture.turn, &encounter.names)
            {
                return capture;
            }
        }
        if matches!(self.source, Source::Readdress) {
            assert!(!encounter.turn(play, Instant::now()).current_follow_up);
        }
        eprintln!("No eligible follow-up. Waiting for a fresh address.");
        self.await_address(true, &encounter.names)
    }

    fn interval(&mut self, listen: Listen, reopen: bool) -> Option<Capture> {
        let blocks = match listen {
            Listen::Address => 80,
            Listen::FollowUp => 300,
        };
        let turn = self
            .input
            .interval(&mut self.stream, listen, reopen, blocks, || false)?;
        Some(Capture {
            turn,
            source: self.source,
        })
    }
}

pub(super) fn segment(
    face: &Face,
    position: ChatReplyPosition,
    text: &str,
) -> Result<Vec<u8>, String> {
    let show = face_fixture::available_mask_show(face);
    let mask = SpokenFaceSession::new(face.clone(), show.clone()).map_err(|e| format!("{e:?}"))?;
    let replies = mask
        .committed_body_replies(face, &show)
        .map_err(|e| format!("{e:?}"))?;
    let reply = replies
        .iter()
        .find(|r| *r.turn() == position.turn && *r.index() == position.index)
        .ok_or("missing committed reply")?;
    if reply.text() != text || !(1..=1024).contains(&text.len()) {
        return Err("invalid submitted segment".into());
    }

    let mut header = [0; 12];
    header[..4].copy_from_slice(&u32::try_from(position.turn).unwrap().to_le_bytes());
    header[4..8].copy_from_slice(&u32::from(position.index).to_le_bytes());
    header[8..].copy_from_slice(&(text.len() as u32).to_le_bytes());
    let mut frame = Vec::with_capacity(header.len() + text.len());
    frame.extend_from_slice(&header);
    frame.extend_from_slice(text.as_bytes());
    Ok(frame)
}

#[test]
#[ignore = "requires two selected microphone intervals, Whisper, Ollama and an external acoustic observer"]
fn microphone_intervals_reach_two_committed_spoken_replies() {
    run_face(false, false, "", Some(Room::connect(Source::Regression)));
}

#[test]
#[ignore = "requires four acoustic cues, Motherbrain capture, Whisper, Ollama and Ryan"]
fn context_microphone_reaches_four_committed_spoken_replies() {
    run_face(false, false, "", Some(Room::connect(Source::ContextTrial)));
}

#[test]
#[ignore = "requires an opted-in participant at Motherbrain and the acoustic observer"]
fn participant_microphone_reaches_committed_spoken_replies() {
    run_face(false, false, "", Some(Room::connect(Source::Participant)));
}

#[test]
#[ignore = "requires the acoustic observer and a quiet follow-up interval"]
fn expired_microphone_encounter_accepts_a_fresh_address() {
    run_face(false, false, "", Some(Room::connect(Source::Readdress)));
}
