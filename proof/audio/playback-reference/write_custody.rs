//! Fenced custody check for accepted render blocks and device progress.

use super::MAX_BLOCK;

const BUFFERED_BLOCKS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RenderBlock {
    pub(super) stream: u64,
    pub(super) start: u64,
    pub(super) len: usize,
    pub(super) samples: [i16; MAX_BLOCK],
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    WrongStream,
    InvalidExtent,
    Discontinuous,
    Full,
    CursorRegression,
    BeyondAccepted,
    StreamLost,
}

pub(super) struct AcceptedRender {
    stream: u64,
    blocks: [Option<RenderBlock>; BUFFERED_BLOCKS],
    head: usize,
    count: usize,
    accepted_end: u64,
    device_cursor: u64,
    lost: bool,
}

pub(super) struct ReservedWrite<'a> {
    render: &'a mut AcceptedRender,
    candidate: RenderBlock,
}

impl ReservedWrite<'_> {
    fn samples(&self) -> &[i16] {
        &self.candidate.samples[..self.candidate.len]
    }

    // The caller supplies the count actually accepted by the device. Dropping
    // the reservation before completion leaves accepted history untouched.
    pub(super) fn complete(mut self, accepted: usize) -> Result<(), Refusal> {
        if accepted == 0 || accepted > self.candidate.len {
            return Err(Refusal::InvalidExtent);
        }
        self.candidate.len = accepted;
        let tail = (self.render.head + self.render.count) % BUFFERED_BLOCKS;
        self.render.blocks[tail] = Some(self.candidate);
        self.render.count += 1;
        self.render.accepted_end = self.candidate.start + accepted as u64;
        Ok(())
    }
}

impl AcceptedRender {
    pub(super) fn for_stream(stream: u64) -> Self {
        Self {
            stream,
            blocks: [None; BUFFERED_BLOCKS],
            head: 0,
            count: 0,
            accepted_end: 0,
            device_cursor: 0,
            lost: false,
        }
    }

    fn check_stream(&self, stream: u64) -> Result<(), Refusal> {
        if stream == 0 || stream != self.stream {
            return Err(Refusal::WrongStream);
        }
        if self.lost {
            return Err(Refusal::StreamLost);
        }
        Ok(())
    }

    // This reservation precedes the device call. The exclusive borrow keeps
    // the slot available until the caller consumes or releases the reservation.
    pub(super) fn reserve(
        &mut self,
        stream: u64,
        start: u64,
        samples: &[i16],
    ) -> Result<ReservedWrite<'_>, Refusal> {
        self.check_stream(stream)?;
        if samples.is_empty() || samples.len() > MAX_BLOCK {
            return Err(Refusal::InvalidExtent);
        }
        if start != self.accepted_end {
            return Err(Refusal::Discontinuous);
        }
        start
            .checked_add(samples.len() as u64)
            .ok_or(Refusal::InvalidExtent)?;
        if self.count == BUFFERED_BLOCKS {
            return Err(Refusal::Full);
        }
        let mut owned = [0; MAX_BLOCK];
        owned[..samples.len()].copy_from_slice(samples);
        Ok(ReservedWrite {
            render: self,
            candidate: RenderBlock {
                stream,
                start,
                len: samples.len(),
                samples: owned,
            },
        })
    }

    pub(super) fn observe_device_cursor(
        &mut self,
        stream: u64,
        cursor: u64,
    ) -> Result<(), Refusal> {
        self.check_stream(stream)?;
        if cursor < self.device_cursor {
            return Err(Refusal::CursorRegression);
        }
        if cursor > self.accepted_end {
            return Err(Refusal::BeyondAccepted);
        }
        self.device_cursor = cursor;
        Ok(())
    }

    pub(super) fn take_completed(&mut self) -> Option<RenderBlock> {
        let block = self.blocks[self.head]?;
        if block.start + block.len as u64 > self.device_cursor {
            return None;
        }
        self.blocks[self.head] = None;
        self.head = (self.head + 1) % BUFFERED_BLOCKS;
        self.count -= 1;
        Some(block)
    }

    pub(super) fn lose_stream(&mut self, stream: u64) -> Result<(), Refusal> {
        self.check_stream(stream)?;
        self.blocks.fill(None);
        self.count = 0;
        self.lost = true;
        Ok(())
    }
}

#[test]
fn acceptance_and_device_progress_are_both_required() {
    let mut render = AcceptedRender::for_stream(5);
    assert_eq!(
        render.observe_device_cursor(5, 1),
        Err(Refusal::BeyondAccepted)
    );
    render
        .reserve(5, 0, &[10, 20])
        .unwrap()
        .complete(2)
        .unwrap();
    render.reserve(5, 2, &[30]).unwrap().complete(1).unwrap();
    assert_eq!(render.take_completed(), None);
    render.observe_device_cursor(5, 1).unwrap();
    assert_eq!(render.take_completed(), None);
    render.observe_device_cursor(5, 3).unwrap();
    for expected in [&[10, 20][..], &[30][..]] {
        let actual = render.take_completed().unwrap();
        assert_eq!(&actual.samples[..actual.len], expected);
    }
    assert_eq!(render.take_completed(), None);
}

#[test]
fn pressure_keeps_the_next_exact_range_and_a_gap_does_not_replace_it() {
    let mut render = AcceptedRender::for_stream(5);
    for frame in 0..BUFFERED_BLOCKS as u64 {
        render
            .reserve(5, frame, &[frame as i16])
            .unwrap()
            .complete(1)
            .unwrap();
    }
    let next = BUFFERED_BLOCKS as u64;
    assert_eq!(
        render.reserve(5, next, &[88]).map(|_| ()),
        Err(Refusal::Full)
    );
    render.observe_device_cursor(5, 1).unwrap();
    assert_eq!(render.take_completed().unwrap().start, 0);
    assert_eq!(
        render.reserve(5, next + 1, &[88]).map(|_| ()),
        Err(Refusal::Discontinuous)
    );
    render.reserve(5, next, &[88]).unwrap().complete(1).unwrap();
    render.observe_device_cursor(5, next + 1).unwrap();
    for frame in 1..=next {
        assert_eq!(render.take_completed().unwrap().start, frame);
    }
}

#[test]
fn stream_loss_discards_pending_reference_and_replacement_cannot_reuse_it() {
    let mut render = AcceptedRender::for_stream(5);
    render
        .reserve(5, 0, &[10, 20])
        .unwrap()
        .complete(2)
        .unwrap();
    render.observe_device_cursor(5, 1).unwrap();
    assert_eq!(
        render.observe_device_cursor(5, 0),
        Err(Refusal::CursorRegression)
    );
    assert_eq!(
        render.observe_device_cursor(6, 2),
        Err(Refusal::WrongStream)
    );
    render.lose_stream(5).unwrap();
    assert_eq!(render.take_completed(), None);
    assert_eq!(render.observe_device_cursor(5, 2), Err(Refusal::StreamLost));
    assert_eq!(
        render.reserve(6, 0, &[30]).map(|_| ()),
        Err(Refusal::WrongStream)
    );
}

#[test]
fn partial_and_cancelled_writes_publish_only_the_accepted_prefix() {
    let mut render = AcceptedRender::for_stream(5);
    {
        let cancelled = render.reserve(5, 0, &[10, 20, 30]).unwrap();
        assert_eq!(cancelled.samples(), &[10, 20, 30]);
    }
    assert_eq!(
        render.observe_device_cursor(5, 1),
        Err(Refusal::BeyondAccepted)
    );

    let write = render.reserve(5, 0, &[10, 20, 30]).unwrap();
    assert_eq!(write.samples(), &[10, 20, 30]);
    write.complete(2).unwrap();
    render.observe_device_cursor(5, 2).unwrap();
    let first = render.take_completed().unwrap();
    assert_eq!(&first.samples[..first.len], &[10, 20]);

    let remainder = render.reserve(5, 2, &[30]).unwrap();
    assert_eq!(remainder.complete(2), Err(Refusal::InvalidExtent));
    assert_eq!(
        render.observe_device_cursor(5, 3),
        Err(Refusal::BeyondAccepted)
    );
    render.reserve(5, 2, &[30]).unwrap().complete(1).unwrap();
    render.observe_device_cursor(5, 3).unwrap();
    let final_frame = render.take_completed().unwrap();
    assert_eq!(final_frame.start, 2);
    assert_eq!(&final_frame.samples[..final_frame.len], &[30]);
}
