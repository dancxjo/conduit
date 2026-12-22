//! Bounded batches on the already selected system audio device.
use super::{PlaybackFailure, PlaybackSession, Shared, WorkerResult, SPOKEN_START_FRAMES};
use std::time::Duration;

const IDLE_BEFORE_SEAL: Duration = Duration::from_millis(150);

pub(super) fn clock_bursts(shared: Shared, mut device: Box<PlaybackSession>) -> WorkerResult {
    let result = play_bursts(&shared, &mut device);
    let (lock, ready) = &*shared;
    if let Ok(mut queue) = lock.lock() {
        queue.device_lifecycle = device.lifecycle();
        if let Err(error) = result {
            queue.failure = Some(error);
        }
        ready.notify_all();
    }
    (device, result)
}

fn play_bursts(shared: &Shared, device: &mut PlaybackSession) -> Result<(), PlaybackFailure> {
    let (lock, ready) = &**shared;
    loop {
        let count = {
            let mut queue = lock.lock().map_err(|_| PlaybackFailure::ProviderLost)?;
            loop {
                if queue.stop_requested || (queue.input_closed && queue.blocks.is_empty()) {
                    break 0;
                }
                if let Some(last) = queue.last_enqueue.filter(|_| !queue.blocks.is_empty()) {
                    let remaining = IDLE_BEFORE_SEAL.saturating_sub(last.elapsed());
                    if queue.started
                        || queue.input_closed
                        || queue.queued_frames >= SPOKEN_START_FRAMES
                        || remaining.is_zero()
                    {
                        queue.started = false;
                        break queue.blocks.len();
                    }
                    (queue, _) = ready
                        .wait_timeout(queue, remaining)
                        .map_err(|_| PlaybackFailure::ProviderLost)?;
                } else {
                    queue = ready
                        .wait(queue)
                        .map_err(|_| PlaybackFailure::ProviderLost)?;
                }
            }
        };
        if count == 0 {
            return device.stop();
        }
        for _ in 0..count {
            let block = {
                let mut queue = lock.lock().map_err(|_| PlaybackFailure::ProviderLost)?;
                if queue.stop_requested {
                    drop(queue);
                    return device.stop();
                }
                let block = queue
                    .blocks
                    .pop_front()
                    .ok_or(PlaybackFailure::InvalidLifecycle)?;
                queue.queued_frames -= u32::from(block.frames);
                ready.notify_all();
                block
            };
            device.write_frame(&block.bytes[..usize::from(block.length)])?;
            let mut queue = lock.lock().map_err(|_| PlaybackFailure::ProviderLost)?;
            queue.device_lifecycle = device.lifecycle();
            ready.notify_all();
        }
        // Keep the stream clock and receipts, but close this physical burst.
        // Later PCM was never part of this burst and is still in the queue.
        if lock
            .lock()
            .map_err(|_| PlaybackFailure::ProviderLost)?
            .stop_requested
        {
            return device.stop();
        }
        device.drain_burst()?;
        let mut queue = lock.lock().map_err(|_| PlaybackFailure::ProviderLost)?;
        queue.device_lifecycle = device.lifecycle();
        queue.drained_bursts += 1;
        ready.notify_all();
    }
}
