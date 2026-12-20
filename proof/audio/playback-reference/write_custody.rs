//! Fenced custody check for accepted render blocks and device progress.

use super::MAX_BLOCK;

const BUFFERED_BLOCKS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RenderBlock {
    start: u64,
    len: usize,
    samples: [i16; MAX_BLOCK],
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    WrongStream,
    InvalidExtent,
    Discontinuous,
    Full,
    CursorRegression,
    BeyondAccepted,
    StreamLost,
}

struct AcceptedRender {
    stream: u64,
    blocks: [Option<RenderBlock>; BUFFERED_BLOCKS],
    head: usize,
    count: usize,
    accepted_end: u64,
    device_cursor: u64,
    lost: bool,
}

impl AcceptedRender {
    fn for_stream(stream: u64) -> Self {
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

    // Called with the exact prefix the playback device accepted. A staged
    // block or an unsuccessful write cannot call this boundary.
    fn accept(&mut self, stream: u64, start: u64, samples: &[i16]) -> Result<(), Refusal> {
        self.check_stream(stream)?;
        if samples.is_empty() || samples.len() > MAX_BLOCK {
            return Err(Refusal::InvalidExtent);
        }
        if start != self.accepted_end {
            return Err(Refusal::Discontinuous);
        }
        let end = start
            .checked_add(samples.len() as u64)
            .ok_or(Refusal::InvalidExtent)?;
        if self.count == BUFFERED_BLOCKS {
            return Err(Refusal::Full);
        }
        let mut owned = [0; MAX_BLOCK];
        owned[..samples.len()].copy_from_slice(samples);
        let tail = (self.head + self.count) % BUFFERED_BLOCKS;
        self.blocks[tail] = Some(RenderBlock {
            start,
            len: samples.len(),
            samples: owned,
        });
        self.count += 1;
        self.accepted_end = end;
        Ok(())
    }

    fn observe_device_cursor(&mut self, stream: u64, cursor: u64) -> Result<(), Refusal> {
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

    fn take_completed(&mut self) -> Option<RenderBlock> {
        let block = self.blocks[self.head]?;
        if block.start + block.len as u64 > self.device_cursor {
            return None;
        }
        self.blocks[self.head] = None;
        self.head = (self.head + 1) % BUFFERED_BLOCKS;
        self.count -= 1;
        Some(block)
    }

    fn lose_stream(&mut self, stream: u64) -> Result<(), Refusal> {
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
    render.accept(5, 0, &[10, 20]).unwrap();
    render.accept(5, 2, &[30]).unwrap();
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
        render.accept(5, frame, &[frame as i16]).unwrap();
    }
    let next = BUFFERED_BLOCKS as u64;
    assert_eq!(render.accept(5, next, &[88]), Err(Refusal::Full));
    render.observe_device_cursor(5, 1).unwrap();
    assert_eq!(render.take_completed().unwrap().start, 0);
    assert_eq!(
        render.accept(5, next + 1, &[88]),
        Err(Refusal::Discontinuous)
    );
    render.accept(5, next, &[88]).unwrap();
    render.observe_device_cursor(5, next + 1).unwrap();
    for frame in 1..=next {
        assert_eq!(render.take_completed().unwrap().start, frame);
    }
}

#[test]
fn stream_loss_discards_pending_reference_and_replacement_cannot_reuse_it() {
    let mut render = AcceptedRender::for_stream(5);
    render.accept(5, 0, &[10, 20]).unwrap();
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
    assert_eq!(render.accept(6, 0, &[30]), Err(Refusal::WrongStream));
}
