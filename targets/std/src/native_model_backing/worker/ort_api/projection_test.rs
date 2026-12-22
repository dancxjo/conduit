//! Explicit projection-only Tongues fixture. No model process or speech
//! provider is selected by this helper. The parent owns the committed stream.
use super::named_request;
use conduit_tongues::StreamingSpeechCommitter;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

pub(super) struct Projector {
    tool: Child,
    reader: UnixStream,
    commit: StreamingSpeechCommitter,
}

impl Projector {
    pub(super) fn prepare() -> Self {
        let path = std::env::var_os("CONDUIT_TEST_TONGUES_PROJECTOR").unwrap();
        let mut config = Vec::with_capacity(4884);
        File::open(std::env::var_os("CONDUIT_TEST_RYAN_CONFIG").unwrap())
            .unwrap()
            .take(4884)
            .read_to_end(&mut config)
            .unwrap();
        assert_eq!(config.len(), 4883);
        assert_eq!(
            format!("{:x}", Sha256::digest(&config)),
            "44034c056cb15681b2ad494307c7f3f2e4499d1253c700c711fa0a4607ffe78d"
        );
        let (reader, writer) = UnixStream::pair().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let tool = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(OwnedFd::from(writer))
            .spawn()
            .unwrap();
        let mut projector = Self {
            tool,
            reader,
            commit: StreamingSpeechCommitter::new("proof/committed-turn").unwrap(),
        };
        projector
            .tool
            .stdin
            .as_mut()
            .unwrap()
            .write_all(&config)
            .unwrap();
        projector
    }

    pub(super) fn request(&mut self, sequence: u32, frame: &mut [u8]) {
        // Exercise split text deltas and a final flush on the same stream.
        let chunks: [&[&str]; 4] = [
            &["My name is Pete ", "Oakesworth. "],
            &["I am ", "listening. "],
            &["We are having ", "a conversation. "],
            &["What would you ", "like to know?"],
        ];
        let mut segments = Vec::new();
        for delta in chunks[sequence as usize - 1] {
            segments.extend(self.commit.push_generated_chunk(delta).unwrap());
        }
        if sequence == 4 {
            segments.extend(self.commit.close().unwrap());
        }
        let [segment] = segments.as_slice() else {
            panic!(
                "expected one committed segment for {sequence}, got {}",
                segments.len()
            )
        };
        assert_eq!(segment.stream_identity, "proof/committed-turn");
        assert_eq!(segment.sequence + 1, sequence);
        // Fixture data only. Keep the committed text intact for correlation.
        let mut storage = [0; 1024];
        let rendered = crate::hosted_speech_synthesis::proof_text_pronunciation(
            b"Oakesworth\ttext:Oaks worth\n",
            &segment.text,
            &mut storage,
        )
        .unwrap();
        assert_eq!(rendered != segment.text.as_bytes(), sequence == 1);
        let input = self.tool.stdin.as_mut().unwrap();
        input.write_all(&sequence.to_le_bytes()).unwrap();
        input
            .write_all(&u16::try_from(rendered.len()).unwrap().to_le_bytes())
            .unwrap();
        input.write_all(rendered).unwrap();
        input.flush().unwrap();
        let mut header = [0; 19];
        self.reader.read_exact(&mut header).unwrap();
        assert_eq!(header[..4], sequence.to_le_bytes());
        assert!(header[4] <= 1);
        let n = u16::from_le_bytes(header[5..7].try_into().unwrap()) as usize;
        assert!(
            (1..=named_request::MAX_IDS).contains(&n),
            "outside proof input bound: {n}"
        );
        let scales = std::array::from_fn(|i| {
            f32::from_le_bytes(header[7 + 4 * i..11 + 4 * i].try_into().unwrap())
        });
        let mut ids = [0i64; named_request::MAX_IDS];
        for token in &mut ids[..n] {
            let mut bytes = [0; 8];
            self.reader.read_exact(&mut bytes).unwrap();
            *token = i64::from_le_bytes(bytes);
        }
        eprintln!(
            "committed sequence={sequence} tokens={n} adapted_symbols={}",
            header[4] != 0
        );
        named_request::encode_parts(frame, sequence, &ids[..n], n as i64, scales);
        if sequence == 4 {
            drop(self.tool.stdin.take());
            let mut extra = [0];
            assert_eq!(self.reader.read(&mut extra).unwrap(), 0);
            assert!(self.tool.wait().unwrap().success());
        }
    }
}
impl Drop for Projector {
    fn drop(&mut self) {
        if self.tool.try_wait().ok().flatten().is_none() {
            let _ = self.tool.kill();
            let _ = self.tool.wait();
        }
    }
}
