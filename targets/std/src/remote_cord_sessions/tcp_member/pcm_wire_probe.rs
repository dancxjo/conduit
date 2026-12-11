//! Temporary bounded source-side timing for the selected PCM Cord.
use std::io::Write;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(super) struct WireProbe {
    epoch: u128,
    start: Instant,
    last_sweep: Instant,
    maximum_gap_us: u128,
    offered: Option<(u64, u128, u128)>,
    accepted: Option<(u128, u128)>,
}

impl WireProbe {
    pub(super) fn new() -> Self {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros();
        let now = Instant::now();
        Self {
            epoch,
            start: now,
            last_sweep: now,
            maximum_gap_us: 0,
            offered: None,
            accepted: None,
        }
    }

    pub(super) fn sweep(&mut self, now: Instant) {
        self.maximum_gap_us = self
            .maximum_gap_us
            .max(now.duration_since(self.last_sweep).as_micros());
        self.last_sweep = now;
    }

    pub(super) fn offered(&mut self, sequence: u64, started: Instant) {
        let now = Instant::now();
        self.offered = Some((
            sequence,
            self.epoch + now.duration_since(self.start).as_micros(),
            now.duration_since(started).as_micros(),
        ));
        self.accepted = None;
        self.maximum_gap_us = 0;
    }

    pub(super) fn received(&mut self, event: super::MemberCordEvent, started: Instant) {
        let Some((sequence, offered, send_us)) = self.offered else {
            return;
        };
        let now = Instant::now();
        let epoch = self.epoch + now.duration_since(self.start).as_micros();
        let read_us = now.duration_since(started).as_micros();
        match event {
            super::MemberCordEvent::Accepted { sequence: seq } if seq == sequence => {
                self.accepted = Some((epoch, read_us));
            }
            super::MemberCordEvent::Delivered { sequence: seq } if seq == sequence => {
                if let Some((accepted, accept_read_us)) = self.accepted.take() {
                    let _ = writeln!(std::io::stderr().lock(), "conduit-proof pcm-wire sequence={sequence} offered_epoch_us={offered} accepted_epoch_us={accepted} delivered_epoch_us={epoch} send_us={send_us} accept_read_us={accept_read_us} deliver_read_us={read_us} max_sweep_gap_us={}", self.maximum_gap_us);
                }
                self.offered = None;
            }
            _ => {}
        }
    }
}
