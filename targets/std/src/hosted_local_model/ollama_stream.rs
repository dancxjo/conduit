//! Bounded incremental Ollama generation below the portable text Flow.

use super::StreamingChunkDisposition;
use conduit_ai::GeneratedTextFlowTerminal as Terminal;
use serde::Deserialize;
#[cfg(test)]
use std::io::BufRead;
use std::io::BufReader;

mod reply_line;
mod request_body;
use reply_line::LineState;
pub(super) use reply_line::ReplyLine;
use request_body::RequestBody;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::task::Poll;
use std::time::Duration;

const MAXIMUM_LINE_BYTES: usize = conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_BYTES + 8 * 1024;

pub(super) fn prepare_reply_line() -> ReplyLine {
    ReplyLine::new(MAXIMUM_LINE_BYTES)
}
const PIPE_READ_BUFFER_BYTES: usize = 8 * 1024;

#[derive(Deserialize)]
struct GenerateChunk {
    response: String,
    #[serde(default)]
    done: bool,
    done_reason: Option<String>,
}

impl GenerateChunk {
    fn terminal(&self) -> Option<Terminal> {
        self.done.then_some(match self.done_reason.as_deref() {
            Some("length") => Terminal::OutputBoundExhausted,
            Some("stop") | None => Terminal::Completed,
            Some(_) => Terminal::ProviderLost,
        })
    }
}

pub(super) fn generate(
    endpoint: &str,
    timeout_seconds: &str,
    body: Vec<u8>,
    maximum_output_bytes: u64,
    sink: &mut dyn FnMut(&conduit_ai::GeneratedTextChunk) -> StreamingChunkDisposition,
) -> conduit_ai::GeneratedTextFlowEvidence {
    if conduit_ai::BoundedGeneratedTextFlow::new(maximum_output_bytes).is_none() {
        return empty(Terminal::OutputBoundExhausted);
    }
    let mut reply_line = prepare_reply_line();
    let mut session = match Session::spawn(endpoint, timeout_seconds, maximum_output_bytes) {
        Ok(session) => session,
        Err(evidence) => return evidence,
    };
    loop {
        match session.next(&body, &mut reply_line) {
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
    request: Option<RequestBody<ChildStdin>>,
    reader: BufReader<ChildStdout>,
    flow: conduit_ai::BoundedGeneratedTextFlow,
    finished: bool,
    terminal_after_chunk: Option<Terminal>,
}

impl Session {
    pub(super) fn spawn(
        endpoint: &str,
        timeout_seconds: &str,
        maximum_output_bytes: u64,
    ) -> Result<Self, conduit_ai::GeneratedTextFlowEvidence> {
        let Some(flow) = conduit_ai::BoundedGeneratedTextFlow::new(maximum_output_bytes) else {
            return Err(empty(Terminal::OutputBoundExhausted));
        };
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
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost));
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost));
        };
        if crate::hosted_process::prepare_pipe(&stdin).is_err()
            || crate::hosted_process::prepare_pipe(&stdout).is_err()
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(empty(conduit_ai::GeneratedTextFlowTerminal::ProviderLost));
        }
        Ok(Self {
            child,
            request: Some(RequestBody::new(stdin)),
            reader: BufReader::with_capacity(PIPE_READ_BUFFER_BYTES, stdout),
            flow,
            finished: false,
            terminal_after_chunk: None,
        })
    }

    pub(super) fn next(&mut self, body: &[u8], reply_line: &mut ReplyLine) -> Step {
        loop {
            if let Poll::Ready(step) = self.poll_next(body, reply_line) {
                return step;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub(super) fn poll_next(&mut self, body: &[u8], reply_line: &mut ReplyLine) -> Poll<Step> {
        if self.finished {
            return Poll::Ready(Step::Terminal(self.flow.finish(Terminal::ProviderLost)));
        }
        if let Some(request) = &mut self.request {
            match request.poll_write(body) {
                Ok(Poll::Ready(())) => self.request = None,
                Ok(Poll::Pending) => return Poll::Pending,
                Err(_) => {
                    return Poll::Ready(Step::Terminal(self.finish(Terminal::ProviderLost)));
                }
            }
        }
        if let Some(terminal) = self.terminal_after_chunk {
            return self.poll_exit(terminal);
        }

        match reply_line.read(&mut self.reader) {
            Ok(LineState::Complete) => {}
            Ok(LineState::Pending) => return Poll::Pending,
            Ok(LineState::BoundExceeded) => {
                return Poll::Ready(Step::Terminal(self.finish(Terminal::OutputBoundExhausted)));
            }
            Ok(LineState::Disconnected) | Err(_) => {
                return Poll::Ready(Step::Terminal(self.finish(Terminal::ProviderLost)));
            }
        }
        let response = serde_json::from_slice::<GenerateChunk>(reply_line.bytes());
        reply_line.clear();
        let Ok(response) = response else {
            return Poll::Ready(Step::Terminal(self.finish(Terminal::ProviderLost)));
        };
        self.terminal_after_chunk = response.terminal();
        if response.response.is_empty() {
            return match self.terminal_after_chunk {
                Some(terminal) => self.poll_exit(terminal),
                None => Poll::Pending,
            };
        }
        let Ok(chunk) =
            conduit_ai::GeneratedTextChunk::new(self.flow.next_sequence(), response.response)
        else {
            return Poll::Ready(Step::Terminal(self.finish(Terminal::OutputBoundExhausted)));
        };
        if self.flow.admit(&chunk).is_err() {
            return Poll::Ready(Step::Terminal(self.finish(Terminal::OutputBoundExhausted)));
        }
        Poll::Ready(Step::Chunk(chunk))
    }

    fn poll_exit(&mut self, expected: Terminal) -> Poll<Step> {
        let terminal = match self.child.try_wait() {
            Ok(None) => return Poll::Pending,
            Ok(Some(status)) if status.success() => expected,
            Ok(Some(_)) => Terminal::ProviderLost,
            Err(_) => return Poll::Ready(Step::Terminal(self.finish(Terminal::ProviderLost))),
        };
        self.finished = true;
        Poll::Ready(Step::Terminal(self.flow.finish(terminal)))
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
fn decode(
    reader: impl BufRead,
    maximum_output_bytes: u64,
    sink: &mut dyn FnMut(&conduit_ai::GeneratedTextChunk) -> StreamingChunkDisposition,
) -> conduit_ai::GeneratedTextFlowEvidence {
    let Some(mut flow) = conduit_ai::BoundedGeneratedTextFlow::new(maximum_output_bytes) else {
        return empty(conduit_ai::GeneratedTextFlowTerminal::OutputBoundExhausted);
    };
    let mut terminal = Terminal::ProviderLost;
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
        let response_terminal = response.terminal();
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
        if let Some(response_terminal) = response_terminal {
            terminal = response_terminal;
            break;
        }
    }
    flow.finish(terminal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn invalid_output_extent_refuses_before_constructing_the_stream_process() {
        let probe = crate::allocation_probe::begin();
        let expected = empty(Terminal::OutputBoundExhausted);
        let refusal_bytes = probe.finish_bytes();
        let probe = crate::allocation_probe::begin();
        let outcome = Session::spawn("http://127.0.0.1:1", "1", 0);
        assert_eq!(probe.finish_bytes(), refusal_bytes);
        let Err(evidence) = outcome else {
            panic!("zero output extent entered provider execution");
        };
        assert_eq!(evidence.terminal(), expected.terminal());
    }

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
    fn provider_token_limit_retains_visible_prefix_and_reports_exhaustion() {
        for (body, expected_prefix) in [
            (r#"{"response":"","done":true,"done_reason":"length"}"#, ""),
            (
                r#"{"response":"partial","done":true,"done_reason":"length"}"#,
                "partial",
            ),
        ] {
            let mut visible = String::new();
            let evidence = decode(Cursor::new(body), 64, &mut |chunk| {
                visible.push_str(chunk.text().as_str());
                StreamingChunkDisposition::Accepted
            });
            assert_eq!(visible, expected_prefix);
            assert_eq!(*evidence.generated_bytes(), expected_prefix.len() as u64);
            assert_eq!(*evidence.terminal(), Terminal::OutputBoundExhausted);
        }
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
