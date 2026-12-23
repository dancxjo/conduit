//! Explicit lab only. The observer supplies audio and reports external
//! drains. Neither direction can manufacture a Conduit playback receipt.
use super::{controlled, run_residents, sync_channel, Duration};
use conduit_std_host::spoken_face_mask::ChatReplyPosition;
use std::{
    io::Write,
    os::unix::net::UnixStream,
    sync::mpsc::{Receiver, SyncSender, TryRecvError},
};

#[path = "../../../../targets/std/tests/committed_chat_face_stream/room_capture.rs"]
mod capture;
use capture::{drain, Listen, RoomInput};

#[derive(Clone, Copy)]
pub(super) enum Limit {
    Replies(u64),
    Deadline(u64),
}

pub(super) struct Output {
    packets: SyncSender<Option<(ChatReplyPosition, String)>>,
    complete: Receiver<()>,
    opening: SyncSender<bool>,
    pub(super) dialogue: bool,
    pub(super) turn: u64,
    pub(super) limit: Limit,
}

impl Output {
    pub(super) fn service_millis(&self) -> u64 {
        match self.limit {
            Limit::Replies(_) => 65_000,
            Limit::Deadline(millis) => millis,
        }
    }

    pub(super) fn final_reply(&self) -> bool {
        matches!(self.limit, Limit::Replies(last) if self.turn == last)
    }

    pub(super) fn opening_result(&self, admitted: bool) {
        self.opening.try_send(admitted).unwrap();
    }

    pub(super) fn expected(&self) -> &str {
        match (self.limit, self.turn) {
            (Limit::Replies(4), 3) => "Explain rain in three sentences.",
            (Limit::Replies(4), 4) => "What about snow?",
            (Limit::Replies(3), 3) => "What are you doing right now?",
            _ => panic!("unexpected spoken question"),
        }
    }

    pub(super) fn send(&self, turn: u64, index: u16, text: &str) {
        assert!((1..=1024).contains(&text.len()));
        self.packets
            .try_send(Some((ChatReplyPosition { turn, index }, text.to_owned())))
            .unwrap();
    }

    pub(super) fn finish(&self) {
        self.packets.try_send(None).unwrap();
    }

    pub(super) fn drained(&self) -> bool {
        match self.complete.try_recv() {
            Ok(()) => true,
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => panic!("external room worker failed"),
        }
    }
}

#[test]
#[ignore = "requires explicitly selected acoustic observer, Motherbrain USB, Whisper, Ryan and Ollama"]
fn microphone_questions_share_one_resumed_owner_wake() {
    run_room(Limit::Replies(3), false);
}

#[test]
#[ignore = "requires the resident streaming acoustic observer and selected equipment"]
fn resident_stream_accepts_another_spoken_turn_after_drain() {
    run_room(Limit::Replies(4), false);
}

#[test]
#[ignore = "requires explicit room consent and the selected acoustic observer"]
fn resident_dialogue_routes_each_microphone_turn() {
    run_room(Limit::Replies(4), true);
}

#[test]
#[ignore = "requires explicit room consent for two encounters in one resident Wake"]
fn resident_dialogue_renews_after_expiry() {
    run_room(Limit::Deadline(125_000), true);
}

#[test]
#[ignore = "requires a consenting participant and an explicitly selected fifteen-minute room session"]
fn resident_dialogue_listens_until_service_deadline() {
    assert!(std::env::var_os("CONDUIT_PROOF_ROOM_AUDIT").is_none());
    run_room(Limit::Deadline(900_000), true);
}

fn run_room(limit: Limit, dialogue: bool) {
    // The resident acoustic rig selects a larger decoder thread budget.
    // Keep the full audio context and the same declared English provider.
    let adapter = super::whisper::equipment::whisper_adapter_with_threads(8);
    let mut input = RoomInput::new(adapter);
    let mut stream =
        UnixStream::connect(std::env::var_os("CONDUIT_PROOF_ROOM_SOCKET").unwrap()).unwrap();
    let timeout = Some(Duration::from_secs(35));
    stream.set_read_timeout(timeout).unwrap();
    stream.set_write_timeout(timeout).unwrap();
    let (request, start) = sync_channel(1);
    let (ready, turns) = sync_channel(1);
    let (packets, output) = sync_channel(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS + 1);
    let (done, complete) = sync_channel(1);
    let (opening, decision) = sync_channel(1);
    let lab = Output {
        opening,
        packets,
        complete,
        dialogue,
        turn: if dialogue { 1 } else { 3 },
        limit,
    };
    let service_millis = lab.service_millis();
    std::thread::scope(|scope| {
        // The owner releases this guard on return or unwind. An idle
        // listener then stops on the next packet without waiting for speech.
        let (_listening, stopped) = sync_channel::<()>(0);
        scope.spawn(move || {
            for turn in 1_u64.. {
                if matches!(limit, Limit::Replies(last) if turn > last) {
                    return;
                }
                let mut reopen = false;
                loop {
                    let Ok(sequence) = start.recv() else { return };
                    assert_eq!(sequence, turn);
                    let listen = if turn == 1 || reopen {
                        Listen::Address
                    } else {
                        Listen::FollowUp
                    };
                    // Silence is not a turn. Keep the same detector, onset
                    // history and clock for the entire remaining service.
                    let Some(capture) = input.interval(
                        &mut stream,
                        listen,
                        reopen,
                        service_millis / 100 + 20,
                        || matches!(stopped.try_recv(), Err(TryRecvError::Disconnected)),
                    ) else {
                        return;
                    };
                    if ready.send(capture).is_err() {
                        return;
                    }
                    if turn != 1 && !dialogue {
                        break;
                    }
                    let Ok(admitted) = decision.recv() else {
                        return;
                    };
                    if admitted {
                        break;
                    }
                    // The service budget bounds dialogue. Perception alone
                    // consumes neither a reply slot nor the pending address.
                    if !dialogue {
                        assert!(!reopen, "missing scripted address");
                    }
                    reopen = true;
                }
                if !play_turn(&mut stream, &output, turn, dialogue).unwrap() {
                    return;
                }
                if dialogue || turn >= 3 {
                    done.send(()).unwrap();
                }
            }
        });
        run_residents(Some((request, turns)), Some(lab));
    });
}

// A bounded turn ends with an empty frame at the next index. The observer
// can feed one player continuously, then report every segment after EOF.
fn play_turn(
    stream: &mut UnixStream,
    output: &Receiver<Option<(ChatReplyPosition, String)>>,
    turn: u64,
    dialogue: bool,
) -> Result<bool, String> {
    let mut index = 0;
    loop {
        let Ok(packet) = output.recv() else {
            return Ok(false);
        };
        let Some((position, text)) = packet else {
            assert!((dialogue || turn >= 3) && index > 0);
            for field in [u32::try_from(turn).unwrap(), u32::from(index), 0] {
                stream.write_all(&field.to_le_bytes()).unwrap();
            }
            break;
        };
        assert!(usize::from(index) < conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS);
        assert_eq!(position, ChatReplyPosition { turn, index });
        stream
            .write_all(&u32::try_from(turn).unwrap().to_le_bytes())
            .unwrap();
        stream.write_all(&u32::from(index).to_le_bytes()).unwrap();
        stream
            .write_all(&u32::try_from(text.len()).unwrap().to_le_bytes())
            .unwrap();
        stream.write_all(text.as_bytes()).unwrap();
        index += 1;
        if !dialogue && turn < 3 {
            break;
        }
    }
    let mut total = 0;
    for index in 0..index {
        let bytes = drain(stream, ChatReplyPosition { turn, index })?;
        total += bytes;
        if total > 1_323_000 {
            return Err("room turn exceeds thirty seconds".into());
        }
        eprintln!("External room drain {turn}/{index}: {bytes} PCM bytes");
    }
    Ok(true)
}

#[test]
fn turn_requires_ordered_drains_after_the_last_clause() {
    use std::io::Read;
    for valid in [false, true] {
        let (mut speaker, mut sender) = UnixStream::pair().unwrap();
        for stream in [&speaker, &sender] {
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
        }
        let (tx, rx) = sync_channel(4);
        for index in 0..3 {
            tx.send(Some((
                ChatReplyPosition { turn: 3, index },
                format!("word{index}"),
            )))
            .unwrap();
        }
        tx.send(None).unwrap();
        let worker = std::thread::spawn(move || play_turn(&mut sender, &rx, 3, false));
        let read = |stream: &mut UnixStream, index: u32| {
            let mut frame = [0; 17];
            stream.read_exact(&mut frame).unwrap();
            assert_eq!(&frame[..4], &3u32.to_le_bytes());
            assert_eq!(&frame[4..8], &index.to_le_bytes());
            assert_eq!(&frame[8..12], &5u32.to_le_bytes());
            assert_eq!(&frame[12..], format!("word{index}").as_bytes());
        };
        let ack = |stream: &mut UnixStream, index: u32| {
            for word in [3, index, 512] {
                stream.write_all(&word.to_le_bytes()).unwrap();
            }
        };
        read(&mut speaker, 0);
        read(&mut speaker, 1);
        read(&mut speaker, 2);
        let mut end = [0; 12];
        speaker.read_exact(&mut end).unwrap();
        assert_eq!(end, [3, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0]);
        assert!(!worker.is_finished());
        ack(&mut speaker, u32::from(!valid));
        if valid {
            ack(&mut speaker, 1);
            ack(&mut speaker, 2);
            assert_eq!(worker.join().unwrap(), Ok(true));
        } else {
            assert!(worker.join().unwrap().is_err());
            assert_eq!(speaker.read(&mut [0]).unwrap(), 0);
        }
    }
}
