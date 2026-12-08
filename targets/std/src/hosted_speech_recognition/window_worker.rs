//! One pre-admitted worker and one reusable input buffer for Whisper startup.
use super::{
    operation::LaunchConfiguration, PendingRecognition, WhisperFailure, WhisperSpeechAdapter,
};
use conduit_language::LanguageRequest;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender, TryRecvError, TrySendError},
        Arc,
    },
    thread::{self, JoinHandle},
};

type LaunchResult = (Vec<u8>, Result<PendingRecognition, WhisperFailure>);

pub(crate) struct WhisperWindowWorker {
    input: Option<Vec<u8>>,
    send: Option<SyncSender<Vec<u8>>>,
    receive: Receiver<LaunchResult>,
    cancelled: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WhisperWindowWorker {
    pub(crate) fn prepare(
        adapter: &WhisperSpeechAdapter,
        language: LanguageRequest,
        capacity: usize,
    ) -> Result<Self, String> {
        // Workspace ownership stays with the selected Host adapter. The
        // fragment must retire its worker before releasing that reservation.
        let discovery = adapter.discovery.clone();
        let workspace = adapter.workspace.clone();
        let limits = adapter.limits;
        let (send, requests) = sync_channel::<Vec<u8>>(1);
        let (results, receive) = sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancellation = Arc::clone(&cancelled);
        let worker = thread::Builder::new()
            .name("conduit-whisper-window".into())
            .spawn(move || {
                let configuration = LaunchConfiguration {
                    discovery: &discovery,
                    workspace: &workspace,
                    limits,
                };
                while let Ok(input) = requests.recv() {
                    if cancellation.load(Ordering::Acquire) {
                        break;
                    }
                    let launched = configuration
                        .begin_clip(&input, &language, || cancellation.load(Ordering::Acquire));
                    if results.send((input, launched)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| format!("prepare Whisper launch worker: {error}"))?;
        Ok(Self {
            input: Some(Vec::with_capacity(capacity)),
            send: Some(send),
            receive,
            cancelled,
            worker: Some(worker),
        })
    }

    pub(crate) fn dispatch(&mut self, clip: &[u8]) -> Result<(), WhisperFailure> {
        let input = self.input.as_mut().ok_or(WhisperFailure::ProviderLost)?;
        let send = self.send.as_ref().ok_or(WhisperFailure::ProviderLost)?;
        if clip.len() > input.capacity() {
            return Err(WhisperFailure::AudioOverflow);
        }
        input.clear();
        input.extend_from_slice(clip);
        let input = self.input.take().expect("present Whisper launch workspace");
        match send.try_send(input) {
            Ok(()) => Ok(()),
            Err(TrySendError::Disconnected(input) | TrySendError::Full(input)) => {
                self.input = Some(input);
                Err(WhisperFailure::ProviderLost)
            }
        }
    }

    pub(crate) fn poll(&mut self) -> Result<Option<PendingRecognition>, WhisperFailure> {
        match self.receive.try_recv() {
            Ok((input, result)) => {
                self.input = Some(input);
                result.map(Some)
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(WhisperFailure::ProviderLost),
        }
    }
}

impl Drop for WhisperWindowWorker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.send.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        // A completed launch may own a child that the fragment never polled.
        // Dropping the receiving channel retires that child and its files.
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::tests::{discover, fixture, pcm};
    use super::super::WhisperLimits;
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn one_window_worker_reuses_its_only_slot_across_two_turns() {
        let (root, executable, model) = fixture("#!/bin/sh\nexit 1\n");
        let mut adapter = discover(&executable, &model)
            .initialize(WhisperLimits::clip_recognition(1, Duration::from_secs(2)))
            .unwrap();
        let language = crate::hosted_language::tests::request("language/english");
        let clip = conduit_audio::encode_pcm_clip(&[&pcm(&[0, 0])]).unwrap();
        let mut worker = WhisperWindowWorker::prepare(&adapter, language, clip.len()).unwrap();
        assert!(matches!(
            worker.dispatch(&vec![0; clip.len() + 1]),
            Err(WhisperFailure::AudioOverflow)
        ));
        for _ in 0..2 {
            worker.dispatch(&clip).unwrap();
            assert!(matches!(
                worker.dispatch(&clip),
                Err(WhisperFailure::ProviderLost)
            ));
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut operation = loop {
                if let Some(operation) = worker.poll().unwrap() {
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
while [ $# -gt 0 ]; do
    case "$1" in
        --output-file) out=$2; shift 2;;
        *) shift;;
    esac
done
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
        let mut worker =
            WhisperWindowWorker::prepare(&adapter, language.clone(), clip.len()).unwrap();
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

        let mut next = WhisperWindowWorker::prepare(&adapter, language, clip.len()).unwrap();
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
