//! Fixed single-request framing; no scheduling or native-session authority.
use super::NativeBackingRefusal;
use crate::native_model_backing::{Layout, MAX_PORTS};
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
    request: [u8; 5 + MAX_PORTS * 4],
    reply: [u8; 4 + MAX_PORTS * 4],
    sent: usize,
    received: usize,
}
impl Exchange {
    pub(super) fn new(layout: Layout) -> Self {
        Self {
            phase: Phase::Idle,
            layout,
            request: [0; 5 + MAX_PORTS * 4],
            reply: [0; 4 + MAX_PORTS * 4],
            sent: 0,
            received: 0,
        }
    }
    pub(super) fn begin(
        &mut self,
        sequence: u32,
        values: &[f32],
    ) -> Result<(), NativeBackingRefusal> {
        if self.phase != Phase::Idle {
            return Err(NativeBackingRefusal::Protocol);
        }
        if values.len() != self.layout.count() {
            return Err(NativeBackingRefusal::InvalidInput);
        }
        self.request[0] = 1;
        self.request[1..5].copy_from_slice(&sequence.to_le_bytes());
        for (slot, value) in self.request[5..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(values)
        {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        self.reply.fill(0);
        self.sent = 0;
        self.received = 0;
        self.phase = Phase::Pending;
        Ok(())
    }
    pub(super) fn wants_write(&self) -> bool {
        self.phase == Phase::Pending && self.sent < 5 + self.layout.bytes()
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
        if self.sent < 5 + self.layout.bytes() {
            match input.write(&self.request[self.sent..5 + self.layout.bytes()]) {
                Ok(0) => return Err(NativeBackingRefusal::Io),
                Ok(n) => self.sent += n,
                Err(error) if pending(&error) => return Ok(false),
                Err(_) => return Err(NativeBackingRefusal::Io),
            }
            if self.sent < 5 + self.layout.bytes() {
                return Ok(false);
            }
        }
        match output.read(&mut self.reply[self.received..4 + self.layout.bytes()]) {
            Ok(0) => return Err(NativeBackingRefusal::ProviderLost),
            Ok(n) => self.received += n,
            Err(error) if pending(&error) => return Ok(false),
            Err(_) => return Err(NativeBackingRefusal::Io),
        }
        if self.received < 4 + self.layout.bytes() {
            return Ok(false);
        }
        if self.reply[..4] != self.request[1..5] {
            return Err(NativeBackingRefusal::Protocol);
        }
        for i in 0..self.layout.count() {
            let src = 5 + self.layout.source_index(i) * 4;
            let dst = 4 + i * 4;
            if self.reply[dst..dst + 4] != self.request[src..src + 4] {
                return Err(NativeBackingRefusal::InvalidOutput);
            }
        }
        self.phase = Phase::Ready;
        Ok(true)
    }
    pub(super) fn take(
        &mut self,
        input: &mut impl Write,
    ) -> Result<Option<[f32; MAX_PORTS]>, NativeBackingRefusal> {
        if self.phase != Phase::Ready {
            return Ok(None);
        }
        match input.write(b"C") {
            Ok(1) => {}
            Ok(_) => return Err(NativeBackingRefusal::Io),
            Err(error) if pending(&error) => return Ok(None),
            Err(_) => return Err(NativeBackingRefusal::Io),
        }
        let mut value = [0.; MAX_PORTS];
        for (slot, bytes) in value.iter_mut().zip(self.reply[4..].as_chunks::<4>().0) {
            *slot = f32::from_le_bytes(*bytes);
        }
        self.phase = Phase::Idle;
        self.reply.fill(0);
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
