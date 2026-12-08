//! One pre-admitted worker and one reusable input buffer for Whisper startup.
use super::{
    PendingRecognition, WhisperFailure, WhisperSpeechAdapter,
    operation::{LaunchConfiguration, PreparedWindowLanguage},
};
use conduit_language::LanguageRequest;
use std::sync::{
    Arc, Condvar, Mutex, TryLockError,
    atomic::{AtomicBool, Ordering},
};

#[cfg(target_os = "linux")]
use crate::{
    kernel_preparation::ImageMemoryLease,
    selected_native_source::{OwnedLinuxThread as JoinHandle, OwnedLinuxThreadJoinFailure},
};
#[cfg(test)]
use std::thread;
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
mod tests {
    use super::super::WhisperLimits;
    use super::super::tests::{discover, fixture, pcm};
    use super::*;
    use std::time::{Duration, Instant};

    #[cfg(target_os = "linux")]
    #[test]
    fn unconfirmed_join_keeps_the_image_charge_while_joined_panic_releases_it() {
        use crate::kernel_preparation::image_test_fixture;
        let mut host = crate::StdHost::new();
        host.kernel_resources
            .bind_image_bounds(&image_test_fixture::bounds())
            .unwrap();
        let memory = host.kernel_resources.image_memory_observer();
        let baseline = memory.load(Ordering::Acquire);
        let bytes = 256;
        let lease = host.kernel_resources.fund_tick_preparation(bytes).unwrap();
        let retained = lease_after_join(
            Some(lease),
            Err(OwnedLinuxThreadJoinFailure::TerminationUnknown),
        );
        assert_eq!(memory.load(Ordering::Acquire), baseline + bytes);
        assert!(retained.is_some());
        // The injected unknown result did not actually start an OS thread.
        drop(retained);
        let lease = host.kernel_resources.fund_tick_preparation(bytes).unwrap();
        let thread =
            JoinHandle::spawn_bounded(LAUNCH_STACK_BYTES, MAXIMUM_LAUNCH_MAPPING_BYTES, |_| {
                panic!("joined test worker panic")
            })
            .unwrap();
        let result = thread.join_with_status();
        assert_eq!(result, Err(OwnedLinuxThreadJoinFailure::Panicked));
        assert!(lease_after_join(Some(lease), result).is_none());
        assert_eq!(memory.load(Ordering::Acquire), baseline);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn launch_preparation_shares_coverage_and_fits_declared_storage() {
        let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
        let adapter = discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
            .unwrap();
        let language = crate::hosted_language::tests::request("language/english");
        let input = conduit_audio::MAXIMUM_PCM_CLIP_BYTES;
        let unsupported = crate::hosted_language::tests::request("language/french");
        assert!(WhisperWindowWorker::prepare(&adapter, &unsupported, input).is_err());
        assert_eq!(Arc::strong_count(&adapter.discovery), 1);

        let heap_limit = WhisperWindowWorker::preparation_heap_bytes(&adapter, input).unwrap();
        assert!(
            WhisperWindowWorker::prepare_with_bounds(
                &adapter,
                &language,
                input,
                heap_limit - 1,
                MAXIMUM_LAUNCH_MAPPING_BYTES,
                None,
            )
            .is_err()
        );
        assert!(
            WhisperWindowWorker::prepare_with_bounds(
                &adapter,
                &language,
                input,
                heap_limit,
                MAXIMUM_LAUNCH_MAPPING_BYTES - 1,
                None,
            )
            .is_err()
        );
        assert_eq!(Arc::strong_count(&adapter.discovery), 1);
        use crate::kernel_preparation::image_test_fixture;
        let mut host = crate::StdHost::new();
        host.kernel_resources
            .bind_image_bounds(&image_test_fixture::bounds())
            .unwrap();
        let memory = host.kernel_resources.image_memory_observer();
        let baseline = memory.load(Ordering::Acquire);
        let lease_bytes = WhisperWindowWorker::lease_bytes(heap_limit).unwrap();
        let short = host
            .kernel_resources
            .fund_tick_preparation(lease_bytes - 1)
            .unwrap();
        assert!(
            WhisperWindowWorker::prepare_with_bounds(
                &adapter,
                &language,
                input,
                heap_limit,
                MAXIMUM_LAUNCH_MAPPING_BYTES,
                Some(short),
            )
            .is_err()
        );
        assert_eq!(memory.load(Ordering::Acquire), baseline);
        assert_eq!(Arc::strong_count(&adapter.discovery), 1);
        let lease = host
            .kernel_resources
            .fund_tick_preparation(lease_bytes)
            .unwrap();
        let probe = crate::allocation_probe::begin();
        let worker = WhisperWindowWorker::prepare_with_bounds(
            &adapter,
            &language,
            input,
            heap_limit,
            MAXIMUM_LAUNCH_MAPPING_BYTES,
            Some(lease),
        )
        .unwrap();
        let requested_heap = probe.finish_bytes();
        assert!(
            requested_heap <= heap_limit,
            "{requested_heap} exceeds {heap_limit}"
        );
        assert_eq!(Arc::strong_count(&adapter.discovery), 2);
        let mapping = worker
            .worker
            .as_ref()
            .unwrap()
            .stack_mapping_bytes()
            .unwrap();
        assert!(mapping > LAUNCH_STACK_BYTES as usize);
        assert!(mapping <= MAXIMUM_LAUNCH_MAPPING_BYTES as usize);
        println!(
            "whisper launch requested_heap={requested_heap} heap_limit={heap_limit} stack_mapping={mapping}"
        );
        assert_eq!(memory.load(Ordering::Acquire), baseline + lease_bytes);
        drop(worker);
        assert_eq!(memory.load(Ordering::Acquire), baseline);

        assert_eq!(Arc::strong_count(&adapter.discovery), 1);
        drop(adapter);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_window_worker_reuses_its_only_slot_across_two_turns() {
        let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
        let mut adapter = discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
            .unwrap();
        let language = crate::hosted_language::tests::request("language/english");
        let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[0, 0])]).unwrap();
        let mut worker = WhisperWindowWorker::prepare(&adapter, &language, clip.len()).unwrap();
        #[cfg(target_os = "linux")]
        {
            let bytes = worker
                .worker
                .as_ref()
                .unwrap()
                .stack_mapping_bytes()
                .unwrap();
            assert!(bytes > LAUNCH_STACK_BYTES as usize);
            assert!(bytes <= MAXIMUM_LAUNCH_MAPPING_BYTES as usize);
        }
        assert!(matches!(
            worker.dispatch(&vec![0; clip.len() + 1]),
            Err(WhisperFailure::AudioOverflow)
        ));
        for _ in 0..2 {
            let probe = crate::allocation_probe::begin();
            let dispatched = worker.dispatch(&clip);
            assert_eq!(probe.finish_bytes(), 0);
            dispatched.unwrap();
            assert!(matches!(
                worker.dispatch(&clip),
                Err(WhisperFailure::ProviderLost)
            ));
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut operation = loop {
                let probe = crate::allocation_probe::begin();
                let pending = worker.poll();
                assert_eq!(probe.finish_bytes(), 0);
                if let Some(operation) = pending.unwrap() {
                    break operation;
                }
                assert!(
                    Instant::now() < deadline,
                    "Whisper worker did not return its slot"
                );
                thread::sleep(Duration::from_millis(1));
            };
            let result = adapter
                .poll_recognition(&mut operation, false)
                .unwrap()
                .unwrap();
            assert!(matches!(
                conduit_tongues::decode_speech_recognition_result(&result).unwrap(),
                conduit_tongues::SpeechRecognitionResult::NoSpeech(_)
            ));
        }
        drop(worker);
        drop(adapter);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn retiring_an_unpolled_launch_reaps_child_and_allows_next_play() {
        let (root, executable, model) = fixture(
            r#"#!/bin/sh
out=
language=
while [ $# -gt 0 ]; do
    case "$1" in
        --output-file) out=$2; shift 2;;
        --language) language=$2; shift 2;;
        *) shift;;
    esac
done
[ "$language" = en ] || exit 17
mark="${0%/*}/active-pid"
if [ ! -e "$mark" ]; then
    printf '%s\n' "$$" > "$mark"
    exec sleep 30
fi
printf 'Pete, status\n' > "$out.txt"
"#,
        );
        let mut adapter = discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(10)))
            .unwrap();
        let language = crate::hosted_language::tests::request("language/english");
        let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[1, -2, 3, -4])]).unwrap();
        let mut worker = WhisperWindowWorker::prepare(&adapter, &language, clip.len()).unwrap();
        worker.dispatch(&clip).unwrap();

        let marker = root.join("active-pid");
        let deadline = Instant::now() + Duration::from_secs(5);
        let pid = loop {
            if let Ok(text) = std::fs::read_to_string(&marker) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    break pid;
                }
            }
            assert!(Instant::now() < deadline, "fixture provider did not start");
            thread::sleep(Duration::from_millis(1));
        };
        let process = std::path::PathBuf::from(format!("/proc/{pid}"));
        assert!(process.exists());
        assert!(adapter.workspace.join("turn/input.wav").is_file());

        // Leave the launch result in the mailbox, as when the member retires
        // its Play before polling the pending recognition.
        drop(worker);
        assert!(!process.exists(), "retired launch must reap its provider");
        assert!(!adapter.workspace.join("turn").exists());

        let mut next = WhisperWindowWorker::prepare(&adapter, &language, clip.len()).unwrap();
        next.dispatch(&clip).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut operation = loop {
            if let Some(operation) = next.poll().unwrap() {
                break operation;
            }
            assert!(Instant::now() < deadline, "next Play did not launch");
            thread::sleep(Duration::from_millis(1));
        };
        let result = adapter
            .wait_for_recognition(&mut operation, || false)
            .unwrap();
        let committed = conduit_tongues::commit_recognized_clip(&clip, &result)
            .unwrap()
            .unwrap();
        assert_eq!(committed.message().text, "Pete, status");
        assert!(!adapter.workspace.join("turn").exists());
        drop(next);
        drop(adapter);
        std::fs::remove_dir_all(root).unwrap();
    }
}
