//! Bounded framing for a provider pipe. Partial lines are private until the newline.
use std::io::{self, Read};

const MAXIMUM_PIPE_READ_BYTES: usize = 8 * 1024;

#[derive(Default)]
pub(in crate::hosted_local_model) struct ReplyLine {
    bytes: Box<[u8]>,
    start: usize,
    end: usize,
    scanned: usize,
    line_end: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LineState {
    Complete,
    Pending,
    Disconnected,
    BoundExceeded,
}

impl ReplyLine {
    pub(super) fn new(maximum: usize) -> Self {
        Self {
            bytes: vec![0; maximum].into_boxed_slice(),
            ..Self::default()
        }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes[self.start..self.line_end]
    }

    pub(super) fn consume(&mut self) {
        self.start = self.line_end;
        self.scanned = self.start;
        if self.start == self.end {
            self.clear();
        }
    }

    pub(in crate::hosted_local_model) fn clear(&mut self) {
        self.start = 0;
        self.end = 0;
        self.scanned = 0;
        self.line_end = 0;
    }

    pub(super) fn read(&mut self, reader: &mut impl Read) -> io::Result<LineState> {
        loop {
            if let Some(offset) = self.bytes[self.scanned..self.end]
                .iter()
                .position(|byte| *byte == b'\n')
            {
                self.line_end = self.scanned + offset + 1;
                self.scanned = self.line_end;
                return Ok(LineState::Complete);
            }
            self.scanned = self.end;

            if self.end == self.bytes.len() && self.start != 0 {
                self.bytes.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
                self.scanned = self.end;
                self.line_end = 0;
            }

            // A full buffer without a newline may be exactly a truncated line.
            // Probe one byte to distinguish that EOF from bound exhaustion.
            let full = self.end == self.bytes.len();
            let mut overflow = [0];
            let output = if full {
                &mut overflow[..]
            } else {
                let limit = self.bytes.len().min(self.end + MAXIMUM_PIPE_READ_BYTES);
                &mut self.bytes[self.end..limit]
            };
            match reader.read(output) {
                Ok(0) => return Ok(LineState::Disconnected),
                Ok(_) if full => return Ok(LineState::BoundExceeded),
                Ok(count) => self.end += count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(LineState::Pending);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, io::Cursor};

    enum Input {
        Bytes(&'static [u8]),
        Pending,
    }

    struct SplitReply(VecDeque<Input>);

    impl Read for SplitReply {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                Some(Input::Bytes(bytes)) => {
                    let count = output.len().min(bytes.len());
                    output[..count].copy_from_slice(&bytes[..count]);
                    if count < bytes.len() {
                        self.0.push_front(Input::Bytes(&bytes[count..]));
                    }
                    Ok(count)
                }
                Some(Input::Pending) => Err(io::ErrorKind::WouldBlock.into()),
                None => Ok(0),
            }
        }
    }

    #[test]
    fn preserves_split_unicode_and_emits_each_ordered_line_once() {
        let mut source = SplitReply(VecDeque::from([
            Input::Bytes(b"a\xc3"),
            Input::Pending,
            Input::Bytes(b"\xa9\nb\n"),
        ]));
        let mut framing = ReplyLine::new(8);
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Pending);
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), "aé\n".as_bytes());
        framing.consume();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), b"b\n");
        framing.consume();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Disconnected);
    }

    #[cfg(unix)]
    #[test]
    fn idle_unix_stream_returns_pending_then_yields_the_exact_line() {
        use std::{io::Write, os::unix::net::UnixStream};
        let (mut writer, mut reader) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut framing = ReplyLine::new(8);
        assert_eq!(framing.read(&mut reader).unwrap(), LineState::Pending);
        writer.write_all(b"fold").unwrap();
        assert_eq!(framing.read(&mut reader).unwrap(), LineState::Pending);
        writer.write_all(b"ed\n").unwrap();
        assert_eq!(framing.read(&mut reader).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), b"folded\n");
        framing.clear();
        drop(writer);
        assert_eq!(framing.read(&mut reader).unwrap(), LineState::Disconnected);
    }

    #[test]
    fn retains_the_next_line_when_the_receive_buffer_wraps() {
        let mut source = Cursor::new(b"a\n1234567\n");
        let mut framing = ReplyLine::new(8);
        let backing = framing.bytes.as_ptr();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), b"a\n");
        framing.consume();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), b"1234567\n");
        framing.consume();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Disconnected);
        assert_eq!(framing.bytes.as_ptr(), backing);
    }

    #[test]
    fn distinguishes_oversize_and_truncated_lines_without_growth() {
        let mut framing = ReplyLine::new(4);
        let capacity = framing.bytes.len();
        assert_eq!(
            framing.read(&mut Cursor::new(b"1234\n")).unwrap(),
            LineState::BoundExceeded
        );
        framing.clear();
        assert_eq!(
            framing.read(&mut Cursor::new(b"1234")).unwrap(),
            LineState::Disconnected
        );
        framing.clear();
        assert_eq!(
            framing.read(&mut Cursor::new(b"123\n")).unwrap(),
            LineState::Complete
        );
        assert_eq!(framing.bytes.len(), capacity);
    }
}
