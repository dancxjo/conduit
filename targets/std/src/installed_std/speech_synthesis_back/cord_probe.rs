//! Temporary installed-owner timing witness for one bounded acoustic trial.
use std::io::{Cursor, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
struct Block {
    request: u32,
    bytes: u32,
    seen_us: u64,
    ready_us: Option<u64>,
}

pub(in super::super) struct CordProbe {
    stage: &'static str,
    started: Instant,
    epoch_us: u128,
    blocks: [Option<Block>; 256],
    used: usize,
    flushed: usize,
}

impl CordProbe {
    pub(in super::super) fn prepare(stage: &'static str) -> Box<Self> {
        Box::new(Self {
            stage,
            started: Instant::now(),
            epoch_us: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros(),
            blocks: [None; 256],
            used: 0,
            flushed: 0,
        })
    }

    pub(in super::super) fn observe(&mut self, request: u32, bytes: u32, ready: bool) {
        let index =
            if self.used > 0 && self.blocks[self.used - 1].is_some_and(|b| b.request == request) {
                self.used - 1
            } else if self.used < self.blocks.len() {
                self.used += 1;
                self.used - 1
            } else {
                return;
            };
        if self.blocks[index].is_some() && !ready {
            return;
        }
        let now = self.started.elapsed().as_micros() as u64;
        let block = self.blocks[index].get_or_insert(Block {
            request,
            bytes,
            seen_us: now,
            ready_us: None,
        });
        if ready {
            block.ready_us = Some(now);
            if self.used - self.flushed == 8 {
                self.flush_receipt();
            }
        }
    }

    fn flush_receipt(&mut self) {
        let mut batch = [0u8; 2048];
        let mut writer = Cursor::new(&mut batch[..]);
        for ordinal in self.flushed..self.used {
            let Some(block) = self.blocks[ordinal] else {
                return;
            };
            if writeln!(writer, "conduit-proof pcm-cord stage={} ordinal={ordinal} request={} bytes={} first_epoch_us={} ready_epoch_us={:?}", self.stage, block.request, block.bytes, self.epoch_us + u128::from(block.seen_us), block.ready_us.map(|n| self.epoch_us + u128::from(n))).is_err() {
                return;
            }
        }
        let written = writer.position() as usize;
        if written > 0 {
            // Diagnostics must never retry or change the disposition of a Step.
            self.flushed = self.used;
            let _ = std::io::stderr().lock().write_all(&batch[..written]);
        }
    }
}

impl Drop for CordProbe {
    fn drop(&mut self) {
        self.flush_receipt();
    }
}
