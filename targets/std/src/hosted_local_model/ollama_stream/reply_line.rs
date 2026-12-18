//! Bounded framing for a provider pipe. Partial lines are private until the newline.
use std::io::{self, BufRead};

#[derive(Default)]
pub(in crate::hosted_local_model) struct ReplyLine {
    bytes: Vec<u8>,
    maximum: usize,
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
            bytes: Vec::with_capacity(maximum),
            maximum,
        }
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(in crate::hosted_local_model) fn clear(&mut self) {
        self.bytes.clear();
    }

    pub(super) fn read(&mut self, reader: &mut impl BufRead) -> io::Result<LineState> {
        loop {
            let bytes = match reader.fill_buf() {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(LineState::Pending);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if bytes.is_empty() {
                return Ok(LineState::Disconnected);
            }
            let newline = bytes.iter().position(|byte| *byte == b'\n');
            let length = newline.map_or(bytes.len(), |index| index + 1);
            if length > self.maximum - self.bytes.len() {
                return Ok(LineState::BoundExceeded);
            }
            self.bytes.extend_from_slice(&bytes[..length]);
            reader.consume(length);
            if newline.is_some() {
                return Ok(LineState::Complete);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        io::{BufReader, Cursor, Read},
    };

    enum Input {
        Bytes(&'static [u8]),
        Pending,
    }

    struct SplitReply(VecDeque<Input>);

    impl Read for SplitReply {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                Some(Input::Bytes(bytes)) => {
                    output[..bytes.len()].copy_from_slice(bytes);
                    Ok(bytes.len())
                }
                Some(Input::Pending) => Err(io::ErrorKind::WouldBlock.into()),
                None => Ok(0),
            }
        }
    }

    #[test]
    fn preserves_split_unicode_and_emits_each_ordered_line_once() {
        let mut source = BufReader::new(SplitReply(VecDeque::from([
            Input::Bytes(b"a\xc3"),
            Input::Pending,
            Input::Bytes(b"\xa9\nb\n"),
        ])));
        let mut framing = ReplyLine::new(4);
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Pending);
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), "aé\n".as_bytes());
        framing.clear();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Complete);
        assert_eq!(framing.bytes(), b"b\n");
        framing.clear();
        assert_eq!(framing.read(&mut source).unwrap(), LineState::Disconnected);
    }

    #[cfg(unix)]
    #[test]
    fn idle_unix_stream_returns_pending_then_yields_the_exact_line() {
        use std::{io::Write, os::unix::net::UnixStream};
        let (mut writer, reader) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut reader = BufReader::new(reader);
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
    fn distinguishes_oversize_and_truncated_lines_without_growth() {
        let mut framing = ReplyLine::new(4);
        let capacity = framing.bytes.capacity();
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
        assert_eq!(framing.bytes.capacity(), capacity);
    }
}
