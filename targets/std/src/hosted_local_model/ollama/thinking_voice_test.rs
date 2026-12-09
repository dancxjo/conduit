use crate::native_model_backing::ryan_provider::RyanBodyProvider;
use crate::{AdmittedRemoteFragment, StdHost};
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_core::ConnectionTrack;
use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
use serde::Deserialize;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) fn attach(host: &mut StdHost) -> conduit_core::AuthorityGrant {
    #[derive(Deserialize)]
    struct Assets {
        checkpoint: PathBuf,
        config: PathBuf,
        pronunciation_library: PathBuf,
        runtime_library: String,
    }
    let assets: Assets = serde_json::from_slice(
        &std::fs::read(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap()).unwrap(),
    )
    .unwrap();
    let provider = RyanBodyProvider::prepare_local(
        host.advertisement(),
        std::env::var_os("CONDUIT_RYAN_PROOF_WORKER")
            .unwrap()
            .into(),
        assets.pronunciation_library,
        std::fs::read(assets.config).unwrap(),
        &assets.checkpoint,
        assets.runtime_library,
        "grant/pete-checkpoint-voice",
        None,
        8,
    )
    .unwrap();
    host.attach_ryan_body_voice(provider).unwrap();
    host.selected_ryan_body_grant().unwrap()
}

pub(super) fn render(host: &mut StdHost, mut admitted: AdmittedRemoteFragment, ordered: bool) {
    let track = ConnectionTrack::Payload;
    push_request(&mut admitted, 0, b"Reply with exactly: Pete is here.");

    let mut raw_audio = Vec::new();
    let mut clock = None;
    let mut frame = 0;
    let mut completed = 0;
    let mut at_boundary = 0;
    let mut calls = 0;
    let deadline = Instant::now() + Duration::from_secs(50);
    loop {
        let status = admitted.step().unwrap();
        if let Some(call) = admitted.next_host_request() {
            if host
                .begin_fixture_background_generation(&mut admitted, call)
                .unwrap()
            {
                calls += 1;
                if calls == 1 {
                    push_request(
                        &mut admitted,
                        1,
                        b"Reply with exactly: Conduit is speaking.",
                    );
                    admitted
                        .runtime_mut()
                        .close_external_fore("requests", track)
                        .unwrap();
                }
            } else if !admitted
                .runtime_mut()
                .complete_portable_host_call(call)
                .unwrap()
            {
                assert!(host
                    .complete_remote_voice_host_call(&mut admitted, call, || false)
                    .unwrap());
            }
        }
        host.poll_fixture_background_generation(&mut admitted)
            .unwrap();
        while let Some(result) = admitted
            .runtime_mut()
            .take_external_fore("results", track)
            .unwrap()
        {
            let bytes = if ordered {
                match conduit_audio::PcmReplyEvent::decode(&result.bytes).unwrap() {
                    conduit_audio::PcmReplyEvent::Frame { reply, encoded } => {
                        assert_eq!(reply, completed);
                        encoded
                    }
                    conduit_audio::PcmReplyEvent::Completed { reply } => {
                        assert_eq!(reply, completed);
                        assert!(frame > at_boundary);
                        at_boundary = frame;
                        completed += 1;
                        continue;
                    }
                }
            } else {
                &result.bytes
            };
            let (header, payload) = PcmFrameHeader::decode_frame(bytes).unwrap();
            assert_eq!(
                header.representation(),
                PcmSampleRepresentation::Signed16LittleEndian
            );
            assert_eq!(header.layout(), PcmChannelLayout::Mono);
            assert_eq!(header.sample_rate_hz(), 22050);
            assert_eq!(header.start_frame(), frame);
            assert_eq!(*clock.get_or_insert(header.clock_id()), header.clock_id());
            assert!(!header.discontinuity());
            frame += u64::from(header.frame_count());
            raw_audio.extend_from_slice(payload);
        }
        if status == SchedulerStatus::Drained {
            break;
        }
        assert!(Instant::now() < deadline, "thinking-to-voice did not drain");
        if status == SchedulerStatus::Idle {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(calls, 2);
    assert_eq!(completed, if ordered { 2 } else { 0 });
    assert!(frame > 22050);
    assert!(raw_audio.iter().any(|&byte| byte != 0));
    println!("thinking-to-voice model_calls={calls} completed_replies={completed} frames={frame} rate_hz=22050 clock={clock:?}");
    host.release_remote_fragment(admitted).unwrap();
    let path = std::env::var_os("PETE_THINKING_VOICE_PCM").unwrap();
    std::fs::write(path, raw_audio).unwrap();
}

fn push_request(admitted: &mut AdmittedRemoteFragment, sequence: u64, prompt: &[u8]) {
    assert_eq!(
        admitted
            .runtime_mut()
            .admit_external_fore("requests", ConnectionTrack::Payload, sequence, prompt,)
            .unwrap(),
        RemoteIngressOutcome::Accepted { sequence },
    );
}
