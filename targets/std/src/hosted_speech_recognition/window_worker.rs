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
}
