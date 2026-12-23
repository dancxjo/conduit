//! Fixed single-request framing; no scheduling or native-session authority.
use super::NativeBackingRefusal;
use crate::native_model_backing::protocol::{reply, request};
use crate::native_model_backing::Layout;
use std::io::{self, Read, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Pending,
    Ready,
    Retired,
}
pub(super) struct Exchange {
    phase: Phase,
    layout: Layout,
    request: Vec<u8>,
    reply: Vec<u8>,
    sent: usize,
    received: usize,
}
impl Exchange {
    pub(super) fn prepare(layout: Layout) -> Result<Self, NativeBackingRefusal> {
        let reply = crate::native_model_backing::protocol::reply::prepare(layout.reply_bytes())?;
        Ok(Self {
            phase: Phase::Idle,
            layout,
            request: request::prepare(layout.wire_bytes())?,
            reply,
            sent: 0,
            received: 0,
        })
    }
    pub(super) fn frame_capacity(&self) -> u64 {
        self.reply.capacity() as u64 + self.request.capacity() as u64
    }
    #[cfg(test)]
    pub(super) fn begin(
        &mut self,
        sequence: u32,
        values: &[u8],
    ) -> Result<(), NativeBackingRefusal> {
        self.begin_parts(sequence, &[values])
    }
    pub(super) fn begin_parts(
        &mut self,
        sequence: u32,
        values: &[&[u8]],
    ) -> Result<(), NativeBackingRefusal> {
        if self.phase != Phase::Idle {
            return Err(NativeBackingRefusal::Protocol);
        }
        request::encode(&mut self.request, sequence, |frame| {
            self.layout.pack_parts(values, frame)
        })?;
        // Completion requires every byte to be overwritten for this request.
        self.sent = 0;
        self.received = 0;
        self.phase = Phase::Pending;
        Ok(())
    }
    pub(super) fn wants_write(&self) -> bool {
        self.phase == Phase::Pending && self.sent < self.request.len() || self.phase == Phase::Ready
    }
    pub(super) fn poll(
        &mut self,
        input: &mut impl Write,
        output: &mut impl Read,
    ) -> Result<bool, NativeBackingRefusal> {
        match self.phase {
            Phase::Ready => return Ok(true),
            Phase::Pending => {}
            _ => return Err(NativeBackingRefusal::Protocol),
        }
        if self.sent < self.request.len() && !request::poll(input, &self.request, &mut self.sent)? {
            return Ok(false);
        }
        let before = self.received;
        let sequence = self.request[1..5].try_into().unwrap();
        let complete = if self.layout == Layout::Sequence {
            reply::poll_bounded(
                output,
                sequence,
                &mut self.reply,
                &mut self.received,
                self.layout.elements()[0].byte_width() as usize,
            )?
        } else {
            reply::poll(output, sequence, &mut self.reply, &mut self.received)?
        };
        if self.layout == Layout::Expand {
            // A read may end inside the sequence header or the repeated scalar.
            // Check only newly arrived payload bytes, preserving their byte phase.
            let start = before.max(4);
            if self.received > start {
                let scalar = &self.request[5..9];
                if self.reply[start..self.received]
                    .iter()
                    .enumerate()
                    .any(|(i, byte)| *byte != scalar[(start - 4 + i) % scalar.len()])
                {
                    self.phase = Phase::Retired;
                    return Err(NativeBackingRefusal::InvalidOutput);
                }
            }
        }
        if !complete {
            return Ok(false);
        }
        if self.layout != Layout::Expand {
            self.check_inline_reply()?;
        }
        self.phase = Phase::Ready;
        Ok(true)
    }
    fn check_inline_reply(&self) -> Result<(), NativeBackingRefusal> {
        if self.layout == Layout::Window {
            return self
                .layout
                .valid_output(&self.reply[4..self.received])
                .then_some(())
                .ok_or(NativeBackingRefusal::InvalidOutput);
        }
        if self.layout == Layout::Sequence {
            let expected = self.layout.unpack(&self.request[5..])?;
            return if self.reply[reply::BOUNDED_HEADER..self.received] == *expected {
                Ok(())
            } else {
                Err(NativeBackingRefusal::InvalidOutput)
            };
        }
        for i in 0..self.layout.outputs().len() {
            let src = self.layout.range(self.layout.source_index(i));
            let dst = self.layout.output_range(
                i,
                self.layout
                    .output_width(*self.layout.widths().last().unwrap()),
            );
            let expected = &self.request[5..][src];
            if self.reply[4..][dst]
                .chunks_exact(expected.len())
                .any(|v| v != expected)
            {
                return Err(NativeBackingRefusal::InvalidOutput);
            }
        }
        Ok(())
    }
    pub(super) fn take(
        &mut self,
        input: &mut impl Write,
    ) -> Result<Option<&[u8]>, NativeBackingRefusal> {
        if self.phase != Phase::Ready {
            return Ok(None);
        }
        // A shorter successor must never expose the previous frame's tail.
        let value = match self.layout {
            Layout::Sequence => &self.reply[reply::BOUNDED_HEADER..self.received],
            _ => &self.reply[4..self.received],
        };
        match input.write(b"C") {
            Ok(1) => {}
            Ok(_) => return Err(NativeBackingRefusal::Io),
            Err(error) if pending(&error) => return Ok(None),
            Err(_) => return Err(NativeBackingRefusal::Io),
        }
        self.phase = Phase::Idle;
        Ok(Some(value))
    }
    pub(super) fn revoke(&mut self) {
        self.phase = Phase::Retired;
        self.reply.fill(0);
        self.request.fill(0);
    }
}
fn pending(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}
#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
