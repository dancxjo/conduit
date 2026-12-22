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

pub(super) struct Room {
    adapter: conduit_std_host::hosted_speech_recognition::WhisperSpeechAdapter,
    end: u64,
    pub stream: UnixStream,
}
impl Room {
    pub fn connect() -> Self {
        let mut stream =
            UnixStream::connect(std::env::var_os("CONDUIT_PROOF_ROOM_SOCKET").unwrap()).unwrap();
        let timeout = Some(Duration::from_secs(25));
        stream.set_read_timeout(timeout).unwrap();
        stream.set_write_timeout(timeout).unwrap();
        Self {
            stream,
            adapter: whisper::whisper_adapter(),
            end: 0,
        }
    }
    pub fn next(&mut self) -> PreparedTurn {
        let stream = &mut self.stream;
        // Open the next selected interval only after all prior audio drained.
        stream.write_all(&[0; 12]).unwrap();
        let mut header = [0u8; 12];
        stream.read_exact(&mut header).unwrap();
        let start = u64::from_le_bytes(header[..8].try_into().unwrap());
        let frames = u32::from_le_bytes(header[8..].try_into().unwrap()) as usize;
        assert!(start >= self.end && (1600..=96000).contains(&frames));
        self.end = start.checked_add(frames as u64).unwrap();
        let mut pcm = vec![0; frames * 2];
        stream.read_exact(&mut pcm).unwrap();
        let samples: Vec<_> = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect();
        whisper::whisper_turn(&mut self.adapter, &samples, start)
    }
}

pub(super) fn observe(
    stream: &mut UnixStream,
    face: &Face,
    position: ChatReplyPosition,
    text: &str,
) -> Result<u32, String> {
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
    let mut ack = [0; 12];
    let mut header = [0; 12];
    header[..4].copy_from_slice(&u32::try_from(position.turn).unwrap().to_le_bytes());
    header[4..8].copy_from_slice(&u32::try_from(position.index).unwrap().to_le_bytes());
    header[8..].copy_from_slice(&(text.len() as u32).to_le_bytes());
    stream
        .write_all(&header)
        .and_then(|_| stream.write_all(text.as_bytes()))
        .and_then(|_| stream.read_exact(&mut ack))
        .map_err(|e| e.to_string())?;
    let bytes = u32::from_le_bytes(ack[8..].try_into().unwrap());
    if header[..8] != ack[..8] || !(2..=1_323_000).contains(&bytes) || bytes % 2 != 0 {
        return Err("invalid external drain report".into());
    }
    Ok(bytes)
}
