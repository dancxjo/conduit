//! Selected ALSA state and exact pull custody for one microphone placement.
use crate::hosted_microphone::{
    AlsaMicrophoneAdapter, FiniteMicrophonePcm, MicrophoneFailure, MicrophonePcmPoll,
    PreparedMicrophonePcm, PreparedStandingPcm, StandingMicrophonePcm,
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
    StandingPrepared(PreparedStandingPcm),
    StandingRunning(StandingMicrophonePcm),
    Retired,
}

pub(crate) struct FiniteMicrophoneHost {
    capture: Capture,
    next: u32,
    staged: Option<PcmFrameHeader>,
    closing: bool,
    standing: bool,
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
            staged: None,
            closing: false,
            standing: false,
            encoded: [0; OUTPUT_BYTES],
        })
    }

    pub(crate) fn prepare_standing(
        adapter: &AlsaMicrophoneAdapter,
        clock: u64,
    ) -> Result<Self, MicrophoneFailure> {
        Ok(Self {
            capture: Capture::StandingPrepared(adapter.prepare_standing_pcm(clock)?),
            next: 0,
            staged: None,
            closing: false,
            standing: true,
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
        use super::microphone_pcm_back::{FINISH, RESUME};
        let standing = self.standing;
        let finish = standing && self.next != 0 && input == [FINISH];
        let expected_input = if standing && self.next == 0 {
            &[][..]
        } else if finish {
            &[FINISH][..]
        } else if standing {
            &[RESUME][..]
        } else if self.next == 0 {
            OPEN_CAPTURE
        } else {
            super::finite_microphone_back::CONTINUE_CAPTURE
        };
        if request.0 != self.next || input != expected_input {
            return Err(PullError::Identity);
        }
        if cancelled() {
            self.cancel().map_err(PullError::Provider)?;
            return Err(PullError::Provider(MicrophoneFailure::Cancelled));
        }
        if self.closing {
            return Ok(Pull::Complete);
        }
        if finish {
            self.cancel().map_err(PullError::Provider)?;
            self.closing = true;
            return Ok(Pull::Complete);
        }
        if let Some(header) = self.staged {
            return Ok(Pull::Block(&self.encoded[..encoded_bytes(header)]));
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
        if matches!(self.capture, Capture::StandingPrepared(_)) {
            let Capture::StandingPrepared(prepared) =
                std::mem::replace(&mut self.capture, Capture::Retired)
            else {
                unreachable!("prepared standing capture");
            };
            self.capture = Capture::StandingRunning(
                adapter
                    .begin_standing_pcm(prepared, &mut cancelled)
                    .map_err(PullError::Provider)?,
            );
        }
        let (poll, pending) = match &mut self.capture {
            Capture::Running(stream) => (stream.poll(cancelled), stream.pending()),
            Capture::StandingRunning(stream) => (stream.poll(cancelled), stream.pending()),
            _ => return Err(PullError::Identity),
        };
        match poll.map_err(PullError::Provider)? {
            MicrophonePcmPoll::Waiting => Ok(Pull::Pending),
            MicrophonePcmPoll::Complete => {
                self.closing = true;
                Ok(Pull::Complete)
            }
            MicrophonePcmPoll::Ready(header) => {
                let (_, bytes) = pending.ok_or(PullError::Identity)?;
                let length = encoded_bytes(header);
                self.encoded[..PCM_FRAME_HEADER_ENCODED_LEN].copy_from_slice(&header.encode());
                self.encoded[PCM_FRAME_HEADER_ENCODED_LEN..length].copy_from_slice(bytes);
                self.staged = Some(header);
                Ok(Pull::Block(&self.encoded[..length]))
            }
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
            if self.cancel().is_err() {
                return false;
            }
        } else {
            let Some(header) = self.staged else {
                return false;
            };
            let accepted = match &mut self.capture {
                Capture::Running(stream) => stream.acknowledge(header),
                Capture::StandingRunning(stream) => stream.acknowledge(header),
                _ => false,
            };
            if !accepted {
                return false;
            }
            self.staged = None;
        }
        self.next = next;
        true
    }

    pub(crate) fn cancel(&mut self) -> Result<(), MicrophoneFailure> {
        if let Capture::StandingRunning(stream) = &mut self.capture {
            stream.retire()?;
        }
        self.capture = Capture::Retired;
        self.staged = None;
        self.closing = false;
        Ok(())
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

    #[test]
    fn finite_pcm_host_reoffers_exact_bytes_and_refuses_stale_pull() {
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
            "#!/bin/sh\nif [ \"$2\" = '-l' ]; then\n  printf 'card 1: DSP [SOF DSP], device 7: DMIC [DMIC]\n'\n  exit 0\nfi\ndd if=/dev/zero bs=1280 count=1 status=none\nwhile [ ! -f \"$0.go\" ]; do sleep .01; done\ndd if=/dev/zero bs=32 count=1 status=none\n",
        ).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
        let selected = discovery.observations[0].clone();
        let mut adapter = discovery
            .initialize(
                &selected,
                MicrophoneLimits {
                    capture_milliseconds: 41,
                    timeout: Duration::from_secs(2),
                },
            )
            .unwrap();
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

    #[test]
    fn standing_pcm_keeps_one_clock_and_finishes_on_the_exact_next_pull() {
        use super::super::microphone_pcm_back::{FINISH, RESUME};
        use crate::hosted_microphone::AlsaMicrophoneFormat;

        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("standing-pcm-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let executable = root.join("arecord");
        std::fs::write(
            &executable,
            r#"#!/bin/sh
if [ "$2" = '-l' ]; then
    printf 'card 1: DSP [SOF DSP], device 7: DMIC [DMIC]\n'
    exit 0
fi
dd if=/dev/zero bs=1280 count=2 status=none
exec sleep 10
"#,
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let discovery = AlsaMicrophoneDiscovery::inspect(&executable).unwrap();
        let selected = discovery.observations[0].clone();
        let mut adapter = discovery
            .initialize_with_format(
                &selected,
                MicrophoneLimits {
                    capture_milliseconds: 1,
                    timeout: Duration::from_secs(2),
                },
                AlsaMicrophoneFormat::AlsaPlug,
            )
            .unwrap();
        let mut host = FiniteMicrophoneHost::prepare_standing(&adapter, 31).unwrap();

        let first = block(&mut host, &mut adapter, RequestId(0), &[]);
        assert_eq!(
            host.poll(&mut adapter, RequestId(0), &[], || false),
            Ok(Pull::Block(&first))
        );
        assert!(host.acknowledge(RequestId(0)));
        let second = block(&mut host, &mut adapter, RequestId(1), &[RESUME]);
        for (encoded, start) in [(first, 0), (second, 640)] {
            let (header, _) = PcmFrameHeader::decode_frame(&encoded).unwrap();
            assert_eq!(header.clock_id(), 31);
            assert_eq!(header.start_frame(), start);
            assert_eq!(header.frame_count(), 640);
        }
        assert!(host.acknowledge(RequestId(1)));
        assert_eq!(
            host.poll(&mut adapter, RequestId(1), &[FINISH], || false),
            Err(PullError::Identity)
        );
        assert_eq!(
            host.poll(&mut adapter, RequestId(2), &[FINISH], || false),
            Ok(Pull::Complete)
        );
        assert!(host.acknowledge(RequestId(2)));
        assert_eq!(
            host.poll(&mut adapter, RequestId(3), &[RESUME], || false),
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
