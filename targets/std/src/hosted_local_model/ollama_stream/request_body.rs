//! One bounded write per poll of the already encoded provider request.
use std::{
    io::{self, Write},
    task::Poll,
};

const MAXIMUM_WRITE_BYTES: usize = 16 * 1024;

pub(super) struct RequestBody<W> {
    writer: W,
    bytes: Vec<u8>,
    sent: usize,
}

impl<W: Write> RequestBody<W> {
    pub(super) fn new(writer: W, bytes: Vec<u8>) -> Self {
        Self {
            writer,
            bytes,
            sent: 0,
        }
    }

    pub(super) fn poll_write(&mut self) -> io::Result<Poll<()>> {
        if self.sent == self.bytes.len() {
            return Ok(Poll::Ready(()));
        }

        let end = self.bytes.len().min(self.sent + MAXIMUM_WRITE_BYTES);
        match self.writer.write(&self.bytes[self.sent..end]) {
            Ok(0) => Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => {
                self.sent += written;
                if self.sent == self.bytes.len() {
                    Ok(Poll::Ready(()))
                } else {
                    Ok(Poll::Pending)
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(Poll::Pending)
            }
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_request_across_short_write_and_backpressure() {
        #[derive(Default)]
        struct Pipe {
            attempts: u8,
            sent: Vec<u8>,
        }
        impl Write for Pipe {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.attempts += 1;
                match self.attempts {
                    1 => Err(io::ErrorKind::WouldBlock.into()),
                    2 => {
                        self.sent.extend_from_slice(&bytes[..2]);
                        Ok(2)
                    }
                    _ => self.sent.write(bytes),
                }
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let mut request = RequestBody::new(Pipe::default(), b"unchanged request".to_vec());
        assert_eq!(request.poll_write().unwrap(), Poll::Pending);
        assert_eq!(request.poll_write().unwrap(), Poll::Pending);
        assert_eq!(request.poll_write().unwrap(), Poll::Ready(()));
        assert_eq!(request.poll_write().unwrap(), Poll::Ready(()));
        assert_eq!(request.writer.sent, b"unchanged request");
        assert_eq!(request.writer.attempts, 3);
    }
}
