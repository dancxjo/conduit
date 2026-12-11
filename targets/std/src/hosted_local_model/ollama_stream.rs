//! Bounded incremental Ollama generation below the portable text Flow.

use super::StreamingChunkDisposition;
use conduit_ai::GeneratedTextFlowTerminal;
use serde::Deserialize;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

const MAXIMUM_LINE_BYTES: usize = conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_BYTES + 8 * 1024;

#[derive(Deserialize)]
struct GenerateChunk {
    response: String,
    #[serde(default)]
    done: bool,
    done_reason: Option<String>,
}

impl GenerateChunk {
    fn terminal(&self) -> Option<GeneratedTextFlowTerminal> {
        self.done.then(|| {
            if self.done_reason.as_deref() == Some("length") {
                GeneratedTextFlowTerminal::OutputBoundExhausted
            } else {
                GeneratedTextFlowTerminal::Completed
            }
        })
    }
}

pub(super) fn generate(
    endpoint: &str,
    timeout_seconds: &str,
    body: &[u8],
    maximum_output_bytes: u64,
    sink: &mut dyn FnMut(&conduit_ai::GeneratedTextChunk) -> StreamingChunkDisposition,
) -> conduit_ai::GeneratedTextFlowEvidence {
    let Ok(mut session) = Session::spawn(endpoint, timeout_seconds, body, maximum_output_bytes)
    else {
        return empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost);
    };
    loop {
        match session.next() {
            Step::Chunk(chunk) => match sink(&chunk) {
                StreamingChunkDisposition::Accepted => {}
                StreamingChunkDisposition::Backpressured => {
                    return session.finish(conduit_ai::GeneratedTextFlowTerminal::Backpressured);
                }
                StreamingChunkDisposition::Cancel => {
                    return session.finish(conduit_ai::GeneratedTextFlowTerminal::Cancelled);
                }
            },
            Step::Terminal(evidence) => return evidence,
        }
    }
}

pub(super) enum Step {
    Chunk(conduit_ai::GeneratedTextChunk),
    Terminal(conduit_ai::GeneratedTextFlowEvidence),
}

pub(super) struct Session {
    child: Child,
    reader: BufReader<ChildStdout>,
    line: Vec<u8>,
    flow: conduit_ai::BoundedGeneratedTextFlow,
    finished: bool,
    terminal_after_chunk: Option<GeneratedTextFlowTerminal>,
}

impl Session {
    pub(super) fn spawn(
        endpoint: &str,
        timeout_seconds: &str,
        body: &[u8],
        maximum_output_bytes: u64,
    ) -> Result<Self, conduit_ai::GeneratedTextFlowEvidence> {
        let url = format!("{endpoint}/api/generate");
        let mut command = Command::new("curl");
        command.args([
            "--silent",
            "--show-error",
            "--fail",
            "--no-buffer",
            "--max-time",
            timeout_seconds,
            "--header",
            "content-type: application/json",
            "--data-binary",
            "@-",
            &url,
        ]);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else {
            return Err(empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost));
        };
        if child
            .stdin
            .take()
            .and_then(|mut stdin| stdin.write_all(body).ok())
            .is_none()
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost));
        }
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost));
        };
        let Some(flow) = conduit_ai::BoundedGeneratedTextFlow::new(maximum_output_bytes) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(empty(
                conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted,
            ));
        };
        Ok(Self {
            child,
            reader: BufReader::new(stdout),
            line: Vec::with_capacity(MAXIMUM_LINE_BYTES),
            flow,
            finished: false,
            terminal_after_chunk: None,
        })
    }

    pub(super) fn next(&mut self) -> Step {
        loop {
            if let Some(step) = self.advance(true) {
                return step;
            }
        }
    }

    #[cfg(unix)]
    pub(super) fn make_nonblocking(&self) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let fd = self.reader.get_ref().as_raw_fd();
        // SAFETY: the live ChildStdout owns this file descriptor throughout both fcntl calls.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the same owned descriptor is valid and F_SETFL accepts these file status flags.
        if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(unix)]
    pub(super) fn poll_next(&mut self) -> Option<Step> {
        self.advance(false)
    }

    fn advance(&mut self, blocking: bool) -> Option<Step> {
        use conduit_ai::GeneratedTextFlowTerminal as Terminal;
        if self.finished {
            return Some(Step::Terminal(self.flow.finish(Terminal::ProviderLost)));
        }
        if let Some(terminal) = self.terminal_after_chunk {
            let status = if blocking {
                self.child.wait().map(Some)
            } else {
                self.child.try_wait()
            };
            return match status {
                Ok(None) => None,
                Ok(Some(status)) if status.success() => Some(Step::Terminal(self.finish(terminal))),
                _ => Some(Step::Terminal(self.finish(Terminal::ProviderLost))),
            };
        }

        let response = match read_record(&mut self.reader, &mut self.line) {
            Ok(Some(response)) => response,
            Ok(None) => return None,
            Err(terminal) => return Some(Step::Terminal(self.finish(terminal))),
        };
        self.terminal_after_chunk = response.terminal();
        if self.terminal_after_chunk.is_some() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            if let Ok(stamp) = stamp {
                eprintln!("conduit-proof stream-order stage=ollama-terminal-decoded exchange_pid={} epoch_ns={}", self.child.id(), stamp.as_nanos());
            }
        }
        if response.response.is_empty() {
            return None;
        }
        let chunk =
            conduit_ai::GeneratedTextChunk::new(self.flow.next_sequence(), response.response);
        if let Ok(chunk) = chunk {
            if self.flow.admit(&chunk).is_ok() {
                return Some(Step::Chunk(chunk));
            }
        }
        Some(Step::Terminal(self.finish(Terminal::OutputBoundExhausted)))
    }

    pub(super) fn finish(
        &mut self,
        terminal: conduit_ai::GeneratedTextFlowTerminal,
    ) -> conduit_ai::GeneratedTextFlowEvidence {
        self.finished = true;
        if terminal != conduit_ai::GeneratedTextFlowTerminal::Completed {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.flow.finish(terminal)
    }
}

/// Read at most one available region. An incomplete line stays in the same bounded buffer.
fn read_record(
    reader: &mut impl BufRead,
    line: &mut Vec<u8>,
) -> Result<Option<GenerateChunk>, conduit_ai::GeneratedTextFlowTerminal> {
    use conduit_ai::GeneratedTextFlowTerminal as Terminal;
    let ready = match reader.fill_buf() {
        Ok(ready) if !ready.is_empty() => ready,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            return Ok(None);
        }
        _ => return Err(Terminal::ProviderLost),
    };
    let newline = ready.iter().position(|byte| *byte == b'\n');
    let len = newline.map_or(ready.len(), |index| index + 1);
    if line.len() + len > MAXIMUM_LINE_BYTES {
        return Err(Terminal::OutputBoundExhausted);
    }
    line.extend_from_slice(&ready[..len]);
    reader.consume(len);
    if newline.is_none() {
        return Ok(None);
    }
    let record = serde_json::from_slice(line).map_err(|_| Terminal::ProviderLost);
    line.clear();
    record.map(Some)
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.finished = true;
        }
    }
}

pub(super) fn empty(
    terminal: conduit_ai::GeneratedTextFlowTerminal,
) -> conduit_ai::GeneratedTextFlowEvidence {
    conduit_ai::GeneratedTextFlowEvidence::new(0, 0, terminal, false).unwrap()
}

#[cfg(test)]
mod record_tests {
    use super::*;

    #[test]
    fn a_partial_provider_line_survives_readiness_gaps_without_growing() {
        use std::io::{Cursor, Read};

        struct SplitRecord(u8);
        impl Read for SplitRecord {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let part = match self.0 {
                    0 => b"{\"response\":\"The ".as_slice(),
                    1 => {
                        self.0 += 1;
                        return Err(io::ErrorKind::WouldBlock.into());
                    }
                    2 => b"answer.\",\"done\":false}\n".as_slice(),
                    _ => b"",
                };
                buffer[..part.len()].copy_from_slice(part);
                self.0 += 1;
                Ok(part.len())
            }
        }

        let mut reader = BufReader::new(SplitRecord(0));
        let mut line = Vec::with_capacity(MAXIMUM_LINE_BYTES);
        let capacity = line.capacity();
        assert!(read_record(&mut reader, &mut line).unwrap().is_none());
        assert!(!line.is_empty());
        assert!(read_record(&mut reader, &mut line).unwrap().is_none());
        let record = read_record(&mut reader, &mut line).unwrap().unwrap();
        assert_eq!(record.response, "The answer.");
        assert!(!record.done);
        assert!(line.is_empty());
        assert_eq!(line.capacity(), capacity);

        let overflow = vec![b'x'; MAXIMUM_LINE_BYTES + 1];
        assert!(matches!(
            read_record(&mut Cursor::new(overflow), &mut line),
            Err(conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted),
        ));
        assert!(line.is_empty());
    }
}

#[cfg(test)]
fn decode(
    reader: impl BufRead,
    maximum_output_bytes: u64,
    sink: &mut dyn FnMut(&conduit_ai::GeneratedTextChunk) -> StreamingChunkDisposition,
) -> conduit_ai::GeneratedTextFlowEvidence {
    let Some(mut flow) = conduit_ai::BoundedGeneratedTextFlow::new(maximum_output_bytes) else {
        return empty(conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted);
    };
    for line in reader.lines() {
        let Ok(line) = line else {
            return flow.finish(conduit_ai::GeneratedTextFlowTerminal::ProviderLost);
        };
        if line.len() > conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_BYTES + 8 * 1024 {
            return flow.finish(conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted);
        }
        let Ok(response) = serde_json::from_str::<GenerateChunk>(&line) else {
            return flow.finish(conduit_ai::GeneratedTextFlowTerminal::ProviderLost);
        };
        let terminal = response.terminal();
        if !response.response.is_empty() {
            let Ok(chunk) =
                conduit_ai::GeneratedTextChunk::new(flow.next_sequence(), response.response)
            else {
                return flow.finish(conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted);
            };
            if flow.admit(&chunk).is_err() {
                return flow.finish(conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted);
            }
            match sink(&chunk) {
                StreamingChunkDisposition::Accepted => {}
                StreamingChunkDisposition::Backpressured => {
                    return flow.finish(conduit_ai::GeneratedTextFlowTerminal::Backpressured);
                }
                StreamingChunkDisposition::Cancel => {
                    return flow.finish(conduit_ai::GeneratedTextFlowTerminal::Cancelled);
                }
            }
        }
        if let Some(terminal) = terminal {
            return flow.finish(terminal);
        }
    }
    flow.finish(GeneratedTextFlowTerminal::ProviderLost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn incremental_lines_cross_the_boundary_before_completion() {
        let input = concat!(
            "{\"response\":\"First sentence. \",\"done\":false}\n",
            "{\"response\":\"Later text.\",\"done\":false}\n",
            "{\"response\":\"\",\"done\":true}\n",
        );
        let mut chunks = Vec::new();
        let evidence = decode(Cursor::new(input), 64, &mut |chunk| {
            chunks.push(chunk.clone());
            StreamingChunkDisposition::Accepted
        });
        assert_eq!(chunks.len(), 2);
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| chunk.text().as_str())
                .collect::<String>(),
            "First sentence. Later text."
        );
        assert_eq!(
            *evidence.terminal(),
            conduit_ai::GeneratedTextFlowTerminal::Completed
        );
        assert_eq!(*evidence.generated_bytes(), 27);
        assert!(!*evidence.retained_private_text());
    }

    #[test]
    fn token_limit_preserves_delivered_text_and_reports_bound_exhaustion() {
        let input = concat!(
            "{\"response\":\"Rain falls. \",\"done\":false}\n",
            "{\"response\":\"Clouds\",\"done\":true,\"done_reason\":\"length\"}\n",
        );
        let mut text = String::new();
        let evidence = decode(Cursor::new(input), 64, &mut |chunk| {
            text.push_str(chunk.text().as_str());
            StreamingChunkDisposition::Accepted
        });
        assert_eq!(text, "Rain falls. Clouds");
        assert_eq!(
            *evidence.terminal(),
            GeneratedTextFlowTerminal::OutputBoundExhausted
        );
    }

    #[test]
    fn pressure_cancellation_bounds_and_missing_close_remain_distinct() {
        let input = concat!(
            "{\"response\":\"one\",\"done\":false}\n",
            "{\"response\":\"two\",\"done\":true}\n",
        );
        let pressure = decode(Cursor::new(input), 64, &mut |_| {
            StreamingChunkDisposition::Backpressured
        });
        assert_eq!(
            *pressure.terminal(),
            conduit_ai::GeneratedTextFlowTerminal::Backpressured
        );
        let cancelled = decode(Cursor::new(input), 64, &mut |_| {
            StreamingChunkDisposition::Cancel
        });
        assert_eq!(
            *cancelled.terminal(),
            conduit_ai::GeneratedTextFlowTerminal::Cancelled
        );
        let overflow = decode(
            Cursor::new("{\"response\":\"long\",\"done\":false}\n"),
            3,
            &mut |_| StreamingChunkDisposition::Accepted,
        );
        assert_eq!(
            *overflow.terminal(),
            conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted
        );
        let lost = decode(
            Cursor::new("{\"response\":\"ok\",\"done\":false}\n"),
            8,
            &mut |_| StreamingChunkDisposition::Accepted,
        );
        assert_eq!(
            *lost.terminal(),
            conduit_ai::GeneratedTextFlowTerminal::ProviderLost
        );
    }
}
