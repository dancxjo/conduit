//! Fixed single-request framing; no scheduling or native-session authority.
use super::super::tensor_wire::{read_part, write_part};
use super::NativeBackingRefusal;
use std::io::{Read, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Pending,
    Ready,
    Retired,
}
pub(super) struct Exchange {
    phase: Phase,
    request: [u8; 9],
    reply: [u8; 8],
    sent: usize,
    received: usize,
}
impl Exchange {
    pub(super) fn new() -> Self {
        Self {
            phase: Phase::Idle,
            request: [0; 9],
            reply: [0; 8],
            sent: 0,
            received: 0,
        }
    }
    pub(super) fn begin(&mut self, sequence: u32, value: f32) -> Result<(), NativeBackingRefusal> {
        if self.phase != Phase::Idle {
            return Err(NativeBackingRefusal::Protocol);
        }
        self.request[0] = 1;
        self.request[1..5].copy_from_slice(&sequence.to_le_bytes());
        self.request[5..].copy_from_slice(&value.to_bits().to_le_bytes());
        self.reply.fill(0);
        self.sent = 0;
        self.received = 0;
        self.phase = Phase::Pending;
        Ok(())
    }
    pub(super) fn wants_write(&self) -> bool {
        self.phase == Phase::Pending && self.sent < 9 || self.phase == Phase::Ready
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
        if self.sent < self.request.len() && !write_part(input, &self.request, &mut self.sent)? {
            return Ok(false);
        }
        if !read_part(output, &mut self.reply, &mut self.received)? {
            return Ok(false);
        }
        if self.reply[..4] != self.request[1..5] {
            return Err(NativeBackingRefusal::Protocol);
        }
        if self.reply[4..] != self.request[5..] {
            return Err(NativeBackingRefusal::InvalidOutput);
        }
        self.phase = Phase::Ready;
        Ok(true)
    }
    pub(super) fn take(
        &mut self,
        input: &mut impl Write,
    ) -> Result<Option<f32>, NativeBackingRefusal> {
        if self.phase != Phase::Ready {
            return Ok(None);
        }
        if !write_part(input, b"C", &mut 0)? {
            return Ok(None);
        }
        let value = f32::from_bits(u32::from_le_bytes(self.reply[4..].try_into().unwrap()));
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
#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
