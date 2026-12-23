//! Shared bounded room capture and drain checks for external lab observers.
use super::controlled;
use conduit_std_host as host;
use host::spoken_face_mask::ChatReplyPosition;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};
#[path = "room_whisper.rs"]
mod whisper;

#[derive(Clone, Copy)]
pub(crate) enum Listen {
    Address,
    FollowUp,
}

pub(crate) struct RoomInput {
    adapter: host::hosted_speech_recognition::WhisperSpeechAdapter,
    end: u64,
}
impl RoomInput {
    pub(crate) fn new(adapter: host::hosted_speech_recognition::WhisperSpeechAdapter) -> Self {
        Self { adapter, end: 0 }
    }
    pub(crate) fn interval(
        &mut self,
        stream: &mut UnixStream,
        listen: Listen,
        reopen: bool,
        maximum_blocks: u64,
        cancelled: impl Fn() -> bool,
    ) -> Option<controlled::PreparedTurn> {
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
        let deadline = Instant::now() + Duration::from_millis(maximum_blocks * 100 + 2000);
        // Preserve the quiet vocative before the first sustained vowel.
        // Never borrow samples from a previous listen or from playback.
        let mut incoming = self.adapter.incoming_clip().unwrap();
        let mut captured = ClipHistory::new();
        for block in 0..maximum_blocks {
            if cancelled() {
                return None;
            }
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
            stream
                .set_read_timeout(Some(left.min(Duration::from_secs(3))))
                .unwrap();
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
                    return Some(whisper::whisper_turn(incoming, samples, first));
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

pub(crate) fn drain(stream: &mut UnixStream, position: ChatReplyPosition) -> Result<u32, String> {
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
