//! One pre-admitted worker and one reusable input buffer for Whisper startup.
use super::{
    operation::{LaunchConfiguration, PreparedWindowLanguage},
    PendingRecognition, WhisperFailure, WhisperSpeechAdapter,
};
use conduit_language::LanguageRequest;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex, TryLockError,
};

#[cfg(target_os = "linux")]
use crate::{
    kernel_preparation::ImageMemoryLease,
    selected_native_source::{OwnedLinuxThread as JoinHandle, OwnedLinuxThreadJoinFailure},
};
#[cfg(not(target_os = "linux"))]
use std::thread::JoinHandle;

#[cfg(target_os = "linux")]
const LAUNCH_STACK_BYTES: u32 = 2 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAXIMUM_LAUNCH_MAPPING_BYTES: u32 = LAUNCH_STACK_BYTES + 64 * 1024;

enum Slot {
    Idle(Vec<u8>),
    Requested(Vec<u8>),
    Launching,
    Ready(Vec<u8>, Result<PendingRecognition, WhisperFailure>),
    Stopped,
}

struct Mailbox {
    slot: Mutex<Slot>,
    changed: Condvar,
    cancelled: AtomicBool,
}

pub(crate) struct WhisperWindowWorker {
    mailbox: Arc<Mailbox>,
    #[cfg(target_os = "linux")]
    worker: Option<JoinHandle>,
    #[cfg(not(target_os = "linux"))]
    worker: Option<JoinHandle<()>>,
    // Field cleanup follows Drop, which joins the worker and retires its pending child.
    #[cfg(target_os = "linux")]
    _image_memory: Option<ImageMemoryLease>,
}

impl WhisperWindowWorker {
    #[cfg(target_os = "linux")]
    fn preparation_heap_bytes(adapter: &WhisperSpeechAdapter, capacity: usize) -> Option<usize> {
        if !(1..=conduit_audio::MAXIMUM_PCM_CLIP_BYTES).contains(&capacity) {
            return None;
        }
        capacity
            .checked_add(core::mem::size_of::<Mailbox>() + 2 * core::mem::size_of::<usize>())?
            .checked_add(adapter.workspace.as_os_str().len())?
            .checked_add(JoinHandle::STARTUP_CONTROL_MAX_BYTES)
    }

    pub(crate) fn prepare(
        adapter: &WhisperSpeechAdapter,
        language: &LanguageRequest,
        capacity: usize,
    ) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        {
            let heap_bytes = Self::preparation_heap_bytes(adapter, capacity)
                .ok_or("invalid Whisper launch backing")?;
            Self::prepare_with_bounds(
                adapter,
                language,
                capacity,
                heap_bytes,
                MAXIMUM_LAUNCH_MAPPING_BYTES,
                None,
            )
        }
        #[cfg(not(target_os = "linux"))]
        Self::start(adapter, language, capacity)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn prepare_on_image(
        adapter: &WhisperSpeechAdapter,
        language: &LanguageRequest,
        capacity: usize,
        ledger: &crate::kernel_preparation::KernelResourceLedger,
    ) -> Result<Self, String> {
        if adapter.process_address_space_bytes.is_none() {
            return Err("selected IMAGE requires a capped Whisper process".into());
        }
        let heap = Self::preparation_heap_bytes(adapter, capacity)
            .ok_or("invalid Whisper launch backing")?;
        let lease = ledger.fund_tick_preparation(Self::lease_bytes(heap)?)?;
        Self::prepare_with_bounds(
            adapter,
            language,
            capacity,
            heap,
            MAXIMUM_LAUNCH_MAPPING_BYTES,
            Some(lease),
        )
    }

    #[cfg(target_os = "linux")]
    fn lease_bytes(heap: usize) -> Result<usize, String> {
        heap.checked_add(MAXIMUM_LAUNCH_MAPPING_BYTES as usize)
            .and_then(|bytes| bytes.checked_add(ImageMemoryLease::owned_backing_bytes()))
            .ok_or_else(|| "Whisper launch lease backing overflow".into())
    }

    #[cfg(target_os = "linux")]
    fn prepare_with_bounds(
        adapter: &WhisperSpeechAdapter,
        language: &LanguageRequest,
        capacity: usize,
        heap_bytes: usize,
        stack_mapping_bytes: u32,
        image_memory: Option<ImageMemoryLease>,
    ) -> Result<Self, String> {
        let required = Self::preparation_heap_bytes(adapter, capacity)
            .ok_or("invalid Whisper launch backing")?;
        let retained = Self::lease_bytes(required)?;
        if heap_bytes < required
            || stack_mapping_bytes < MAXIMUM_LAUNCH_MAPPING_BYTES
            || image_memory
                .as_ref()
                .is_some_and(|lease| lease.reserved_bytes() < retained)
        {
            return Err("Whisper launch backing reservation is too small".into());
        }
        let mut worker = Self::start(adapter, language, capacity)?;
        worker._image_memory = image_memory;
        Ok(worker)
    }

    fn start(
        adapter: &WhisperSpeechAdapter,
        language: &LanguageRequest,
        capacity: usize,
    ) -> Result<Self, String> {
        let language = PreparedWindowLanguage::prepare(adapter, language)
            .map_err(|error| format!("prepare Whisper launch Language: {error}"))?;
        // The adapter owns its workspace until this worker has retired.
        let discovery = Arc::clone(&adapter.discovery);
        let workspace = adapter.workspace.clone();
        let limits = adapter.limits;
        #[cfg(target_os = "linux")]
        let process_address_space_bytes = adapter.process_address_space_bytes;
        let mailbox = Arc::new(Mailbox {
            slot: Mutex::new(Slot::Idle(Vec::with_capacity(capacity))),
            changed: Condvar::new(),
            cancelled: AtomicBool::new(false),
        });
        let worker_mailbox = Arc::clone(&mailbox);
        let serve = move || {
            let configuration = LaunchConfiguration {
                discovery: &discovery,
                workspace: &workspace,
                limits,
                #[cfg(target_os = "linux")]
                process_address_space_bytes,
            };
            worker_mailbox.serve(&configuration, &language);
        };
        #[cfg(target_os = "linux")]
        let worker = JoinHandle::spawn_bounded(
            LAUNCH_STACK_BYTES,
            MAXIMUM_LAUNCH_MAPPING_BYTES,
            move |_| serve(),
        )
        .map_err(|error| format!("prepare Whisper launch worker: {error:?}"))?;
        #[cfg(not(target_os = "linux"))]
        let worker = std::thread::Builder::new()
            .name("conduit-whisper-window".into())
            .spawn(serve)
            .map_err(|error| format!("prepare Whisper launch worker: {error}"))?;
        Ok(Self {
            mailbox,
            worker: Some(worker),
            #[cfg(target_os = "linux")]
            _image_memory: None,
        })
    }

    pub(crate) fn dispatch(&mut self, clip: &[u8]) -> Result<(), WhisperFailure> {
        // The worker only waits or transfers ownership under this lock.
        // It holds no lock during hashing, filesystem I/O or provider startup.
        let mut slot = self
            .mailbox
            .slot
            .lock()
            .map_err(|_| WhisperFailure::ProviderLost)?;
        let Slot::Idle(input) = &mut *slot else {
            return Err(WhisperFailure::ProviderLost);
        };
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return Err(WhisperFailure::ProviderLost);
        }
        if clip.len() > input.capacity() {
            return Err(WhisperFailure::AudioOverflow);
        }
        input.clear();
        input.extend_from_slice(clip);
        *slot = Slot::Requested(core::mem::take(input));
        self.mailbox.changed.notify_one();
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> Result<Option<PendingRecognition>, WhisperFailure> {
        let mut slot = match self.mailbox.slot.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Poisoned(_)) => return Err(WhisperFailure::ProviderLost),
        };
        if matches!(&*slot, Slot::Ready(..)) {
            let Slot::Ready(input, result) = core::mem::replace(&mut *slot, Slot::Stopped) else {
                unreachable!("checked reply slot");
            };
            *slot = Slot::Idle(input);
            return result.map(Some);
        }
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return Err(WhisperFailure::ProviderLost);
        }
        Ok(None)
    }
}

impl Mailbox {
    fn serve(&self, configuration: &LaunchConfiguration<'_>, language: &PreparedWindowLanguage) {
        loop {
            let mut slot = self.slot.lock().unwrap();
            while !matches!(&*slot, Slot::Requested(_) | Slot::Stopped) {
                slot = self.changed.wait(slot).unwrap();
            }
            let Slot::Requested(input) = core::mem::replace(&mut *slot, Slot::Launching) else {
                return;
            };
            drop(slot);
            let result = configuration
                .begin_prepared_clip(&input, language, || self.cancelled.load(Ordering::Acquire));
            let mut slot = self.slot.lock().unwrap();
            if matches!(&*slot, Slot::Stopped) {
                return;
            }
            *slot = Slot::Ready(input, result);
        }
    }
}

impl Drop for WhisperWindowWorker {
    fn drop(&mut self) {
        self.mailbox.cancelled.store(true, Ordering::Release);
        let pending = {
            let mut slot = self
                .mailbox
                .slot
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            core::mem::replace(&mut *slot, Slot::Stopped)
        };
        self.mailbox.changed.notify_one();
        // An unread result can own a provider child and its private turn files.
        drop(pending);
        if let Some(worker) = self.worker.take() {
            #[cfg(target_os = "linux")]
            if let Some(lease) =
                lease_after_join(self._image_memory.take(), worker.join_with_status())
            {
                // The thread primitive also preserves its stack on unknown
                // termination. Keep this charge for the lifetime of the IMAGE.
                core::mem::forget(lease);
            }
            #[cfg(not(target_os = "linux"))]
            let _ = worker.join();
        }
    }
}

#[cfg(target_os = "linux")]
fn lease_after_join(
    lease: Option<ImageMemoryLease>,
    result: Result<(), OwnedLinuxThreadJoinFailure>,
) -> Option<ImageMemoryLease> {
    if result == Err(OwnedLinuxThreadJoinFailure::TerminationUnknown) {
        lease
    } else {
        None
    }
}

#[cfg(all(test, unix))]
mod tests;
