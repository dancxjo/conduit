//! Fixed single-request framing; no scheduling or native-session authority.
use super::NativeBackingRefusal;
use crate::native_model_backing::layout::MAX_WIRE;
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
    request: [u8; 5 + MAX_WIRE],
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
            request: [0; 5 + MAX_WIRE],
            reply,
            sent: 0,
            received: 0,
        })
    }
    pub(super) fn reply_capacity(&self) -> usize {
        self.reply.capacity()
    }
    pub(super) fn begin(
        &mut self,
        sequence: u32,
        values: &[u8],
    ) -> Result<(), NativeBackingRefusal> {
        if self.phase != Phase::Idle {
            return Err(NativeBackingRefusal::Protocol);
        }
        self.layout
            .pack(values, &mut self.request[5..5 + self.layout.wire_bytes()])?;
        self.request[0] = 1;
        self.request[1..5].copy_from_slice(&sequence.to_le_bytes());
        // Completion requires every byte to be overwritten for this request.
        self.sent = 0;
        self.received = 0;
        self.phase = Phase::Pending;
        Ok(())
    }
    pub(super) fn wants_write(&self) -> bool {
        self.phase == Phase::Pending && self.sent < 5 + self.layout.wire_bytes()
            || self.phase == Phase::Ready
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
        if self.sent < 5 + self.layout.wire_bytes() {
            match input.write(&self.request[self.sent..5 + self.layout.wire_bytes()]) {
                Ok(0) => return Err(NativeBackingRefusal::Io),
                Ok(n) => self.sent += n,
                Err(error) if pending(&error) => return Ok(false),
                Err(_) => return Err(NativeBackingRefusal::Io),
            }
            if self.sent < 5 + self.layout.wire_bytes() {
                return Ok(false);
            }
        }
        if !crate::native_model_backing::protocol::reply::poll(
            output,
            self.request[1..5].try_into().unwrap(),
            &mut self.reply,
            &mut self.received,
        )? {
            return Ok(false);
        }
        if self.layout == Layout::Sequence
            && self.request[5 + self.layout.bytes()] != self.reply[4 + self.layout.bytes()]
        {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        for i in 0..self.layout.count() {
            let src = self.layout.range(self.layout.source_index(i));
            let dst = self.layout.active_range(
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
        self.phase = Phase::Ready;
        Ok(true)
    }
    pub(super) fn take(
        &mut self,
        input: &mut impl Write,
    ) -> Result<Option<&[u8]>, NativeBackingRefusal> {
        if self.phase != Phase::Ready {
            return Ok(None);
        }
        // Only lend the checked payload. Padding and the width tag stay in
        // the transport, and reuse requires a complete overwrite before another borrow.
        let value = if self.layout == Layout::Expand {
            &self.reply[4..]
        } else {
            self.layout.unpack(&self.reply[4..])?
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
