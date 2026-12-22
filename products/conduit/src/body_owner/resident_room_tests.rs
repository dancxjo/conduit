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

pub(super) struct Output {
    packets: SyncSender<Option<(ChatReplyPosition, String)>>,
    complete: Receiver<()>,
}

impl Output {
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
    let mut input = RoomInput::new();
    let mut stream =
        UnixStream::connect(std::env::var_os("CONDUIT_PROOF_ROOM_SOCKET").unwrap()).unwrap();
    let timeout = Some(Duration::from_secs(35));
    stream.set_read_timeout(timeout).unwrap();
    stream.set_write_timeout(timeout).unwrap();
    let (request, start) = sync_channel(1);
    let (ready, turns) = sync_channel(1);
    let (packets, output) = sync_channel(conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS + 1);
    let (done, complete) = sync_channel(1);
    let lab = Output { packets, complete };
    std::thread::scope(|scope| {
        scope.spawn(move || {
            for turn in 1..=3 {
                let Ok(sequence) = start.recv() else { return };
                assert_eq!(sequence, turn);
                let listen = if turn == 3 {
                    Listen::FollowUp
                } else {
                    Listen::Address
                };
                let capture = input
                    .interval(&mut stream, listen, false)
                    .expect("missing room question");
                ready.send(capture).unwrap();
                let mut index = 0;
                loop {
                    let Ok(packet) = output.recv() else { return };
                    let Some((position, text)) = packet else {
                        assert_eq!(turn, 3);
                        assert!(index > 0);
                        done.send(()).unwrap();
                        return;
                    };
                    assert_eq!(position, ChatReplyPosition { turn, index });
                    stream
                        .write_all(&u32::try_from(turn).unwrap().to_le_bytes())
                        .unwrap();
                    stream.write_all(&u32::from(index).to_le_bytes()).unwrap();
                    stream
                        .write_all(&u32::try_from(text.len()).unwrap().to_le_bytes())
                        .unwrap();
                    stream.write_all(text.as_bytes()).unwrap();
                    let bytes = drain(&mut stream, position).unwrap();
                    eprintln!("External room drain {turn}/{index}: {bytes} PCM bytes");
                    if turn != 3 {
                        break;
                    }
                    index += 1;
                }
            }
        });
        run_residents(Some((request, turns)), Some(lab));
    });
}
