//! Temporary installed-owner timing witness for one bounded acoustic trial.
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
        }
    }
}

impl Drop for CordProbe {
    fn drop(&mut self) {
        for (ordinal, block) in self.blocks[..self.used].iter().flatten().enumerate() {
            eprintln!("conduit-proof pcm-cord stage={} ordinal={ordinal} request={} bytes={} first_epoch_us={} ready_epoch_us={:?}", self.stage, block.request, block.bytes, self.epoch_us + u128::from(block.seen_us), block.ready_us.map(|n| self.epoch_us + u128::from(n)));
        }
    }
}
