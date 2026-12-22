//! Opt-in physical fixture. The observer reports drained PCM bytes only.
//! It cannot issue a Conduit playback receipt or submit Chat text.
use super::{
    recognized_input::{controlled::PreparedTurn, whisper},
    *,
};
use conduit_std_host::spoken_face_mask::SpokenFaceSession;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};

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

#[derive(Clone, Copy)]
enum Listen {
    Address,
    FollowUp,
}

pub(super) struct Room {
    source: Source,
    adapter: conduit_std_host::hosted_speech_recognition::WhisperSpeechAdapter,
    end: u64,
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
            adapter: whisper::whisper_adapter(),
            end: 0,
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
        let stream = &mut self.stream;
        // Open the next selected interval only after all prior audio drained.
        stream
            .write_all(&[if reopen { 254 } else { 0 }; 12])
            .unwrap();
        use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
        use conduit_tongues::{EndpointAdmission, EnergyEndpointReason, QueuedEnergyEndpoint};
        let field = |key: &str, value| conduit_core::ConfigurationEntry {
            key: key.into(),
            value: conduit_core::ConfigurationValue::U64(value),
        };
        let settings = conduit_tongues::EndpointSettings::from_configuration(&[
            field("minimum-rms-millionths", 17_000),
            field("onset-window-frames", 12),
            field(
                "trailing-silence-frames",
                match listen {
                    // A pause after the vocative reached 650 ms on the room mic.
                    Listen::Address => 80,
                    Listen::FollowUp => 40,
                },
            ),
        ])
        .unwrap();
        let mut endpoint = QueuedEnergyEndpoint::configured(settings);
        // The lab sends raw 100 ms microphone blocks. Only the Tongues
        // detector decides where speech starts and ends inside this listen.
        // A transport bound only. The checked encounter still evaluates
        // elapsed time since admission, including any intervening playback.
        let blocks = match listen {
            Listen::Address => 80,
            Listen::FollowUp => 300,
        };
        let deadline = Instant::now() + Duration::from_millis(blocks * 100 + 2000);
        // Preserve the quiet vocative before the first sustained vowel.
        // Never borrow samples from a previous listen or from playback.
        let mut incoming = self.adapter.incoming_clip().unwrap();
        let mut captured = ClipHistory::new();
        for block in 0..blocks {
            if block > 0 {
                stream.write_all(&[255; 12]).unwrap();
            }
            // Spend at most 4 MiB of verification work during each 100 ms
            // capture period. Short clips finish through normal launch polling.
            for _ in 0..64 {
                if incoming.poll_verification().unwrap().is_ready() {
                    break;
                }
            }
            let mut packet = [0u8; 8 + 3200];
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "room capture deadline");
            stream.set_read_timeout(Some(left)).unwrap();
            stream.read_exact(&mut packet).unwrap();
            let start = u64::from_le_bytes(packet[..8].try_into().unwrap());
            assert!(if block == 0 {
                start >= self.end
            } else {
                start == self.end
            });
            self.end = start.checked_add(1600).unwrap();
            for (i, raw) in packet[8..].as_chunks::<320>().0.iter().enumerate() {
                captured.push(raw);
                let header = PcmFrameHeader::new(
                    PcmSampleRepresentation::Signed16LittleEndian,
                    16_000,
                    PcmChannelLayout::Mono,
                    160,
                    8,
                    start + i as u64 * 160,
                    false,
                )
                .unwrap();
                let frame = header.encode_frame(raw).unwrap();
                assert_eq!(endpoint.push(&frame), Ok(EndpointAdmission::Accepted));
                if let Some(window) = endpoint.pending() {
                    assert_eq!(window.reason, EnergyEndpointReason::Silence);
                    let finish = window.start_frame + window.pcm.len() as u64 / 2;
                    assert_eq!(finish, start + (i as u64 + 1) * 160);
                    let (first, samples) = captured.clip(window.start_frame, finish);
                    let clock = window.clock;
                    assert!(endpoint.acknowledge(clock, window.start_frame));
                    stream
                        .set_read_timeout(Some(Duration::from_secs(25)))
                        .unwrap();
                    eprintln!("Tongues endpoint start={first} frames={}", samples.len());
                    return Some(Capture {
                        turn: whisper::whisper_turn(incoming, samples, first),
                        source: self.source,
                    });
                }
            }
        }
        None
    }
}

// Retain only the latest possible recognition clip. Advance one detector
// frame at a time so the rest of a packet cannot evict the utterance onset.
struct ClipHistory(std::collections::VecDeque<i16>);

impl ClipHistory {
    const LIMIT: usize = conduit_audio::MAXIMUM_PCM_CLIP_FRAMES as usize;

    fn new() -> Self {
        Self(std::collections::VecDeque::with_capacity(Self::LIMIT))
    }

    fn push(&mut self, raw: &[u8; 320]) {
        let expired = (self.0.len() + 160).saturating_sub(Self::LIMIT);
        self.0.drain(..expired);
        self.0.extend(
            raw.as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes),
        );
    }

    fn clip(&mut self, onset: u64, finish: u64) -> (u64, &[i16]) {
        let base = finish - self.0.len() as u64;
        let first = clip_start(base, onset, finish);
        (first, &self.0.make_contiguous()[(first - base) as usize..])
    }
}

#[test]
fn delayed_follow_up_retains_the_exact_clip_across_wrap() {
    let mut history = ClipHistory::new();
    let capacity = history.0.capacity();
    for frame in 0..1_137_i16 {
        history.push(&frame.to_le_bytes().repeat(160).try_into().unwrap());
    }
    assert_eq!(history.0.capacity(), capacity);
    let finish = 1_137 * 160;
    let (first, clip) = history.clip(finish - 96_000, finish);
    assert_eq!(first, finish - 96_000);
    assert_eq!(clip.len(), 96_000);
    for (i, sample) in clip.iter().enumerate() {
        assert_eq!(*sample, 537 + (i / 160) as i16);
    }
    let (first, clip) = history.clip(finish - 160, finish);
    assert_eq!(first, finish - 160 - 9_600);
    assert_eq!(clip[0], 1_076);
    assert_eq!(clip.last(), Some(&1_136));
}

// The endpoint owns the entire utterance. Spend only spare clip capacity
// on the optional 600 ms lead-in, always inside this listening interval.
fn clip_start(base: u64, onset: u64, finish: u64) -> u64 {
    let limit = u64::from(conduit_audio::MAXIMUM_PCM_CLIP_FRAMES);
    assert!(base <= onset && onset <= finish && finish - onset <= limit);
    onset
        .saturating_sub(9_600)
        .max(base)
        .max(finish.saturating_sub(limit))
}

#[test]
fn lead_in_never_displaces_speech_or_reaches_into_the_previous_listen() {
    let limit = u64::from(conduit_audio::MAXIMUM_PCM_CLIP_FRAMES);
    let base = 400_000;
    let onset = base + 16_000;
    assert_eq!(clip_start(0, 160, 640), 0);
    assert_eq!(clip_start(base, base + 160, onset), base);
    assert_eq!(clip_start(base, onset, onset + 16_000), onset - 9_600);
    assert_eq!(clip_start(base, onset, onset + limit - 160), onset - 160);
    assert_eq!(clip_start(base, onset, onset + limit), onset);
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

pub(super) fn drain(stream: &mut UnixStream, position: ChatReplyPosition) -> Result<u32, String> {
    let mut ack = [0; 12];
    stream.read_exact(&mut ack).map_err(|e| e.to_string())?;
    let turn = u32::from_le_bytes(ack[..4].try_into().unwrap());
    let index = u32::from_le_bytes(ack[4..8].try_into().unwrap());
    let bytes = u32::from_le_bytes(ack[8..].try_into().unwrap());
    if turn != u32::try_from(position.turn).unwrap()
        || index != u32::from(position.index)
        || !(2..=1_323_000).contains(&bytes)
        || !bytes.is_multiple_of(2)
    {
        return Err("invalid external drain report".into());
    }
    Ok(bytes)
}

#[test]
fn drain_requires_exact_order_and_whole_bounded_pcm_samples() {
    let (mut read, mut write) = UnixStream::pair().unwrap();
    let position = ChatReplyPosition { turn: 2, index: 1 };
    for (turn, index, bytes, valid) in [
        (1u32, 1u32, 4096u32, false),
        (2, 0, 4096, false),
        (2, 2, 4096, false),
        (2, 1, 0, false),
        (2, 1, 3, false),
        (2, 1, 1_323_002, false),
        (2, 1, 1_323_000, true),
    ] {
        for field in [turn, index, bytes] {
            write.write_all(&field.to_le_bytes()).unwrap();
        }
        assert_eq!(drain(&mut read, position).ok(), valid.then_some(bytes));
    }
    write.write_all(&[0; 11]).unwrap();
    drop(write);
    assert!(drain(&mut read, position).is_err());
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
