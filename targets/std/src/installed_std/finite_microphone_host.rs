//! Selected ALSA state and exact pull custody for one microphone placement.
use crate::hosted_microphone::{
    AlsaMicrophoneAdapter, FiniteMicrophonePcm, MicrophoneFailure, MicrophonePcmPoll,
    PreparedMicrophonePcm,
};
use conduit_audio::{PcmFrameHeader, PCM_FRAME_HEADER_ENCODED_LEN};
use conduit_kernel::RequestId;
use conduit_std_offers::{FINITE_MICROPHONE_PCM_BLOCK_BYTES, FINITE_MICROPHONE_PCM_BLOCK_FRAMES};

const OPEN_CAPTURE: &[u8] = b"capture";
const OUTPUT_BYTES: usize = FINITE_MICROPHONE_PCM_BLOCK_BYTES as usize;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pull<'a> {
    Pending,
    Block(&'a [u8]),
    Complete,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PullError {
    Identity,
    Provider(MicrophoneFailure),
}

enum Capture {
    Prepared(PreparedMicrophonePcm),
    Running(FiniteMicrophonePcm),
    Retired,
}

pub(crate) struct FiniteMicrophoneHost {
    capture: Capture,
    next: u32,
    offered: bool,
    closing: bool,
    encoded: [u8; OUTPUT_BYTES],
}

impl FiniteMicrophoneHost {
    pub(crate) fn prepare(
        adapter: &AlsaMicrophoneAdapter,
        clock: u64,
    ) -> Result<Self, MicrophoneFailure> {
        Ok(Self {
            capture: Capture::Prepared(
                adapter.prepare_finite_pcm(clock, FINITE_MICROPHONE_PCM_BLOCK_FRAMES)?,
            ),
            next: 0,
            offered: false,
            closing: false,
            encoded: [0; OUTPUT_BYTES],
        })
    }

    pub(crate) fn poll(
        &mut self,
        adapter: &mut AlsaMicrophoneAdapter,
        request: RequestId,
        input: &[u8],
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Pull<'_>, PullError> {
        let expected_input = if self.next == 0 {
            OPEN_CAPTURE
        } else {
            super::finite_microphone_back::CONTINUE_CAPTURE
        };
        if request.0 != self.next || input != expected_input {
            return Err(PullError::Identity);
        }
        if cancelled() {
            self.cancel();
            return Err(PullError::Provider(MicrophoneFailure::Cancelled));
        }
        if self.closing {
            return Ok(Pull::Complete);
        }
        if matches!(self.capture, Capture::Prepared(_)) {
            let Capture::Prepared(prepared) =
                std::mem::replace(&mut self.capture, Capture::Retired)
            else {
                unreachable!("prepared finite capture");
            };
            self.capture = Capture::Running(
                adapter
                    .begin_finite_pcm(prepared, &mut cancelled)
                    .map_err(PullError::Provider)?,
            );
        }
        let Capture::Running(stream) = &mut self.capture else {
            return Err(PullError::Identity);
        };
        // The stream retains the same block until acknowledgement. Keep
        // polling the provider so pressure cannot hide a deadline or overrun.
        self.offered = false;
        match stream.poll(cancelled).map_err(PullError::Provider)? {
            MicrophonePcmPoll::Waiting => Ok(Pull::Pending),
            MicrophonePcmPoll::Complete => {
                self.closing = true;
                Ok(Pull::Complete)
            }
            MicrophonePcmPoll::Ready(header) => {
                let (_, bytes) = stream.pending().ok_or(PullError::Identity)?;
                let length = encoded_bytes(header);
                self.encoded[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
                self.encoded[PCM_FRAME_HEADER_ENCODED_LEN..length].copy_from_slice(bytes);
                self.offered = true;
                Ok(Pull::Block(&self.encoded[..length]))
            }
        }
    }

    /// Drain an already-started provider while the Back waits for Cord credit.
    /// The stream retains the next block or failure for the next exact pull.
    pub(crate) fn poll_provider_between_pulls(&mut self, cancelled: impl FnMut() -> bool) {
        if let Capture::Running(stream) = &mut self.capture {
            let _ = stream.poll(cancelled);
        }
    }

    /// Release staged PCM only after the scheduler accepts its completion.
    pub(crate) fn acknowledge(&mut self, request: RequestId) -> bool {
        if request.0 != self.next {
            return false;
        }
        let Some(next) = self.next.checked_add(1) else {
            return false;
        };
        if self.closing {
            self.cancel();
        } else {
            if !self.offered {
                return false;
            }
            let Capture::Running(stream) = &mut self.capture else {
                return false;
            };
            let Some((header, _)) = stream.pending() else {
                return false;
            };
            if !stream.acknowledge(header) {
                return false;
            }
        }
        self.offered = false;
        self.next = next;
        true
    }

    pub(crate) fn cancel(&mut self) {
        self.capture = Capture::Retired;
        self.offered = false;
        self.closing = false;
    }
}

fn encoded_bytes(header: PcmFrameHeader) -> usize {
    PCM_FRAME_HEADER_ENCODED_LEN + header.payload_bytes() as usize
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::hosted_microphone::{AlsaMicrophoneDiscovery, MicrophoneLimits};
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, SystemTime};

    fn fixture(timeout: Duration) -> (std::path::PathBuf, AlsaMicrophoneAdapter) {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("finite-pcm-host-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let executable = root.join("arecord");
        std::fs::write(
            &executable,
            "#!/bin/sh\nif [ \"$2\" = '-l' ]; then\n  printf 'card 1: DSP [SOF DSP], device 7: DMIC [DMIC]\n'\n  exit 0\nfi\ndd if=/dev/zero bs=1280 count=1 status=none\nwhile [ ! -f \"$0.go\" ]; do sleep .01; done\nif [ -f \"$0.overrun\" ]; then echo 'fatal overrun:' >&2; exit 1; fi\ndd if=/dev/zero bs=32 count=1 status=none\n",
        ).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
        let selected = discovery.observations[0].clone();
        let adapter = discovery
            .initialize(
                &selected,
                MicrophoneLimits {
                    capture_milliseconds: 41,
                    timeout,
                },
            )
            .unwrap();
        (root, adapter)
    }

    #[test]
    fn pressure_does_not_suspend_the_provider_deadline() {
        let timeout = Duration::from_millis(500);
        let (root, mut adapter) = fixture(timeout);
        let mut host = FiniteMicrophoneHost::prepare(&adapter, 29).unwrap();
        let _first = block(&mut host, &mut adapter, RequestId(0), OPEN_CAPTURE);
        std::thread::sleep(timeout);
        assert_eq!(
            host.poll(&mut adapter, RequestId(0), OPEN_CAPTURE, || false),
            Err(PullError::Provider(MicrophoneFailure::Timeout))
        );
        assert!(!host.acknowledge(RequestId(0)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn overrun_revokes_the_unaccepted_block_under_pressure() {
        let (root, mut adapter) = fixture(Duration::from_secs(2));
        let mut host = FiniteMicrophoneHost::prepare(&adapter, 29).unwrap();
        let first = block(&mut host, &mut adapter, RequestId(0), OPEN_CAPTURE);
        std::fs::write(root.join("arecord.overrun"), b"").unwrap();
        std::fs::write(root.join("arecord.go"), b"").unwrap();
        let started = std::time::Instant::now();
        loop {
            match host.poll(&mut adapter, RequestId(0), OPEN_CAPTURE, || false) {
                Err(PullError::Provider(MicrophoneFailure::CaptureDiscontinuity)) => break,
                Ok(Pull::Block(bytes)) => assert_eq!(bytes, first),
                other => panic!("unexpected capture outcome {other:?}"),
            }
            assert!(started.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!host.acknowledge(RequestId(0)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finite_pcm_host_reoffers_exact_bytes_and_refuses_stale_pull() {
        let (root, mut adapter) = fixture(Duration::from_secs(2));
        let mut host = FiniteMicrophoneHost::prepare(&adapter, 29).unwrap();
        assert_eq!(
            host.poll(&mut adapter, RequestId(1), OPEN_CAPTURE, || false),
            Err(PullError::Identity)
        );
        let first = block(&mut host, &mut adapter, RequestId(0), OPEN_CAPTURE);
        let (first_header, _) = PcmFrameHeader::decode_frame(&first).unwrap();
        assert_eq!(first_header.clock_id(), 29);
        assert_eq!(first_header.start_frame(), 0);
        assert_eq!(first_header.frame_count(), 640);
        assert_eq!(
            host.poll(&mut adapter, RequestId(0), OPEN_CAPTURE, || false),
            Ok(Pull::Block(&first))
        );
        assert!(host.acknowledge(RequestId(0)));
        assert!(!host.acknowledge(RequestId(0)));
        assert_eq!(
            host.poll(&mut adapter, RequestId(0), OPEN_CAPTURE, || false),
            Err(PullError::Identity)
        );
        std::fs::write(root.join("arecord.go"), b"").unwrap();
        // A short tail becomes ready only after both pipes and the child close.
        // Exercise that drain without admitting the continuation Host Call.
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        loop {
            host.poll_provider_between_pulls(|| false);
            if matches!(&host.capture, Capture::Running(stream)
                if stream.pending().is_some_and(|(header, _)| header.frame_count() == 16))
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "provider did not drain between pulls"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(host.next, 1);
        // Provider readiness alone is not an offered Host Call completion.
        assert!(!host.acknowledge(RequestId(1)));
        let next_marker = super::super::finite_microphone_back::CONTINUE_CAPTURE;
        let tail = block(&mut host, &mut adapter, RequestId(1), next_marker);
        let (tail_header, _) = PcmFrameHeader::decode_frame(&tail).unwrap();
        assert_eq!(tail_header.start_frame(), 640);
        assert_eq!(tail_header.frame_count(), 16);
        assert!(host.acknowledge(RequestId(1)));
        assert_eq!(
            host.poll(&mut adapter, RequestId(2), next_marker, || false),
            Ok(Pull::Complete)
        );
        assert!(host.acknowledge(RequestId(2)));
        assert_eq!(
            host.poll(&mut adapter, RequestId(3), next_marker, || false),
            Err(PullError::Identity)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    fn block(
        host: &mut FiniteMicrophoneHost,
        adapter: &mut AlsaMicrophoneAdapter,
        request: RequestId,
        input: &[u8],
    ) -> Vec<u8> {
        loop {
            match host.poll(adapter, request, input, || false).unwrap() {
                Pull::Pending => std::thread::sleep(Duration::from_millis(2)),
                Pull::Block(bytes) => return bytes.to_vec(),
                Pull::Complete => panic!("capture ended before requested PCM block"),
            }
        }
    }
}
